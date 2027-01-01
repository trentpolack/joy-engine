// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Patterns: regular and scattered layouts (bricks, tiles, cloth, scratches, splats). Every count that sets a repeat is
//! a whole number, rounded where a layout needs it, so every pattern tiles.

use super::{
    DEGREES,
    EvalResult,
    LabNodeDefinition,
    UNIT_DEGREES,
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
    WriteFormat::R32Float,
    kernel,
};
use crate::gpu::node_context::NodeContext;
use crate::gpu::recorder::Dispatch;
use crate::gpu::textures::FieldKind;
use crate::shaders::{
    lib,
    nodes as source,
};
use joy_engine::node_graph::js;
use joy_engine::node_graph::{
    ParamReader,
    PortSpec,
    param,
};

pub static BRICKS: KernelSpec =
    kernel("bricks", source::BRICKS, "bricks", 0, &[R32Float, R32Float, R32Float]).libraries(&[lib::HASH, lib::NOISE]);
pub static TILES: KernelSpec =
    kernel("tiles", source::TILES, "tiles", 0, &[R32Float, R32Float, R32Float]).libraries(&[lib::HASH, lib::NOISE]);
pub static CHECKER: KernelSpec = kernel("checker", source::CHECKER, "checker", 0, &[R32Float]);
pub static WEAVE: KernelSpec =
    kernel("weave", source::WEAVE, "weave", 0, &[R32Float, R32Float]).libraries(&[lib::HASH, lib::NOISE]);
pub static SCRATCHES: KernelSpec =
    kernel("scratches", source::SCRATCHES, "scratches", 0, &[R32Float]).libraries(&[lib::HASH, lib::NOISE]);
pub static SPLATTER: KernelSpec =
    kernel("splatter", source::SPLATTER, "splatter", 1, &[R32Float]).libraries(&[lib::HASH, lib::NOISE]);

pub const EDGE_PROFILES: [(&str, &str); 3] = [("rounded", "Rounded"), ("bevel", "Bevel"), ("pillow", "Pillow")];
const EDGE_PROFILE_HELP: &str =
    "How edges fall away to the gaps: Rounded eases over, Bevel is a straight chamfer, Pillow is soft at both ends.";
pub const TILE_LAYOUTS: [(&str, &str); 3] = [("grid", "Grid"), ("herringbone", "Herringbone"), ("hexagon", "Hexagons")];
pub const WEAVES: [(&str, &str); 3] = [("plain", "Plain"), ("twill", "Twill"), ("basket", "Basket")];
pub const SPLAT_SHAPES: [(&str, &str); 3] = [("round", "Round"), ("square", "Square"), ("star", "Star")];
pub const SPLAT_BLENDS: [(&str, &str); 2] = [("max", "Lighten"), ("add", "Add")];

const PATTERN_PORT: &str = "pattern";

// Most scratches one grid cell may hold (matches the kernel).
const MAX_SCRATCHES_PER_CELL: f64 = 16.0;

fn height_out() -> PortSpec {
    PortSpec::new(port::HEIGHT, "Height", port_type::GRAY)
}

fn mask_out() -> PortSpec {
    PortSpec::new(port::MASK, "Mask", port_type::GRAY)
}

/// The repeat counts the tiles kernel draws for a layout and the requested count: herringbone repeats every four plank
/// widths (two plank lengths), and hexagon rows come in pairs, as close to regular as the tile allows.
pub fn tile_counts(layout: &str, count: f64) -> (f64, f64) {
    match layout {
        "herringbone" => {
            let planks = 4.0 * js::max(1.0, (count / 2.0).ceil());
            (planks, planks)
        }
        "hexagon" => (count, js::max(2.0, 2.0 * js::round(count / 3f64.sqrt()))),
        _ => (count, count),
    }
}

