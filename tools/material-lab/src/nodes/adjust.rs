// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Adjustments: tone remaps, blends, blurs and distortions of gray and color fields.

use super::{
    DEGREES,
    EvalResult,
    LabNodeDefinition,
    UNIT_DEGREES,
    color_in,
    color_out,
    gray_in,
    gray_out,
    mask_in,
    node,
    option_index,
};
use crate::constants::{
    category,
    node_type,
    port,
    port_type,
};
use crate::gpu::UniformWriter;
use crate::gpu::kernel::{
    KernelSpec,
    WriteFormat::{
        R32Float,
        Rgba32Float,
    },
    kernel,
};
use crate::gpu::node_context::NodeContext;
use crate::gpu::recorder::Dispatch;
use crate::gpu::textures::{
    Field,
    FieldKind,
    NodeValue,
};
use crate::shaders::nodes as source;
use joy_engine::math::deterministic;
use joy_engine::node_graph::js;
use joy_engine::node_graph::{
    CurvePoint,
    ParamReader,
    PortSpec,
    bake_curve,
    param,
};

pub static LEVELS: KernelSpec = kernel("levels", source::LEVELS, "levels", 2, &[Rgba32Float]);
pub static CURVE: KernelSpec = kernel("curve", source::CURVE, "curve", 2, &[Rgba32Float]).tables(1);
pub static BLEND: KernelSpec = kernel("blend", source::BLEND, "blend", 3, &[Rgba32Float]);
pub static INVERT: KernelSpec = kernel("invert", source::INVERT, "invert", 2, &[Rgba32Float]);
pub static BLUR_RESOLVE: KernelSpec = kernel("blur resolve", source::BLUR_RESOLVE, "blurResolve", 3, &[Rgba32Float]);
pub static WARP: KernelSpec = kernel("warp", source::WARP, "warp", 3, &[Rgba32Float]);
pub static DIRECTIONAL_WARP: KernelSpec =
    kernel("directional warp", source::DIRECTIONAL_WARP, "directionalWarp", 3, &[Rgba32Float]);
pub static SLOPE_BLUR: KernelSpec = kernel("slope blur", source::SLOPE_BLUR, "slopeBlur", 3, &[Rgba32Float]);
pub static TRANSFORM: KernelSpec = kernel("transform", source::TRANSFORM, "transform", 2, &[Rgba32Float]);
pub static HISTOGRAM_SCAN: KernelSpec =
    kernel("histogram scan", source::HISTOGRAM_SCAN, "histogramScan", 1, &[R32Float]);

/// The Gaussian blur stages, shared with the height nodes (curvature and edges are measured against a blurred copy).
pub static BLUR_AXIS: KernelSpec = kernel("blur", source::BLUR, "blurAxis", 1, &[Rgba32Float]);
pub static BLUR_HALVE: KernelSpec = kernel("blur", source::BLUR, "blurHalve", 1, &[Rgba32Float]);
pub static BLUR_UPSAMPLE: KernelSpec = kernel("blur", source::BLUR, "blurUpsample", 1, &[Rgba32Float]);

pub fn blur_kernels() -> Vec<&'static KernelSpec> {
    vec![&BLUR_AXIS, &BLUR_HALVE, &BLUR_UPSAMPLE]
}

// Curve lookup table entries; the kernel interpolates between them.
const CURVE_TABLE_SIZE: usize = 1024;

// Blurs up to this standard deviation (in texels) run at full size with taps out to three sigma either side, at most 49
// taps a pass. Wider ones run on halved copies, which keeps the cost flat however wide they get.
const DIRECT_SIGMA: f64 = 8.0;
const SIGMA_REACH: f64 = 3.0;

// Variance (in low-resolution texels²) that the halving chain and the B-spline upsample add on top of a low-resolution
// blur.
const RESAMPLE_VARIANCE: f64 = 5.0 / 12.0;

// The halving chain never goes below this size.
const SMALLEST_LEVEL: u32 = 8;

// Below this standard deviation (in texels) Blur passes its input through.
const SMALLEST_SIGMA: f64 = 0.2;

