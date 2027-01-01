// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Surfaces are the approachable way in: one node is a whole, believable material with a handful of named settings.
//! Each writes base color and the surface channels in one pass (emission is a black constant); the output bakes normals
//! and occlusion from the height they make.

use super::material::{
    MaterialConstants,
    constant_material,
};
use super::{
    EvalResult,
    LabNodeDefinition,
    material_out,
    node,
    option_index,
};
use crate::constants::{
    category,
    node_type,
    port,
};
use crate::gpu::UniformWriter;
use crate::gpu::kernel::{
    KernelSpec,
    WriteFormat::Rgba32Float,
    kernel,
};
use crate::gpu::node_context::NodeContext;
use crate::gpu::recorder::Dispatch;
use crate::gpu::textures::{
    FieldKind,
    MaterialValue,
    NodeValue,
};
use crate::shaders::{
    lib,
    nodes as source,
};
use joy_engine::node_graph::{
    ParamReader,
    param,
};

const fn surface_kernel(label: &'static str, source: &'static str, entry: &'static str) -> KernelSpec {
    kernel(label, source, entry, 0, &[Rgba32Float, Rgba32Float]).libraries(&[lib::HASH, lib::NOISE, lib::MATERIAL])
}

pub static BRICKS: KernelSpec = surface_kernel("surface bricks", source::SURFACE_BRICKS, "bricks");
pub static TILES: KernelSpec = surface_kernel("surface tiles", source::SURFACE_TILES, "tiles");
pub static PLANKS: KernelSpec = surface_kernel("surface planks", source::SURFACE_PLANKS, "planks");
pub static METAL: KernelSpec = surface_kernel("surface metal", source::SURFACE_METAL, "metal");
pub static STONE: KernelSpec = surface_kernel("surface stone", source::SURFACE_STONE, "stone");
pub static PLASTER: KernelSpec = surface_kernel("surface plaster", source::SURFACE_PLASTER, "plaster");
pub static FABRIC: KernelSpec = surface_kernel("surface fabric", source::SURFACE_FABRIC, "fabric");
pub static GROUND: KernelSpec = surface_kernel("surface ground", source::SURFACE_GROUND, "ground");

const METAL_FINISHES: [(&str, &str); 4] =
    [("plain", "Plain"), ("brushed", "Brushed"), ("hammered", "Hammered"), ("tread", "Tread plate")];
const STONE_STYLES: [(&str, &str); 3] =
    [("cobbles", "Cobbles"), ("flagstones", "Flagstones"), ("rubble", "Rubble wall")];
const PLASTER_STYLES: [(&str, &str); 3] = [("plaster", "Plaster"), ("concrete", "Concrete"), ("stucco", "Stucco")];
const WEAVES: [(&str, &str); 3] = [("plain", "Plain"), ("twill", "Twill"), ("basket", "Basket")];

