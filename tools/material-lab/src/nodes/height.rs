// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Height analysis: normals, occlusion, curvature and edges measured from a gray height.

use super::adjust::{
    blur_kernels,
    gaussian_blur,
};
use super::{
    EvalResult,
    LabNodeDefinition,
    gray_in,
    gray_out,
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
    FieldKind,
    NodeValue,
};
use crate::shaders::{
    lib,
    nodes as source,
};
use joy_engine::node_graph::js;
use joy_engine::node_graph::{
    ParamReader,
    ParamSpec,
    PortSpec,
    param,
};

pub static NORMAL: KernelSpec =
    kernel("normal", source::NORMAL, "normalMap", 1, &[Rgba32Float]).libraries(&[lib::SHADING]);
pub static OCCLUSION: KernelSpec = kernel("occlusion", source::OCCLUSION, "occlusion", 1, &[R32Float]);
pub static CURVATURE: KernelSpec =
    kernel("curvature", source::CURVATURE, "curvature", 2, &[R32Float, R32Float, R32Float]);
pub static EDGE_MASK: KernelSpec = kernel("edge detect", source::EDGE_DETECT, "edgeMask", 1, &[R32Float]);
pub static EDGE_DETECT: KernelSpec = kernel("edge detect", source::EDGE_DETECT, "edgeDetect", 1, &[R32Float]);

// A flat, upward normal encoded as a color.
const FLAT_NORMAL: [f64; 4] = [0.5, 0.5, 1.0, 1.0];

const NORMAL_FORMATS: [(&str, &str); 2] = [("opengl", "OpenGL (green up)"), ("directx", "DirectX (green down)")];

/// Occlusion quality levels: (id, title, slices (each looks both ways), steps along each way).
const OCCLUSION_QUALITY: [(&str, &str, u32, u32); 3] =
    [("low", "Draft", 4, 8), ("medium", "Balanced", 8, 12), ("high", "High", 16, 16)];

// Curvature reads height differences this many times larger at Strength 1.
const CURVATURE_GAIN: f64 = 8.0;

// A Gaussian's full width at half maximum is this many sigma.
const HALF_MAXIMUM_WIDTH: f64 = 2.3548;

// Edge Detect's blur is never narrower than this many texels, so the gradient it measures stays smooth.
const SMALLEST_EDGE_SIGMA: f64 = 0.75;

fn height_in() -> PortSpec {
    PortSpec::new(port::IN, "Height", port_type::GRAY)
}

/// How tall the 0…1 height range stands, as a fraction of the tile width (the same meaning as the Output node's
/// relief).
fn relief_param(fallback: f64, help: &str) -> ParamSpec {
    param::float("relief", 0.0, 0.5, fallback).slider_min(0.001).slider_max(0.5).logarithmic().help(help)
}

pub fn nodes() -> Vec<LabNodeDefinition> {
    let mut curvature_kernels = blur_kernels();
    curvature_kernels.push(&CURVATURE);
    let mut edge_kernels = blur_kernels();
    edge_kernels.extend([&EDGE_MASK, &EDGE_DETECT]);
    vec![
        node(node_type::NORMAL, "Normal", category::HEIGHT, vec![&NORMAL], normal)
            .description("Turn a height into a tangent-space normal map, for detail normals or for exporting.")
            .keywords(["normal map", "bump", "tangent", "height to normal", "derivative"])
            .inputs([height_in()])
            .outputs([PortSpec::new(port::OUT, "Normal", port_type::COLOR)])
            .params([
                relief_param(0.02, "How tall the 0…1 height range stands, as a fraction of the tile width. Match the material's relief so normals and displacement agree."),
                param::option("format", NORMAL_FORMATS, "opengl").help("OpenGL suits Joy Engine, glTF and Blender; DirectX suits Unreal."),
            ]),
        node(node_type::OCCLUSION, "Occlusion", category::HEIGHT, vec![&OCCLUSION], occlusion)
            .description("Ambient occlusion from a height: white where the surface sees open sky, darker in pits, cracks and the feet of bumps.")
            .keywords(["ao", "ambient occlusion", "cavity", "shadow", "crevice", "hbao", "gtao"])
            .inputs([height_in()])
            .outputs([PortSpec::new(port::OUT, "Occlusion", port_type::GRAY)])
            .params([
                relief_param(0.1, "How tall the 0…1 height range stands, as a fraction of the tile width. Deeper relief, darker crevices; the material's own relief is the physically matching value."),
                param::float("radius", 0.001, 0.25, 0.03).logarithmic().help("How far around each point to look for walls, as a fraction of the tile width."),
                param::float("strength", 0.0, 4.0, 1.0).help("1 is physically based; higher deepens the shadows, lower lightens them."),
                param::option("quality", OCCLUSION_QUALITY.map(|(id, title, _, _)| (id, title)), "medium").help("More directions and steps: smoother, slower."),
            ]),
        node(node_type::CURVATURE, "Curvature", category::HEIGHT, curvature_kernels, curvature)
            .description("Find convex edges and concave cavities in a height: mid-gray is flat, brighter is a ridge or corner, darker a crease or pit. Drives edge wear and dirt.")
            .keywords(["edges", "wear", "cavity", "convex", "concave", "laplacian", "ridges", "creases"])
            .inputs([height_in()])
            .outputs([
                PortSpec::new(port::OUT, "Curvature", port_type::GRAY),
                PortSpec::new("convex", "Convex", port_type::GRAY),
                PortSpec::new("concave", "Concave", port_type::GRAY),
            ])
            .params([
                param::float("radius", 0.0005, 0.1, 0.004).logarithmic().help("Size of the features it responds to, as a fraction of the tile width: small for crisp edges, large for broad shapes."),
                param::float("strength", 0.0, 16.0, 1.0).slider_min(0.05).slider_max(16.0).logarithmic().help("Contrast of the result."),
            ]),
        node(node_type::EDGE_DETECT, "Edge Detect", category::HEIGHT, edge_kernels, edge_detect)
            .description("Draw lines along the borders of a gray shape: cut it at a threshold, then trace the outline at a chosen width. Grout lines, panel seams, outlines for wear.")
            .keywords(["outline", "border", "contour", "seams", "lines", "sobel", "edges"])
            .inputs([gray_in()])
            .outputs([gray_out()])
            .params([
                param::float("threshold", 0.0, 1.0, 0.5).help("The value the outline follows: where the input crosses it."),
                param::float("width", 0.0005, 0.1, 0.004).logarithmic().help("Line width, as a fraction of the tile width."),
                param::float("softness", 0.0, 1.0, 0.3).help("0 is a crisp line, 1 fades out from its center."),
            ]),
    ]
}

