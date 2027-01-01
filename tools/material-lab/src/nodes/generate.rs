// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Generators: uniform values, tileable noise and cells, gradients, shapes and imported images.

use super::{
    DEGREES,
    EvalResult,
    LabNodeDefinition,
    UNIT_DEGREES,
    color_out,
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
    WriteFormat::*,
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
use joy_engine::math::deterministic;
use joy_engine::node_graph::js;
use joy_engine::node_graph::{
    ParamReader,
    PortSpec,
    param,
};

pub static NOISE: KernelSpec =
    kernel("noise", source::NOISE, "noise", 0, &[R32Float]).libraries(&[lib::HASH, lib::NOISE]);
pub static CELLS: KernelSpec =
    kernel("cells", source::CELLS, "cells", 0, &[R32Float, R32Float]).libraries(&[lib::HASH, lib::NOISE]);
pub static GRADIENT: KernelSpec = kernel("gradient", source::GRADIENT, "gradient", 0, &[R32Float]);
pub static SHAPE: KernelSpec = kernel("shape", source::SHAPE, "shape", 0, &[R32Float]);
pub static IMAGE: KernelSpec = kernel("image", source::IMAGE, "image", 1, &[Rgba32Float]);

pub const NOISE_STYLES: [(&str, &str); 4] =
    [("fbm", "Clouds (fBm)"), ("ridged", "Ridged"), ("billow", "Billow"), ("value", "Blotches (value)")];
pub const CELL_MODES: [(&str, &str); 6] = [
    ("f1", "Distance"),
    ("f2", "Second distance"),
    ("edges", "Edges"),
    ("stones", "Stones"),
    ("cracks", "Cracks"),
    ("flat", "Flat cells"),
];
pub const CELL_METRICS: [(&str, &str); 3] = [("euclidean", "Round"), ("manhattan", "Diamond"), ("chebyshev", "Square")];
pub const GRADIENT_KINDS: [(&str, &str); 4] =
    [("linear", "Linear"), ("radial", "Radial"), ("angular", "Angular"), ("diamond", "Diamond")];
pub const SHAPES: [(&str, &str); 8] = [
    ("circle", "Circle"),
    ("square", "Square"),
    ("ring", "Ring"),
    ("polygon", "Polygon"),
    ("star", "Star"),
    ("cone", "Cone"),
    ("pyramid", "Pyramid"),
    ("gaussian", "Soft spot (gaussian)"),
];
pub const SHAPE_PROFILES: [(&str, &str); 3] = [("flat", "Flat"), ("bevel", "Bevel"), ("dome", "Dome")];

// Shapes drawn from an outline, which take a profile and softness.
const OUTLINE_SHAPES: [&str; 5] = ["circle", "square", "ring", "polygon", "star"];

/// The whole-number wave vector closest to `angle` (degrees, counter- clockwise on screen) with `repeat` ramps along
/// its longer axis. Whole numbers on both axes are what make a linear ramp tile, so the angle snaps to the directions
/// that allow it; more repeats allow finer angles.
pub fn linear_wave(angle: f64, repeat: f64) -> [f64; 2] {
    let x = deterministic::cos(angle * DEGREES);
    let y = -deterministic::sin(angle * DEGREES);
    let scale = repeat / js::max(x.abs(), y.abs());
    [js::round(x * scale), js::round(y * scale)]
}

pub fn nodes() -> Vec<LabNodeDefinition> {
    vec![
        node(node_type::UNIFORM_GRAY, "Uniform Gray", category::GENERATE, vec![], uniform_gray)
            .description("One gray value everywhere: a roughness, a mask level, a flat height.")
            .keywords(["constant", "value", "flat", "number"])
            .outputs([gray_out()])
            .params([param::float("value", 0.0, 1.0, 0.5)]),
        node(node_type::UNIFORM_COLOR, "Uniform Color", category::GENERATE, vec![], uniform_color)
            .description("One color everywhere.")
            .keywords(["constant", "solid", "fill", "rgb"])
            .outputs([color_out()])
            .params([param::color("color", [0.8, 0.45, 0.3]), param::float("alpha", 0.0, 1.0, 1.0).title("Opacity")]),
        node(node_type::NOISE, "Noise", category::GENERATE, vec![&NOISE], noise)
            .description("Tileable fractal noise: soft clouds, ridged veins, billowy lumps or blotchy value noise. Scale is how many features fit across the tile.")
            .keywords(["perlin", "fbm", "fractal", "clouds", "ridged", "billow", "turbulence", "value", "grunge"])
            .outputs([gray_out()])
            .params([
                param::option("style", NOISE_STYLES, "fbm"),
                param::int("scale", 1, 64, 6).help("Features across the tile. Whole numbers keep the noise seamless."),
                param::float("stretch", 0.1, 10.0, 1.0).logarithmic().help("Above 1 stretches features sideways (wood grain, brushed metal); below 1, up and down."),
                param::int("octaves", 1, 10, 5).title("Detail").help("Layers of finer noise added on top."),
                param::float("roughness", 0.0, 1.0, 0.5).title("Detail strength").help("How strongly each finer layer shows."),
                param::float("contrast", 0.0, 4.0, 1.0),
                param::float("balance", -0.5, 0.5, 0.0).help("Shifts the result darker or lighter."),
                param::seed(),
            ]),
        node(node_type::CELLS, "Cells", category::GENERATE, vec![&CELLS], cells)
            .description("Tileable Voronoi cells, the pattern behind stones, scales, cracked mud and crackle glaze. Cell ID gives each cell its own random gray.")
            .keywords(["voronoi", "worley", "cellular", "stones", "cobbles", "crackle", "cracks", "scales", "mud", "plates"])
            .outputs([gray_out(), PortSpec::new(port::ID, "Cell ID", port_type::GRAY)])
            .params([
                param::option("mode", CELL_MODES, "f1").title("Pattern").help("Distance: dark at each cell's center, brightening outward. Edges: bright cells with creases at the borders. Stones: rounded, even-edged cells. Cracks: bright lines along the borders. Flat cells: one random gray per cell."),
                param::option("metric", CELL_METRICS, "euclidean").title("Distance shape").help("Round gives natural cells; Diamond and Square give angular, crystalline ones."),
                param::int("scale", 1, 64, 8).help("Cells across the tile."),
                param::float("jitter", 0.0, 1.0, 0.9).help("How far cell centers wander from a square grid; 0 lines them up."),
                param::float("edgeWidth", 0.01, 1.0, 0.25).title("Edge width").help("Edges and Stones: how far the slope reaches in from each border, as a share of a cell. Cracks: the width of the lines.").visible_when("mode", ["edges", "stones", "cracks"]),
                param::float("softness", 0.0, 1.0, 0.3).help("How gradually the cracks fade out at their sides.").visible_when("mode", ["cracks"]),
                param::seed(),
            ]),
        node(node_type::GRADIENT, "Gradient", category::GENERATE, vec![&GRADIENT], gradient)
            .description("A smooth ramp from dark to light: straight, round, sweeping around a point, or diamond-shaped. Repeat it for stripes, rings and rays.")
            .keywords(["ramp", "linear", "radial", "angular", "diamond", "stripes", "rings", "fade", "sawtooth", "triangle"])
            .outputs([gray_out()])
            .params([
                param::option("kind", GRADIENT_KINDS, "linear").title("Type"),
                param::float("angle", 0.0, 360.0, 90.0).unit(UNIT_DEGREES).help("Linear: the direction the ramp rises in (90 rises upward). It snaps to directions that tile; more repeats allow finer angles. Angular: where the sweep starts. Diamond: turns it (45 makes a square).").visible_when("kind", ["linear", "angular", "diamond"]),
                param::int("repeat", 1, 32, 1).help("Ramps across the tile: stripes for linear, rings for radial and diamond, rays for angular."),
                param::bool("mirror", false).help("Rise and fall within each repeat instead of dropping back sharply."),
                param::float("offset", 0.0, 1.0, 0.0).help("Slides the ramp along its direction, in repeats."),
                param::int("tiling", 1, 16, 1).title("Tiles").help("Repeats the whole gradient in a grid across the tile.").visible_when("kind", ["radial", "angular", "diamond"]),
            ]),
        node(node_type::SHAPE, "Shape", category::GENERATE, vec![&SHAPE], shape)
            .description("A circle, square, ring, polygon, star or soft bump, alone or repeated in a grid. Use it as a mask, or as height for studs, rivets and bumps.")
            .keywords(["circle", "disc", "dot", "square", "ring", "polygon", "hexagon", "star", "cone", "pyramid", "gaussian", "bump", "stud", "rivet", "mask"])
            .outputs([gray_out()])
            .params([
                param::option("shape", SHAPES, "circle"),
                param::option("profile", SHAPE_PROFILES, "flat").help("The shape's cross-section as height: a flat mask, a straight bevel or a rounded dome.").visible_when("shape", OUTLINE_SHAPES),
                param::float("size", 0.0, 1.0, 0.6).help("Width as a share of the tile, or of one grid cell when tiled."),
                param::float("softness", 0.0, 1.0, 0.05).help("Flat: how blurred the edge is. Bevel and dome: how far in from the edge the slope reaches (1 slopes all the way to the middle).").visible_when("shape", OUTLINE_SHAPES),
                param::float("corner", 0.0, 0.5, 0.0).title("Corner radius").help("Rounds the corners; 0.5 makes a circle.").visible_when("shape", ["square"]),
                param::float("thickness", 0.01, 0.5, 0.1).help("The ring's width.").visible_when("shape", ["ring"]),
                param::int("sides", 3, 16, 6).help("Polygon sides, or star points.").visible_when("shape", ["polygon", "star"]),
                param::float("inner", 0.1, 1.0, 0.55).title("Inner radius").help("How deep the dips between the star's points go; 1 gives a plain polygon.").visible_when("shape", ["star"]),
                param::float("rotation", 0.0, 360.0, 0.0).unit(UNIT_DEGREES),
                param::int("tiling", 1, 32, 1).title("Tiles").help("Repeats the shape in a grid across the tile."),
            ]),
        node(node_type::IMAGE, "Image", category::GENERATE, vec![&IMAGE], image)
            .description("A picture from a file: a photo, a scanned texture or a heightmap, stretched over the tile. Tiles repeats it; photos tile seamlessly only if their edges already match.")
            .keywords(["picture", "photo", "bitmap", "file", "import", "png", "jpeg", "webp", "scan", "heightmap", "texture", "decal"])
            .outputs([color_out()])
            .params([
                param::asset("image", "image/png,image/jpeg,image/webp").help("PNG keeps 16-bit heightmaps smooth; JPEG and WebP load at 8 bits."),
                param::int("tiles", 1, 32, 1).help("Copies of the picture across the tile."),
            ]),
    ]
}

fn uniform_gray(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let field = context.constant(FieldKind::Gray, &[p.number("value")]);
    context.set_output(port::OUT, NodeValue::Field(field))
}

fn uniform_color(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let [r, g, b] = p.color("color");
    let field = context.constant(FieldKind::Color, &[r, g, b, p.number("alpha")]);
    context.set_output(port::OUT, NodeValue::Field(field))
}

fn noise(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let scale = p.number("scale");
    let stretch = p.number("stretch");
    let period_x = js::max(1.0, js::round(scale / js::max(stretch, 1.0)));
    let period_y = js::max(1.0, js::round(scale * js::min(stretch, 1.0)));
    let writer = UniformWriter::new()
        .i32(period_x as i64)
        .i32(period_y as i64)
        .i32(p.int("octaves"))
        .u32(option_index(&NOISE_STYLES, p.string("style")))
        .f32(p.number("roughness"))
        .u32(context.seed)
        .f32(p.number("contrast"))
        .f32(p.number("balance"));
    let out = context.output(port::OUT)?;
    context.run(&NOISE, Dispatch::new(writer).write(&out))
}

fn cells(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let writer = UniformWriter::new()
        .i32(p.int("scale"))
        .u32(option_index(&CELL_MODES, p.string("mode")))
        .u32(option_index(&CELL_METRICS, p.string("metric")))
        .u32(context.seed)
        .f32(p.number("jitter"))
        .f32(p.number("edgeWidth"))
        .f32(p.number("softness"))
        .u32(0);
    let out = context.output(port::OUT)?;
    let id = context.output(port::ID)?;
    context.run(&CELLS, Dispatch::new(writer).write(&out).write(&id))
}

fn gradient(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let repeat = p.number("repeat");
    let [wave_x, wave_y] = linear_wave(p.number("angle"), repeat);
    let writer = UniformWriter::new()
        .u32(option_index(&GRADIENT_KINDS, p.string("kind")))
        .u32(u32::from(p.bool("mirror")))
        .f32(p.number("tiling"))
        .f32(repeat)
        .f32(p.number("angle") * DEGREES)
        .f32(p.number("offset"))
        .f32(wave_x)
        .f32(wave_y);
    let out = context.output(port::OUT)?;
    context.run(&GRADIENT, Dispatch::new(writer).write(&out))
}

fn shape(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let writer = UniformWriter::new()
        .u32(option_index(&SHAPES, p.string("shape")))
        .u32(option_index(&SHAPE_PROFILES, p.string("profile")))
        .f32(p.number("tiling"))
        .f32(p.number("size") * 0.5)
        .f32(p.number("softness"))
        .f32(p.number("corner") * 2.0)
        .f32(p.number("thickness") * 0.5)
        .f32(p.number("sides"))
        .f32(p.number("inner"))
        .f32(p.number("rotation") * DEGREES);
    let out = context.output(port::OUT)?;
    context.run(&SHAPE, Dispatch::new(writer).write(&out))
}

fn image(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let asset = p.string("image");
    if asset.is_empty() {
        return Err("Choose an image file.".to_owned());
    }
    let Some(picture) = context.load_image(asset)? else {
        return Err("This image is missing from the document; choose the file again.".to_owned());
    };
    let writer = UniformWriter::new().f32(p.number("tiles"));
    let out = context.output(port::OUT)?;
    context.run(&IMAGE, Dispatch::new(writer).read(&picture).write(&out))
}