pub fn nodes() -> Vec<LabNodeDefinition> {
    vec![
        node(node_type::SURFACE_BASIC, "Basic", category::SURFACE, vec![], basic)
            .description("A plain, even material: paint, plastic, polished metal, glass. A starting point for layers.")
            .keywords(["solid", "plain", "paint", "plastic", "flat", "simple", "constant", "glass"])
            .outputs([material_out()])
            .params([
                param::color("color", [0.8, 0.8, 0.8]),
                param::float("roughness", 0.0, 1.0, 0.45),
                param::float("metallic", 0.0, 1.0, 0.0),
                param::float("opacity", 0.0, 1.0, 1.0),
                param::color("emissive", [0.0, 0.0, 0.0]).title("Glow color"),
            ]),
        node(node_type::SURFACE_BRICKS, "Bricks", category::SURFACE, vec![&BRICKS], bricks)
            .description("A brick wall in running bond: chipped, bevelled bricks that vary in color and height, set in recessed sandy mortar.")
            .keywords(["brick", "wall", "masonry", "mortar", "bond", "clay"])
            .outputs([material_out()])
            .params([
                param::color("brickColor", [0.55, 0.24, 0.16]).title("Brick color"),
                param::color("mortarColor", [0.62, 0.59, 0.54]).title("Mortar color"),
                param::int("rows", 1, 64, 12),
                param::int("columns", 1, 32, 4),
                param::float("mortar", 0.0, 0.05, 0.012).step(0.001).help("Joint width, as a fraction of the tile."),
                param::float("bevel", 0.0, 0.05, 0.008).step(0.001).help("How rounded the brick edges are."),
                param::float("offset", 0.0, 1.0, 0.5).help("How far each row shifts: 0.5 is running bond, 0 stacked."),
                param::float("variation", 0.0, 1.0, 0.5).help("How much bricks differ in color; some come out darker."),
                param::float("wear", 0.0, 1.0, 0.4).help("Chipped edges and pitted faces."),
                param::float("unevenness", 0.0, 1.0, 0.5).help("Bricks sitting at slightly different heights and angles."),
                param::float("roughness", 0.0, 1.0, 0.75),
                param::float("mortarRoughness", 0.0, 1.0, 0.95).title("Mortar roughness"),
                param::seed(),
            ]),
        node(node_type::SURFACE_TILES, "Tiles", category::SURFACE, vec![&TILES], tiles)
            .description("Glazed ceramic tiles with gritty grout. Each tile sits at a slightly different angle, so reflections break up like real tiling.")
            .keywords(["tile", "ceramic", "bathroom", "kitchen", "grout", "glaze", "floor"])
            .outputs([material_out()])
            .params([
                param::color("tileColor", [0.86, 0.88, 0.86]).title("Tile color"),
                param::color("groutColor", [0.42, 0.41, 0.39]).title("Grout color"),
                param::int("columns", 1, 32, 6),
                param::int("rows", 1, 32, 6),
                param::float("grout", 0.0, 0.05, 0.01).step(0.001).help("Joint width, as a fraction of the tile."),
                param::float("bevel", 0.0, 0.05, 0.01).step(0.001),
                param::float("offset", 0.0, 1.0, 0.0).help("0 is a grid; 0.5 staggers the rows."),
                param::float("variation", 0.0, 1.0, 0.25),
                param::float("glaze", 0.0, 1.0, 0.12).title("Glaze roughness"),
                param::float("tilt", 0.0, 1.0, 0.4).help("Tiles set at slightly different angles."),
                param::float("crazing", 0.0, 1.0, 0.2).help("Fine cracks in the glaze."),
                param::float("groutRoughness", 0.0, 1.0, 0.9).title("Grout roughness"),
                param::seed(),
            ]),
        node(node_type::SURFACE_PLANKS, "Planks", category::SURFACE, vec![&PLANKS], planks)
            .description("Wooden boards with staggered joints, growth-ring grain and knots, and a varnish that has worn in places.")
            .keywords(["wood", "plank", "floor", "boards", "timber", "grain", "parquet", "deck"])
            .outputs([material_out()])
            .params([
                param::color("lightColor", [0.72, 0.5, 0.3]).title("Light wood"),
                param::color("darkColor", [0.42, 0.25, 0.13]).title("Dark wood"),
                param::int("planks", 1, 32, 6).help("Boards across the tile."),
                param::int("segments", 1, 8, 2).help("Board lengths along the tile; joints stagger between rows."),
                param::float("gap", 0.0, 0.03, 0.004).step(0.001),
                param::float("bevel", 0.0, 0.03, 0.004).step(0.001),
                param::float("rings", 1.0, 40.0, 12.0).help("Growth rings across each board."),
                param::float("grain", 0.0, 2.0, 1.0).help("How much the rings wander."),
                param::float("knots", 0.0, 1.0, 0.25),
                param::float("variation", 0.0, 1.0, 0.4).help("How much boards differ in color."),
                param::float("finish", 0.0, 1.0, 0.35).title("Varnish roughness"),
                param::float("wear", 0.0, 1.0, 0.3).help("Varnish worn through in streaks."),
                param::seed(),
            ]),
        node(node_type::SURFACE_METAL, "Metal", category::SURFACE, vec![&METAL], metal)
            .description("Bare metal: plain, brushed, hammered or tread plate, with smudges and light scratches. Pick the color for steel, gold, copper or aluminium.")
            .keywords(["metal", "steel", "iron", "brushed", "hammered", "tread", "diamond plate", "gold", "copper", "aluminium", "aluminum", "chrome"])
            .outputs([material_out()])
            .params([
                param::option("finish", METAL_FINISHES, "brushed"),
                param::color("color", [0.78, 0.78, 0.8]).help("Steel 0.78, gold (1.0, 0.86, 0.57), copper (0.96, 0.64, 0.54), aluminium 0.91."),
                param::float("roughness", 0.0, 1.0, 0.32),
                param::float("brushing", 0.0, 1.0, 0.6).help("Fine streaks along the brushing direction."),
                param::bool("vertical", false).title("Brush vertically"),
                param::float("dents", 0.0, 1.0, 0.6).help("Depth of hammer dents or tread lozenges.").visible_when("finish", ["hammered", "tread"]),
                param::int("dentScale", 2, 48, 10).title("Dent count").help("Dents (or lozenges) across the tile.").visible_when("finish", ["hammered", "tread"]),
                param::float("smudges", 0.0, 1.0, 0.4).help("Large, soft changes in shine from handling."),
                param::float("scratches", 0.0, 1.0, 0.3),
                param::float("variation", 0.0, 1.0, 0.3).help("Slight unevenness in color."),
                param::seed(),
            ]),
        node(node_type::SURFACE_STONE, "Stone", category::SURFACE, vec![&STONE], stone)
            .description("Stones set in a bed: rounded cobbles, flat flagstones or a rough rubble wall, each stone its own color and height.")
            .keywords(["stone", "rock", "cobble", "cobblestone", "flagstone", "paving", "rubble", "wall", "path"])
            .outputs([material_out()])
            .params([
                param::option("style", STONE_STYLES, "cobbles"),
                param::color("stoneColor", [0.52, 0.5, 0.47]).title("Stone color"),
                param::color("gapColor", [0.28, 0.24, 0.2]).title("Bed color").help("The soil or mortar between stones."),
                param::int("scale", 2, 32, 6).title("Stones across"),
                param::float("gap", 0.0, 0.06, 0.012).step(0.001),
                param::float("roundness", 0.0, 1.0, 0.6),
                param::float("irregularity", 0.0, 1.0, 0.5).help("Wobbly, less regular outlines."),
                param::float("variation", 0.0, 1.0, 0.6),
                param::float("cracks", 0.0, 1.0, 0.25),
                param::float("roughness", 0.0, 1.0, 0.7),
                param::seed(),
            ]),
        node(node_type::SURFACE_PLASTER, "Plaster", category::SURFACE, vec![&PLASTER], plaster)
            .description("Wall finishes: smooth plaster, cast concrete with pores and blotches, or bold stucco, with stains and hairline cracks.")
            .keywords(["plaster", "concrete", "stucco", "wall", "cement", "render", "pores", "cracks"])
            .outputs([material_out()])
            .params([
                param::option("style", PLASTER_STYLES, "concrete"),
                param::color("color", [0.62, 0.61, 0.58]),
                param::color("stainColor", [0.36, 0.33, 0.28]).title("Stain color"),
                param::float("bumps", 0.0, 1.0, 0.5),
                param::float("pores", 0.0, 1.0, 0.5),
                param::float("stains", 0.0, 1.0, 0.35),
                param::float("cracks", 0.0, 1.0, 0.3),
                param::float("variation", 0.0, 1.0, 0.5).help("Blotchy curing and color drift."),
                param::float("roughness", 0.0, 1.0, 0.85),
                param::seed(),
            ]),
        node(node_type::SURFACE_FABRIC, "Fabric", category::SURFACE, vec![&FABRIC], fabric)
            .description("Woven cloth in plain, twill or basket weave, with rounded, slightly irregular threads and fuzz. Warp and weft can be different colors.")
            .keywords(["fabric", "cloth", "weave", "textile", "denim", "canvas", "linen", "twill"])
            .outputs([material_out()])
            .params([
                param::option("weave", WEAVES, "twill"),
                param::color("warpColor", [0.18, 0.27, 0.45]).title("Warp color").help("The threads running down the tile."),
                param::color("weftColor", [0.78, 0.78, 0.76]).title("Weft color").help("The threads running across."),
                param::int("threads", 4, 128, 32).help("Threads across the tile."),
                param::float("thickness", 0.4, 1.0, 0.9),
                param::float("fuzz", 0.0, 1.0, 0.4),
                param::float("irregularity", 0.0, 1.0, 0.4),
                param::float("roughness", 0.0, 1.0, 0.85),
                param::seed(),
            ]),
        node(node_type::SURFACE_GROUND, "Ground", category::SURFACE, vec![&GROUND], ground)
            .description("Soil or sand with pebbles of a few sizes, clods and dry cracks. Moisture darkens and smooths the low spots.")
            .keywords(["ground", "soil", "dirt", "sand", "gravel", "pebbles", "earth", "mud", "path"])
            .outputs([material_out()])
            .params([
                param::color("soilColor", [0.36, 0.29, 0.22]).title("Soil color"),
                param::color("pebbleColor", [0.46, 0.44, 0.41]).title("Pebble color"),
                param::float("pebbles", 0.0, 1.0, 0.55).help("How many pebbles."),
                param::float("pebbleSize", 0.1, 2.0, 1.0).title("Pebble size"),
                param::float("clods", 0.0, 1.0, 0.5),
                param::float("cracks", 0.0, 1.0, 0.2).help("Dry cracks; moisture closes them."),
                param::float("moisture", 0.0, 1.0, 0.2),
                param::float("variation", 0.0, 1.0, 0.5),
                param::float("roughness", 0.0, 1.0, 0.92),
                param::seed(),
            ]),
    ]
}