// Warp's slope mode pushes `intensity` tile widths where the map climbs from black to white over a tenth of the tile.
const WARP_SLOPE_SCALE: f64 = 0.1;

const WARP_PORT: &str = "by";
const SLOPE_PORT: &str = "slope";

pub const BLEND_MODES: [(&str, &str); 11] = [
    ("normal", "Normal"),
    ("multiply", "Multiply"),
    ("screen", "Screen"),
    ("overlay", "Overlay"),
    ("add", "Add"),
    ("subtract", "Subtract"),
    ("difference", "Difference"),
    ("darken", "Darken (Min)"),
    ("lighten", "Lighten (Max)"),
    ("divide", "Divide"),
    ("soft-light", "Soft light"),
];

const WARP_MODES: [(&str, &str); 2] = [("slope", "Along slopes"), ("angle", "Value as direction")];

const SLOPE_BLUR_MODES: [(&str, &str); 3] = [("blur", "Blur"), ("min", "Darkest"), ("max", "Brightest")];

/// The field a per-texel node writes to `port`: 1×1 when every input is a 1×1 constant, so constants stay cheap
/// downstream, full size otherwise.
pub fn per_texel_output(
    context: &mut NodeContext,
    port: &str,
    kind: FieldKind,
    inputs: &[&Field],
) -> Result<Field, String> {
    if !inputs.iter().all(|field| field.size() == 1) {
        return context.output(port);
    }
    let field = context.gpu().acquire_field(kind, 1);
    context.set_output(port, NodeValue::Field(field.clone()))?;
    Ok(field)
}

/// The wired mask, or a constant 1 (the whole result) when there isn't one.
fn mask_of(context: &mut NodeContext) -> Result<Field, String> {
    context.field_or(port::MASK, FieldKind::Gray, &[1.0])
}

fn blur_stage(sigma: f64, taps: i64, axis: u32, premultiply: bool) -> UniformWriter {
    UniformWriter::new().f32(sigma).i32(taps).u32(axis).u32(u32::from(premultiply))
}

/// A Gaussian blur of `source` as a full-size scratch field of premultiplied RGBA in f32 (a gray source comes back in
/// red, with alpha 1), released with the node's other temporaries.
///
/// `sigma` is the standard deviation as a fraction of the tile width; `premultiply` says whether `source` holds
/// straight color to premultiply.
pub fn gaussian_blur(
    context: &mut NodeContext,
    source: &Field,
    sigma: f64,
    premultiply: bool,
) -> Result<Field, String> {
    let size = context.size();
    let sigma_texels = js::max(sigma * f64::from(size), 0.5);

    // Halve until the blur is narrow enough to run directly.
    let mut level = source.clone();
    let mut level_size = size;
    let mut straight = premultiply;
    while sigma_texels * f64::from(level_size) / f64::from(size) > DIRECT_SIGMA && level_size > SMALLEST_LEVEL {
        level_size = level_size.div_ceil(2);
        let half = context.scratch(FieldKind::Surface, Some(level_size));
        context.run(&BLUR_HALVE, Dispatch::new(blur_stage(0.0, 0, 0, straight)).reads([&level]).write(&half))?;
        level = half;
        straight = false;
    }

    let scale = f64::from(level_size) / f64::from(size);
    let level_sigma = if scale < 1.0 {
        js::max(((sigma_texels * scale) * (sigma_texels * scale)) - RESAMPLE_VARIANCE, 0.25).sqrt()
    } else {
        sigma_texels
    };
    let taps = (SIGMA_REACH * level_sigma).ceil() as i64;
    let across = context.scratch(FieldKind::Surface, Some(level_size));
    let blurred = context.scratch(FieldKind::Surface, Some(level_size));
    context
        .run(&BLUR_AXIS, Dispatch::new(blur_stage(level_sigma, taps, 0, straight)).reads([&level]).write(&across))?;
    context.run(&BLUR_AXIS, Dispatch::new(blur_stage(level_sigma, taps, 1, false)).reads([&across]).write(&blurred))?;
    if level_size == size {
        return Ok(blurred);
    }
    let full = context.scratch(FieldKind::Surface, Some(size));
    context.run(&BLUR_UPSAMPLE, Dispatch::new(blur_stage(0.0, 0, 0, false)).reads([&blurred]).write(&full))?;
    Ok(full)
}