/// The scatter grid for scratches: cells as large as a scratch's reach, so a texel only checks its eight neighbors,
/// unless that would crowd too many scratches into a cell; then smaller cells and a wider search. Returns (grid, reach,
/// scratches per cell).
pub fn scratch_grid(count: f64, length: f64, width: f64) -> (f64, f64, f64) {
    let half_reach = length * 0.5 + width;
    let mut grid = js::max(1.0, (1.0 / half_reach).floor());
    if count / (grid * grid) > MAX_SCRATCHES_PER_CELL {
        grid = (count / MAX_SCRATCHES_PER_CELL).sqrt().ceil();
    }
    (grid, js::max(1.0, (half_reach * grid).ceil()), count / (grid * grid))
}

pub fn nodes() -> Vec<LabNodeDefinition> {
    vec![
        node(node_type::BRICKS, "Bricks", category::PATTERN, vec![&BRICKS], bricks)
            .description("Bricks laid in rows with mortar between them, as height. Brick ID gives each brick its own random gray for varying color and wear; Mask separates bricks from mortar.")
            .keywords(["brick", "wall", "masonry", "mortar", "bond", "running bond", "stretcher", "pavers", "blocks"])
            .outputs([height_out(), PortSpec::new(port::ID, "Brick ID", port_type::GRAY), mask_out()])
            .params([
                param::int("columns", 1, 32, 4).help("Bricks across the tile."),
                param::int("rows", 1, 64, 8).help("Rows of bricks down the tile. With an offset, an even number keeps the bond unbroken where the tile repeats."),
                param::float("offset", 0.0, 1.0, 0.5).help("How far every other row shifts, in bricks: 0.5 is a classic running bond, 0 stacks them."),
                param::float("mortar", 0.0, 0.5, 0.08).help("Gap between bricks, as a share of a brick's height."),
                param::float("bevel", 0.0, 1.0, 0.25).help("How far in from the edges the bricks round off; 1 slopes all the way to the middle."),
                param::option("profile", EDGE_PROFILES, "rounded").title("Edge profile").help(EDGE_PROFILE_HELP),
                param::float("variation", 0.0, 1.0, 0.2).title("Height variation").help("Sinks bricks by random amounts so they don't sit perfectly flush."),
                param::seed(),
            ]),
        node(node_type::TILES, "Tiles", category::PATTERN, vec![&TILES], tiles)
            .description("Square tiles, herringbone planks or hexagons with grout between them, as height. Tile ID gives each tile its own random gray; Mask separates tiles from grout.")
            .keywords(["tiles", "tile", "grout", "floor", "herringbone", "parquet", "hexagon", "hex", "honeycomb", "pavers", "mosaic"])
            .outputs([height_out(), PortSpec::new(port::ID, "Tile ID", port_type::GRAY), mask_out()])
            .params([
                param::option("layout", TILE_LAYOUTS, "grid"),
                param::int("count", 1, 64, 6).title("Tiles across").help("Tiles (or plank lengths) across the tile. Herringbone rounds up to an even number, and hexagons stretch a little to fit, so the pattern stays seamless."),
                param::float("grout", 0.0, 0.5, 0.06).help("Gap between tiles, as a share of a tile's width (a plank's width for herringbone)."),
                param::float("bevel", 0.0, 1.0, 0.15).help("How far in from the edges the tiles round off; 1 slopes all the way to the middle."),
                param::option("profile", EDGE_PROFILES, "rounded").title("Edge profile").help(EDGE_PROFILE_HELP),
                param::float("variation", 0.0, 1.0, 0.15).title("Height variation").help("Sinks tiles by random amounts so they don't sit perfectly flush."),
                param::seed(),
            ]),
        node(node_type::CHECKER, "Checker", category::PATTERN, vec![&CHECKER], checker)
            .description("A checkerboard of black and white squares, crisp or softly blended.")
            .keywords(["checkerboard", "chess", "squares", "grid", "alternating"])
            .outputs([gray_out()])
            .params([
                param::int("count", 1, 32, 4).title("Repeats").help("Pairs of squares across the tile: 4 makes an 8 × 8 board."),
                param::float("softness", 0.0, 1.0, 0.0).help("Blurs the borders; 1 blends the squares into soft waves."),
            ]),
        node(node_type::WEAVE, "Weave", category::PATTERN, vec![&WEAVE], weave)
            .description("Woven cloth as height: threads passing over and under each other in a plain, twill (denim) or basket weave. Warp / Weft tells the two thread directions apart for two-tone fabrics.")
            .keywords(["fabric", "cloth", "textile", "weave", "woven", "canvas", "linen", "denim", "twill", "basket", "burlap", "threads"])
            .outputs([height_out(), PortSpec::new(port::ID, "Warp / Weft", port_type::GRAY)])
            .params([
                param::option("weave", WEAVES, "plain").title("Weave").help("Plain: simple over-under. Twill: diagonal ribs, like denim. Basket: threads in pairs."),
                param::int("count", 2, 128, 24).title("Threads").help("Threads across the tile each way, rounded to fit the weave's repeat so it tiles."),
                param::float("width", 0.3, 1.0, 0.85).title("Thread width").help("How much of the space each thread fills; lower leaves gaps."),
                param::float("fuzz", 0.0, 1.0, 0.4).help("Twisted fibers along each thread."),
                param::float("variation", 0.0, 1.0, 0.3).help("Uneven threads: random thickness, loft and wander."),
                param::seed(),
            ]),
        node(node_type::SCRATCHES, "Scratches", category::PATTERN, vec![&SCRATCHES], scratches)
            .description("Fine scratches scattered over the surface, white where scratched. Great for worn metal and plastic, as roughness or a shallow height.")
            .keywords(["scratches", "scratch", "scuffs", "wear", "lines", "brushed", "worn", "damage", "metal"])
            .outputs([gray_out()])
            .params([
                param::int("count", 1, 1000, 80).help("Roughly how many scratches cover the tile."),
                param::float("length", 0.01, 1.0, 0.25).help("Length as a share of the tile's width."),
                param::float("lengthVariation", 0.0, 1.0, 0.6).title("Length variation").help("Makes some scratches shorter than others."),
                param::float("width", 0.0005, 0.02, 0.002).logarithmic().help("Width as a share of the tile's width: 0.001 is about a pixel at 1024. Scratches taper to points at both ends."),
                param::float("angle", 0.0, 180.0, 30.0).unit(UNIT_DEGREES).help("The main direction, counter-clockwise from horizontal."),
                param::float("spread", 0.0, 1.0, 0.3).title("Angle spread").help("0 keeps every scratch at the angle; 1 points them every which way."),
                param::float("depthVariation", 0.0, 1.0, 0.6).title("Depth variation").help("Makes some scratches fainter (and finer) than others."),
                param::seed(),
            ]),
        node(node_type::SPLATTER, "Splatter", category::PATTERN, vec![&SPLATTER], splatter)
            .description("Scatters blobs at random positions, sizes and angles: pebbles, spots, stains, rivets. Wire anything into Pattern to scatter that instead.")
            .keywords(["scatter", "splat", "spots", "dots", "pebbles", "stamp", "tile sampler", "random", "blobs", "speckles"])
            .inputs([PortSpec::new(PATTERN_PORT, "Pattern", port_type::GRAY).optional()])
            .outputs([gray_out()])
            .params([
                param::option("shape", SPLAT_SHAPES, "round").help("The blob to scatter when nothing is wired into Pattern."),
                param::int("count", 1, 64, 8).help("Blobs along each side of the tile, one per cell of a grid: 8 scatters 64."),
                param::float("size", 0.05, 4.0, 0.8).help("Blob size as a share of the grid spacing; above 1 they overlap."),
                param::float("sizeVariation", 0.0, 1.0, 0.5).title("Size variation"),
                param::float("rotationVariation", 0.0, 1.0, 1.0).title("Rotation variation").help("How freely blobs turn; 0 keeps them upright."),
                param::float("valueVariation", 0.0, 1.0, 0.4).title("Value variation").help("Makes some blobs darker than others."),
                param::float("jitter", 0.0, 1.0, 1.0).help("How far blobs wander from an even grid."),
                param::float("softness", 0.0, 1.0, 0.5).help("How gradually the built-in blob fades at its edge."),
                param::option("blend", SPLAT_BLENDS, "max").help("Where blobs overlap: keep the brighter one, or add them together."),
                param::seed(),
            ]),
    ]
}