fn basic(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let material = constant_material(
        context,
        &MaterialConstants {
            base_color: p.color("color"),
            opacity: p.number("opacity"),
            height: 0.5,
            roughness: p.number("roughness"),
            metallic: p.number("metallic"),
            occlusion: 1.0,
            emissive: p.color("emissive"),
        },
    );
    context.set_output(port::OUT, NodeValue::Material(material))
}

fn bricks(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let writer = UniformWriter::new()
        .color(p.color("brickColor"))
        .color(p.color("mortarColor"))
        .i32(p.int("rows"))
        .i32(p.int("columns"))
        .f32(p.number("mortar"))
        .f32(p.number("bevel"))
        .f32(p.number("offset"))
        .f32(p.number("variation"))
        .f32(p.number("roughness"))
        .f32(p.number("mortarRoughness"))
        .f32(p.number("wear"))
        .f32(p.number("unevenness"))
        .u32(context.seed)
        .u32(0);
    run_surface(context, &BRICKS, writer)
}

fn tiles(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let writer = UniformWriter::new()
        .color(p.color("tileColor"))
        .color(p.color("groutColor"))
        .i32(p.int("columns"))
        .i32(p.int("rows"))
        .f32(p.number("grout"))
        .f32(p.number("bevel"))
        .f32(p.number("offset"))
        .f32(p.number("variation"))
        .f32(p.number("glaze"))
        .f32(p.number("groutRoughness"))
        .f32(p.number("tilt"))
        .f32(p.number("crazing"))
        .u32(context.seed)
        .u32(0);
    run_surface(context, &TILES, writer)
}