/// `source` followed by `count` box-filtered halvings of it (mip levels at the working size, half of it, a quarter…),
/// for reading it shrunk without aliasing.
fn mip_chain(context: &mut NodeContext, source: &Field, count: usize) -> Result<Vec<Field>, String> {
    let mut chain = vec![source.clone()];
    let mut level_size = context.size();
    for i in 0..count {
        level_size = level_size.div_ceil(2).max(1);
        let half = context.scratch(FieldKind::Surface, Some(level_size));
        context.run(&BLUR_HALVE, Dispatch::new(blur_stage(0.0, 0, 0, false)).reads([&chain[i]]).write(&half))?;
        chain.push(half);
    }
    Ok(chain)
}

fn warp_by() -> PortSpec {
    PortSpec::new(WARP_PORT, "Warp by", port_type::GRAY)
}

pub fn nodes() -> Vec<LabNodeDefinition> {
    let mut blur_with_resolve = blur_kernels();
    blur_with_resolve.push(&BLUR_RESOLVE);
    vec![
        node(node_type::LEVELS, "Levels", category::ADJUST, vec![&LEVELS], levels)
            .description("Remap tones: choose the input black and white points, bend the midtones with gamma, then set the output range. Works on gray and color.")
            .keywords(["remap", "range", "gamma", "contrast", "brightness", "black point", "white point", "clamp"])
            .inputs([color_in(), mask_in()])
            .outputs([color_out()])
            .params([
                param::float("inLow", 0.0, 1.0, 0.0).title("In black").help("Input value that becomes Out black. Raise it to crush shadows."),
                param::float("inHigh", 0.0, 1.0, 1.0).title("In white").help("Input value that becomes Out white. Below In black, the tones invert."),
                param::float("gamma", 0.1, 10.0, 1.0).logarithmic().help("Above 1 brightens the midtones, below 1 darkens them."),
                param::float("outLow", 0.0, 1.0, 0.0).title("Out black"),
                param::float("outHigh", 0.0, 1.0, 1.0).title("Out white"),
            ]),
        node(node_type::CURVE, "Curve", category::ADJUST, vec![&CURVE], curve)
            .description("Reshape tones with a curve: lift shadows, add contrast, flatten highlights or carve shelves into a height. Works on gray and color.")
            .keywords(["remap", "tone", "spline", "contrast", "profile", "lut"])
            .inputs([color_in(), mask_in()])
            .outputs([color_out()])
            .params([param::curve(
                "curve",
                [CurvePoint::new(0.0, 0.0), CurvePoint::new(0.25, 0.18), CurvePoint::new(0.75, 0.82), CurvePoint::new(1.0, 1.0)],
            )
            .help("Input along the bottom, output up the side. Points never overshoot, so a rising curve stays rising.")]),
        node(node_type::HISTOGRAM_SCAN, "Histogram Scan", category::ADJUST, vec![&HISTOGRAM_SCAN], histogram_scan)
            .description("Turn a gray input into a mask: values below Position go black, above it white, with Contrast setting how hard the edge is.")
            .keywords(["threshold", "mask", "cutoff", "step", "binarize", "contrast"])
            .inputs([gray_in()])
            .outputs([gray_out()])
            .params([
                param::float("position", 0.0, 1.0, 0.5).help("The value where black turns to white. Higher leaves less white."),
                param::float("contrast", 0.0, 1.0, 0.5).help("0 keeps a soft ramp across the whole range, 1 is a hard cut."),
            ]),
        node(node_type::INVERT, "Invert", category::ADJUST, vec![&INVERT], invert)
            .description("Flip light and dark: black becomes white, peaks become pits. Alpha is kept.")
            .keywords(["negate", "flip", "opposite", "one minus"])
            .inputs([color_in(), mask_in()])
            .outputs([color_out()]),
        node(node_type::BLEND, "Blend", category::ADJUST, vec![&BLEND], blend)
            .description("Layer a foreground over a background with a blend mode, an opacity and an optional mask. Lighten keeps the higher of two heights.")
            .keywords(["mix", "combine", "composite", "layer", "multiply", "screen", "overlay", "add", "subtract", "max", "min", "height"])
            .inputs([
                PortSpec::new(port::A, "Background", port_type::COLOR),
                PortSpec::new(port::B, "Foreground", port_type::COLOR),
                mask_in(),
            ])
            .outputs([color_out()])
            .params([
                param::option("mode", BLEND_MODES, "normal").help("How the foreground combines with the background where it covers it."),
                param::float("opacity", 0.0, 1.0, 1.0),
            ]),
        node(node_type::BLUR, "Blur", category::ADJUST, blur_with_resolve, blur)
            .description("A smooth Gaussian blur that wraps across the tile edges. Softens noise, rounds shapes and feathers masks.")
            .keywords(["gaussian", "soften", "smooth", "feather", "defocus"])
            .inputs([color_in(), mask_in()])
            .outputs([color_out()])
            .params([param::float("radius", 0.0, 0.25, 0.01)
                .slider_min(0.0005)
                .slider_max(0.25)
                .logarithmic()
                .help("How far the blur spreads (its standard deviation), as a fraction of the tile width: 0.01 is 1%.")]),
        node(node_type::SLOPE_BLUR, "Slope Blur", category::ADJUST, vec![&SLOPE_BLUR], slope_blur)
            .description("Smear the input along the slopes of a gray map, following its flow from step to step. Eroded edges, drips, melted and grungy borders.")
            .keywords(["erosion", "smear", "drip", "flow", "grunge", "melt", "directional blur"])
            .inputs([color_in(), PortSpec::new(SLOPE_PORT, "Slope map", port_type::GRAY), mask_in()])
            .outputs([color_out()])
            .params([
                param::option("mode", SLOPE_BLUR_MODES, "blur").help("Blur averages along the way; Darkest and Brightest keep the extreme, which eats into or grows out of shapes."),
                param::float("intensity", 0.0, 0.25, 0.02).slider_min(0.001).slider_max(0.25).logarithmic().help("How far the smear reaches, as a fraction of the tile width."),
                param::int("samples", 2, 64, 16).help("Steps along the slope. More is smoother and slower."),
            ]),
        node(node_type::WARP, "Warp", category::ADJUST, vec![&WARP], warp)
            .description("Distort the input with a gray map: features bend around its bumps, or drift the way its values point. Wobbly bricks, swirled marble, organic cracks.")
            .keywords(["distort", "displace", "swirl", "bend", "domain warp", "turbulence", "wobble"])
            .inputs([color_in(), warp_by(), mask_in()])
            .outputs([color_out()])
            .params([
                param::option("mode", WARP_MODES, "slope").help("Along slopes: push where Warp by changes, more where it changes faster. Value as direction: push everywhere by Intensity, in the direction Warp by's value names (0 to 1 is a full turn)."),
                param::float("intensity", 0.0, 1.0, 0.1).slider_min(0.001).slider_max(1.0).logarithmic().help("How far the input moves, as a fraction of the tile width. Along slopes, that's where Warp by goes from black to white over a tenth of the tile."),
            ]),
        node(node_type::DIRECTIONAL_WARP, "Directional Warp", category::ADJUST, vec![&DIRECTIONAL_WARP], directional_warp)
            .description("Shift the input in one direction, further where the gray map is brighter. Streaks, drips, wind-blown grime and brushed smears.")
            .keywords(["distort", "displace", "streak", "shift", "smear", "drip", "offset"])
            .inputs([color_in(), warp_by(), mask_in()])
            .outputs([color_out()])
            .params([
                param::float("angle", 0.0, 360.0, 0.0).unit(UNIT_DEGREES).help("Direction to pull the input from, counter-clockwise from the right: 0° pulls from the right, 90° from above."),
                param::float("intensity", 0.0, 1.0, 0.05).slider_min(0.001).slider_max(1.0).logarithmic().help("How far the input moves where Warp by is white, as a fraction of the tile width."),
            ]),
        node(node_type::TRANSFORM, "Transform", category::ADJUST, vec![&TRANSFORM, &BLUR_HALVE], transform)
            .description("Move, rotate and repeat the input, always staying seamless. Rotation snaps to the nearest angle that still tiles.")
            .keywords(["offset", "move", "rotate", "scale", "tile", "repeat", "shift"])
            .inputs([color_in()])
            .outputs([color_out()])
            .params([
                param::vector2("offset", -1.0, 1.0, [0.0, 0.0]).step(0.01).help("Shift right and down, as a fraction of the tile."),
                param::float("rotation", 0.0, 360.0, 0.0).unit(UNIT_DEGREES).help("Clockwise. Snaps to the nearest angle that keeps the tile seamless: quarter and eighth turns at Repeat 1, finer steps with more repeats (an eighth turn repeats about 1.4 times)."),
                param::int("scale", 1, 16, 1).title("Repeat").help("How many times the input repeats across the tile."),
            ]),
    ]
}