fn bricks(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let writer = UniformWriter::new()
        .i32(p.int("columns"))
        .i32(p.int("rows"))
        .f32(p.number("offset"))
        .f32(p.number("mortar") * 0.5)
        .f32(p.number("bevel") * 0.5)
        .f32(p.number("variation"))
        .u32(option_index(&EDGE_PROFILES, p.string("profile")))
        .u32(context.seed);
    let (height, id, mask) = (context.output(port::HEIGHT)?, context.output(port::ID)?, context.output(port::MASK)?);
    context.run(&BRICKS, Dispatch::new(writer).write(&height).write(&id).write(&mask))
}

fn tiles(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let layout = p.string("layout");
    let (count_x, count_y) = tile_counts(layout, p.number("count"));
    let writer = UniformWriter::new()
        .u32(option_index(&TILE_LAYOUTS, layout))
        .i32(count_x as i64)
        .i32(count_y as i64)
        .u32(option_index(&EDGE_PROFILES, p.string("profile")))
        .f32(p.number("grout") * 0.5)
        .f32(p.number("bevel") * 0.5)
        .f32(p.number("variation"))
        .u32(context.seed);
    let (height, id, mask) = (context.output(port::HEIGHT)?, context.output(port::ID)?, context.output(port::MASK)?);
    context.run(&TILES, Dispatch::new(writer).write(&height).write(&id).write(&mask))
}