fn planks(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let writer = UniformWriter::new()
        .color(p.color("lightColor"))
        .color(p.color("darkColor"))
        .i32(p.int("planks"))
        .i32(p.int("segments"))
        .f32(p.number("gap"))
        .f32(p.number("grain"))
        .f32(p.number("rings"))
        .f32(p.number("knots"))
        .f32(p.number("variation"))
        .f32(p.number("finish"))
        .f32(p.number("wear"))
        .f32(p.number("bevel"))
        .u32(context.seed)
        .u32(0);
    run_surface(context, &PLANKS, writer)
}

fn metal(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let writer = UniformWriter::new()
        .color(p.color("color"))
        .u32(option_index(&METAL_FINISHES, p.string("finish")))
        .f32(p.number("roughness"))
        .f32(p.number("brushing"))
        .f32(p.number("dents"))
        .i32(p.int("dentScale"))
        .f32(p.number("smudges"))
        .f32(p.number("scratches"))
        .f32(p.number("variation"))
        .u32(context.seed)
        .u32(u32::from(p.bool("vertical")))
        .u32(0)
        .u32(0);
    run_surface(context, &METAL, writer)
}

fn stone(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let writer = UniformWriter::new()
        .color(p.color("stoneColor"))
        .color(p.color("gapColor"))
        .i32(p.int("scale"))
        .u32(option_index(&STONE_STYLES, p.string("style")))
        .f32(p.number("gap"))
        .f32(p.number("roundness"))
        .f32(p.number("variation"))
        .f32(p.number("roughness"))
        .f32(p.number("cracks"))
        .f32(p.number("irregularity"))
        .u32(context.seed)
        .u32(0)
        .u32(0)
        .u32(0);
    run_surface(context, &STONE, writer)
}