fn levels(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let source = context.require_field(port::IN)?;
    let mask = mask_of(context)?;
    let writer = UniformWriter::new()
        .f32(p.number("inLow"))
        .f32(p.number("inHigh"))
        .f32(p.number("gamma"))
        .f32(p.number("outLow"))
        .f32(p.number("outHigh"));
    let output = per_texel_output(context, port::OUT, FieldKind::Color, &[&source, &mask])?;
    context.run(&LEVELS, Dispatch::new(writer).reads([&source, &mask]).write(&output))
}

fn curve(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let source = context.require_field(port::IN)?;
    let mask = mask_of(context)?;
    let table = context
        .recorder
        .storage(&joy_engine::compute::f32_bytes(&bake_curve(p.curve("curve"), CURVE_TABLE_SIZE)), "curve table");
    let writer = UniformWriter::new().u32(CURVE_TABLE_SIZE as u32);
    let output = per_texel_output(context, port::OUT, FieldKind::Color, &[&source, &mask])?;
    context.run(&CURVE, Dispatch::new(writer).reads([&source, &mask]).write(&output).table(&table))
}

fn blend(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let background = context.require_field(port::A)?;
    let foreground = context.require_field(port::B)?;
    let mask = mask_of(context)?;
    let writer = UniformWriter::new().u32(option_index(&BLEND_MODES, p.string("mode"))).f32(p.number("opacity"));
    let output = per_texel_output(context, port::OUT, FieldKind::Color, &[&background, &foreground, &mask])?;
    context.run(&BLEND, Dispatch::new(writer).reads([&background, &foreground, &mask]).write(&output))
}