fn normal(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let height = context.require_field(port::IN)?;
    if height.size() == 1 {
        let flat = context.constant(FieldKind::Color, &FLAT_NORMAL);
        return context.set_output(port::OUT, NodeValue::Field(flat));
    }
    let writer =
        UniformWriter::new().f32(p.number("relief")).f32(if p.string("format") == "directx" { -1.0 } else { 1.0 });
    let output = context.output(port::OUT)?;
    context.run(&NORMAL, Dispatch::new(writer).reads([&height]).write(&output))
}

fn occlusion(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let height = context.require_field(port::IN)?;
    if height.size() == 1 {
        let open = context.constant(FieldKind::Gray, &[1.0]);
        return context.set_output(port::OUT, NodeValue::Field(open));
    }
    let choices = OCCLUSION_QUALITY.map(|(id, title, _, _)| (id, title));
    let (_, _, slices, steps) = OCCLUSION_QUALITY[option_index(&choices, p.string("quality")) as usize];
    let writer = UniformWriter::new()
        .f32(p.number("relief"))
        .f32(p.number("radius"))
        .f32(p.number("strength"))
        .u32(slices)
        .u32(steps);
    let output = context.output(port::OUT)?;
    context.run(&OCCLUSION, Dispatch::new(writer).reads([&height]).write(&output))
}

fn curvature(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let height = context.require_field(port::IN)?;
    if height.size() == 1 {
        for (port, value) in [(port::OUT, 0.5), ("convex", 0.0), ("concave", 0.0)] {
            let constant = context.constant(FieldKind::Gray, &[value]);
            context.set_output(port, NodeValue::Field(constant))?;
        }
        return Ok(());
    }
    let surroundings = gaussian_blur(context, &height, p.number("radius"), false)?;
    let writer = UniformWriter::new().f32(p.number("strength") * CURVATURE_GAIN);
    let (out, convex, concave) = (context.output(port::OUT)?, context.output("convex")?, context.output("concave")?);
    context.run(
        &CURVATURE,
        Dispatch::new(writer).reads([&height, &surroundings]).write(&out).write(&convex).write(&concave),
    )
}

fn edge_detect(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let source = context.require_field(port::IN)?;
    if source.size() == 1 {
        let none = context.constant(FieldKind::Gray, &[0.0]);
        return context.set_output(port::OUT, NodeValue::Field(none));
    }
    let size = f64::from(context.size());
    let sigma = js::max(p.number("width") / HALF_MAXIMUM_WIDTH, SMALLEST_EDGE_SIGMA / size);

    // The soft step's width never drops below about a texel's worth of the response, so even a crisp line is
    // anti-aliased, and never exceeds the response's 0…1 range, so the background stays black.
    let softness = js::min(js::max(p.number("softness"), 1.2 / (sigma * size)), 1.0);
    let mask = context.scratch(FieldKind::Gray, None);
    let writer = UniformWriter::new().f32(p.number("threshold")).f32(sigma).f32(softness);
    context.run(&EDGE_MASK, Dispatch::new(writer.clone()).reads([&source]).write(&mask))?;
    let blurred = gaussian_blur(context, &mask, sigma, false)?;
    let output = context.output(port::OUT)?;
    context.run(&EDGE_DETECT, Dispatch::new(writer).reads([&blurred]).write(&output))
}