fn plaster(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let writer = UniformWriter::new()
        .color(p.color("color"))
        .color(p.color("stainColor"))
        .u32(option_index(&PLASTER_STYLES, p.string("style")))
        .f32(p.number("bumps"))
        .f32(p.number("pores"))
        .f32(p.number("stains"))
        .f32(p.number("cracks"))
        .f32(p.number("roughness"))
        .f32(p.number("variation"))
        .u32(context.seed);
    run_surface(context, &PLASTER, writer)
}

fn fabric(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let writer = UniformWriter::new()
        .color(p.color("warpColor"))
        .color(p.color("weftColor"))
        .i32(p.int("threads"))
        .u32(option_index(&WEAVES, p.string("weave")))
        .f32(p.number("thickness"))
        .f32(p.number("fuzz"))
        .f32(p.number("irregularity"))
        .f32(p.number("roughness"))
        .u32(context.seed)
        .u32(0);
    run_surface(context, &FABRIC, writer)
}

fn ground(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let writer = UniformWriter::new()
        .color(p.color("soilColor"))
        .color(p.color("pebbleColor"))
        .f32(p.number("pebbles"))
        .f32(p.number("pebbleSize"))
        .f32(p.number("clods"))
        .f32(p.number("cracks"))
        .f32(p.number("moisture"))
        .f32(p.number("variation"))
        .f32(p.number("roughness"))
        .u32(context.seed);
    run_surface(context, &GROUND, writer)
}

/// Run a surface kernel into a fresh material whose emission is a black constant.
fn run_surface(context: &mut NodeContext, kernel: &KernelSpec, writer: UniformWriter) -> EvalResult {
    let size = context.size();
    let albedo = context.gpu().acquire_field(FieldKind::Color, size);
    let surface = context.gpu().acquire_field(FieldKind::Surface, size);
    let emissive = context.constant(FieldKind::Color, &[0.0, 0.0, 0.0, 1.0]);
    context.set_output(
        port::OUT,
        NodeValue::Material(MaterialValue {
            albedo: albedo.clone(),
            surface: surface.clone(),
            emissive,
        }),
    )?;
    context.run(kernel, Dispatch::new(writer).write(&albedo).write(&surface))
}