fn invert(context: &mut NodeContext, _p: &ParamReader) -> EvalResult {
    let source = context.require_field(port::IN)?;
    let mask = mask_of(context)?;
    let output = per_texel_output(context, port::OUT, FieldKind::Color, &[&source, &mask])?;
    context.run(&INVERT, Dispatch::plain().reads([&source, &mask]).write(&output))
}

/// Passes a 1×1 input straight through (nothing to blur or move); returns whether it did.
fn pass_constant(context: &mut NodeContext, source: &Field) -> Result<bool, String> {
    if source.size() != 1 {
        return Ok(false);
    }
    let copy = context.copy_of(source);
    context.set_output(port::OUT, NodeValue::Field(copy))?;
    Ok(true)
}

fn blur(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let source = context.require_field(port::IN)?;
    let radius = p.number("radius");
    if source.size() == 1 || radius * f64::from(context.size()) < SMALLEST_SIGMA {
        let copy = context.copy_of(&source);
        return context.set_output(port::OUT, NodeValue::Field(copy));
    }
    let blurred = gaussian_blur(context, &source, radius, true)?;
    let mask = mask_of(context)?;
    let output = context.output(port::OUT)?;
    context.run(&BLUR_RESOLVE, Dispatch::plain().reads([&blurred, &source, &mask]).write(&output))
}