fn checker(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let writer = UniformWriter::new().f32(p.number("count") * 2.0).f32(p.number("softness") * 0.5);
    let out = context.output(port::OUT)?;
    context.run(&CHECKER, Dispatch::new(writer).write(&out))
}

fn weave(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let style = p.string("weave");
    // Threads in one repeat of each weave; the count is a multiple of it.
    let repeat = match style {
        "twill" | "basket" => 4.0,
        _ => 2.0,
    };
    let count = repeat * js::max(1.0, js::round(p.number("count") / repeat));
    let writer = UniformWriter::new()
        .u32(option_index(&WEAVES, style))
        .i32(count as i64)
        .f32(p.number("width"))
        .f32(p.number("fuzz"))
        .f32(p.number("variation"))
        .u32(context.seed);
    let (height, id) = (context.output(port::HEIGHT)?, context.output(port::ID)?);
    context.run(&WEAVE, Dispatch::new(writer).write(&height).write(&id))
}

fn scratches(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let length = p.number("length");
    let width = p.number("width");
    let (grid, reach, per_cell) = scratch_grid(p.number("count"), length, width);
    let writer = UniformWriter::new()
        .i32(grid as i64)
        .i32(reach as i64)
        .f32(per_cell)
        .f32(length)
        .f32(p.number("lengthVariation"))
        .f32(width)
        .f32(p.number("angle") * DEGREES)
        .f32(p.number("spread"))
        .f32(p.number("depthVariation"))
        .u32(context.seed);
    let out = context.output(port::OUT)?;
    context.run(&SCRATCHES, Dispatch::new(writer).write(&out))
}

fn splatter(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let size = p.number("size");
    let jitter = p.number("jitter");

    // Far enough to catch a turned stamp's corners from any jittered center.
    let reach = (size * std::f64::consts::FRAC_1_SQRT_2 + 0.5 + jitter * 0.5).ceil();
    let pattern = context.field(PATTERN_PORT)?;
    let writer = UniformWriter::new()
        .i32(p.int("count"))
        .i32(reach as i64)
        .u32(option_index(&SPLAT_SHAPES, p.string("shape")))
        .u32(option_index(&SPLAT_BLENDS, p.string("blend")))
        .f32(size)
        .f32(p.number("sizeVariation"))
        .f32(p.number("rotationVariation"))
        .f32(p.number("valueVariation"))
        .f32(jitter)
        .f32(p.number("softness"))
        .u32(u32::from(pattern.is_some()))
        .u32(context.seed);
    let source = match pattern {
        Some(pattern) => pattern,
        None => context.scratch_constant(FieldKind::Gray, &[0.0]),
    };
    let out = context.output(port::OUT)?;
    context.run(&SPLATTER, Dispatch::new(writer).reads([&source]).write(&out))
}