fn warp(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let source = context.require_field(port::IN)?;
    if pass_constant(context, &source)? {
        return Ok(());
    }
    let mode = p.string("mode");
    let intensity = p.number("intensity") * if mode == "slope" { WARP_SLOPE_SCALE } else { 1.0 };
    let writer = UniformWriter::new().f32(intensity).u32(option_index(&WARP_MODES, mode));
    let by = context.require_field(WARP_PORT)?;
    let mask = mask_of(context)?;
    let output = context.output(port::OUT)?;
    context.run(&WARP, Dispatch::new(writer).reads([&source, &by, &mask]).write(&output))
}

fn directional_warp(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let source = context.require_field(port::IN)?;
    if pass_constant(context, &source)? {
        return Ok(());
    }
    let angle = p.number("angle") * DEGREES;
    let intensity = p.number("intensity");

    // Texture space points y down, so "up" is negative y.
    let writer =
        UniformWriter::new().f32(deterministic::cos(angle) * intensity).f32(-deterministic::sin(angle) * intensity);
    let by = context.require_field(WARP_PORT)?;
    let mask = mask_of(context)?;
    let output = context.output(port::OUT)?;
    context.run(&DIRECTIONAL_WARP, Dispatch::new(writer).reads([&source, &by, &mask]).write(&output))
}

fn slope_blur(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let source = context.require_field(port::IN)?;
    if pass_constant(context, &source)? {
        return Ok(());
    }
    let writer = UniformWriter::new()
        .f32(p.number("intensity"))
        .i32(p.int("samples"))
        .u32(option_index(&SLOPE_BLUR_MODES, p.string("mode")));
    let slope = context.require_field(SLOPE_PORT)?;
    let mask = mask_of(context)?;
    let output = context.output(port::OUT)?;
    context.run(&SLOPE_BLUR, Dispatch::new(writer).reads([&source, &slope, &mask]).write(&output))
}

fn transform(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let source = context.require_field(port::IN)?;
    if pass_constant(context, &source)? {
        return Ok(());
    }

    // The nearest whole-number lattice vector to the requested rotation and repeat; whole-number matrix columns are
    // what keep the result seamless.
    let angle = p.number("rotation") * DEGREES;
    let repeat = p.number("scale");
    let mut across = js::round(repeat * deterministic::cos(angle));
    let down = js::round(repeat * deterministic::sin(angle));
    if across == 0.0 && down == 0.0 {
        across = 1.0;
    }

    // Read pre-shrunk copies bracketing the shrink so repeats don't alias.
    let detail = deterministic::log2(js::hypot(&[across, down]));
    let finer_level = (detail + 1e-6).floor();
    let level_blend = js::max(0.0, detail - finer_level);
    let finer_level = finer_level.max(0.0) as usize;
    let count = if level_blend > 1e-4 { finer_level + 1 } else { finer_level };
    let chain = mip_chain(context, &source, count)?;
    let finer = chain[finer_level].clone();
    let coarser = chain[chain.len() - 1].clone();
    let [offset_x, offset_y] = p.vector2("offset");
    let writer =
        UniformWriter::new().f32(across).f32(-down).f32(down).f32(across).f32(offset_x).f32(offset_y).f32(level_blend);
    let output = context.output(port::OUT)?;
    context.run(&TRANSFORM, Dispatch::new(writer).reads([&finer, &coarser]).write(&output))
}

fn histogram_scan(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let source = context.require_field(port::IN)?;
    let writer =
        UniformWriter::new().f32(p.number("position")).f32(js::max((1.0 - p.number("contrast")) * 0.5, 0.0005));
    let output = per_texel_output(context, port::OUT, FieldKind::Gray, &[&source])?;
    context.run(&HISTOGRAM_SCAN, Dispatch::new(writer).reads([&source]).write(&output))
}
