// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Layers take a whole material and return one: the second half of the approachable path. Each reads the material's own
//! height to decide where it acts (edges wear, crevices collect dirt, low spots hold water), so a handful of layers
//! turns a clean surface into a lived-in one without building masks by hand. Every layer has an optional Mask to limit
//! it.

use super::{
    EvalResult,
    LabNodeDefinition,
    UNIT_DEGREES,
    mask_in,
    material_in,
    material_out,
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
    WriteFormat::Rgba32Float,
    kernel,
};
use crate::gpu::node_context::NodeContext;
use crate::gpu::recorder::Dispatch;
use crate::gpu::textures::{
    Field,
    FieldKind,
    MaterialValue,
};
use crate::shaders::{
    lib,
    nodes as source,
};
use joy_engine::node_graph::{
    ParamReader,
    ParamSpec,
    PortSpec,
    param,
};

const fn layer_kernel(label: &'static str, source: &'static str, entry: &'static str, reads: usize) -> KernelSpec {
    kernel(label, source, entry, reads, &[Rgba32Float, Rgba32Float, Rgba32Float]).libraries(&[
        lib::HASH,
        lib::NOISE,
        lib::MATERIAL,
    ])
}

pub static BLEND: KernelSpec = layer_kernel("layer blend", source::LAYER_BLEND, "blendMaterials", 7);
pub static COAT: KernelSpec = layer_kernel("layer coat", source::LAYER_COAT, "coat", 4);
pub static EDGE_WEAR: KernelSpec = layer_kernel("layer edge wear", source::LAYER_EDGE_WEAR, "edgeWear", 7);
pub static GRIME: KernelSpec = layer_kernel("layer grime", source::LAYER_GRIME, "grime", 4);
pub static WETNESS: KernelSpec = layer_kernel("layer wetness", source::LAYER_WETNESS, "wetness", 4);
pub static SCRATCHES: KernelSpec = layer_kernel("layer scratches", source::LAYER_SCRATCHES, "scratches", 4);
pub static ADJUST: KernelSpec = layer_kernel("layer adjust", source::LAYER_ADJUST, "adjust", 4);
pub static TRANSFORM: KernelSpec = layer_kernel("layer transform", source::LAYER_TRANSFORM, "transformMaterial", 3);

const BLEND_MODES: [(&str, &str); 2] = [("height", "By height"), ("mix", "Mix")];
const BLEND_HEIGHTS: [(&str, &str); 3] =
    [("blend", "Blend heights"), ("base", "Keep base height"), ("stack", "Stack top on base")];
const QUARTER_TURNS: [(&str, &str); 4] = [("0", "0°"), ("90", "90°"), ("180", "180°"), ("270", "270°")];

/// Settings that make Dirt, Rust and Moss different nodes on one kernel.
struct GrimeLook {
    color_a: [f64; 3],
    color_b: [f64; 3],
    amount: f64,
    cavities: f64,
    edges: f64,
    patches: f64,
    roughness: f64,
    metallic: f64,
    build_up: f64,
    scale: i64,
}

fn grime_params(look: &GrimeLook) -> Vec<ParamSpec> {
    vec![
        param::float("amount", 0.0, 1.0, look.amount),
        param::color("colorA", look.color_a).title("Color"),
        param::color("colorB", look.color_b).title("Second color"),
        param::float("cavities", 0.0, 1.0, look.cavities)
            .title("In crevices")
            .help("How strongly it gathers in low, enclosed places."),
        param::float("edges", 0.0, 1.0, look.edges).title("On edges").help("How strongly it gathers on exposed edges."),
        param::float("patches", 0.0, 1.0, look.patches)
            .title("In patches")
            .help("How much noise decides where it goes."),
        param::int("scale", 1, 64, look.scale).title("Patch scale"),
        param::float("softness", 0.001, 0.5, 0.12).title("Edge softness"),
        param::float("radius", 0.001, 0.05, 0.008)
            .step(0.001)
            .title("Detail size")
            .help("The size of crevices and edges it looks for, as a fraction of the tile."),
        param::float("roughness", 0.0, 1.0, look.roughness),
        param::float("metallic", 0.0, 1.0, look.metallic),
        param::float("buildUp", 0.0, 0.2, look.build_up).title("Build-up").help("How thick it gets."),
        param::float("occlusion", 0.0, 1.0, 0.3).help("Extra darkening deep in crevices."),
        param::seed(),
    ]
}

fn grime_node(id: &str, title: &str, description: &str, keywords: &[&str], look: GrimeLook) -> LabNodeDefinition {
    node(id, title, category::LAYER, vec![&GRIME], grime)
        .description(description)
        .keywords(keywords.iter().copied())
        .inputs([material_in(), mask_in()])
        .outputs([material_out()])
        .params(grime_params(&look))
}

pub fn nodes() -> Vec<LabNodeDefinition> {
    vec![
        node(node_type::LAYER_BLEND, "Blend Materials", category::LAYER, vec![&BLEND], blend)
            .description("Put one material over another. By height, whichever stands higher wins, so sand settles between stones and moss fills joints; Mix simply fades by the mask.")
            .keywords(["blend", "mix", "layer", "combine", "height blend", "merge", "materials"])
            .inputs([
                PortSpec::new(port::BASE, "Base", port_type::MATERIAL),
                PortSpec::new(port::TOP, "Top", port_type::MATERIAL),
                mask_in(),
            ])
            .outputs([material_out()])
            .params([
                param::option("mode", BLEND_MODES, "height"),
                param::float("amount", 0.0, 1.0, 1.0).help("How much of Top can show."),
                param::float("bias", -1.0, 1.0, 0.0).title("Top height").help("Raise or sink Top before comparing heights.").visible_when("mode", ["height"]),
                param::float("contrast", 0.0, 1.0, 0.8).title("Edge sharpness").help("How crisp the line between the two materials is.").visible_when("mode", ["height"]),
                param::option("heights", BLEND_HEIGHTS, "blend").title("Result height"),
            ]),
        node(node_type::LAYER_COAT, "Coat", category::LAYER, vec![&COAT], coat)
            .description("A layer of one color over the material: paint, varnish, glaze or dust. Choose how much it covers and whether it settles into crevices or sits on high points.")
            .keywords(["paint", "coat", "varnish", "layer", "cover", "dust", "glaze", "lacquer", "color"])
            .inputs([material_in(), mask_in()])
            .outputs([material_out()])
            .params([
                param::color("color", [0.18, 0.36, 0.42]),
                param::float("roughness", 0.0, 1.0, 0.4),
                param::float("metallic", 0.0, 1.0, 0.0),
                param::float("coverage", 0.0, 1.0, 1.0).help("How much of the surface is covered."),
                param::float("fill", -1.0, 1.0, 0.0).help("Where it goes first: negative fills crevices, positive covers high points."),
                param::float("breakup", 0.0, 1.0, 0.5).help("Patchiness from noise, when coverage is below 1."),
                param::int("scale", 1, 64, 6).title("Patch scale"),
                param::float("softness", 0.001, 0.5, 0.05).title("Edge softness"),
                param::float("thickness", 0.0, 0.2, 0.02).help("How far the coat raises the surface."),
                param::float("levelling", 0.0, 1.0, 0.3).help("Thick coats smooth out fine detail beneath them."),
                param::seed(),
            ]),
        node(node_type::LAYER_EDGE_WEAR, "Edge Wear", category::LAYER, vec![&EDGE_WEAR], edge_wear)
            .description("Exposed edges chip away to reveal what's underneath: bare metal under paint (the default), wood under varnish, or any material wired into Under.")
            .keywords(["edge", "wear", "chipped", "worn", "scuff", "damage", "paint chips", "weathering"])
            .inputs([material_in(), PortSpec::new(port::UNDER, "Under", port_type::MATERIAL).optional(), mask_in()])
            .outputs([material_out()])
            .params([
                param::float("amount", 0.0, 1.0, 0.5),
                param::float("radius", 0.001, 0.05, 0.006).step(0.001).title("Edge width").help("How far from an edge counts as exposed, as a fraction of the tile."),
                param::float("sharpness", 0.0, 1.0, 0.7),
                param::float("breakup", 0.0, 1.0, 0.6).help("Noise that makes chips irregular."),
                param::int("scale", 1, 128, 24).title("Chip scale"),
                param::float("depth", 0.0, 0.2, 0.02).help("How far chips sink below the top layer."),
                param::color("underColor", [0.62, 0.62, 0.64]).title("Bare color").help("Used when nothing is wired into Under."),
                param::float("underRoughness", 0.0, 1.0, 0.38).title("Bare roughness"),
                param::float("underMetallic", 0.0, 1.0, 1.0).title("Bare metallic"),
                param::seed(),
            ]),
        grime_node(
            node_type::LAYER_DIRT,
            "Dirt",
            "Grime that settles into crevices, joints and corners, in patches. Dulls and darkens what it covers.",
            &["dirt", "grime", "dust", "soot", "mud", "weathering", "cavity", "ambient occlusion"],
            GrimeLook {
                color_a: [0.27, 0.22, 0.17],
                color_b: [0.16, 0.13, 0.1],
                amount: 0.45,
                cavities: 1.0,
                edges: 0.0,
                patches: 0.45,
                roughness: 0.92,
                metallic: 0.0,
                build_up: 0.01,
                scale: 8,
            },
        ),
        grime_node(
            node_type::LAYER_RUST,
            "Rust",
            "Corrosion that starts on edges and in pits and spreads in blooms. Takes away the metal's shine.",
            &["rust", "corrosion", "oxide", "iron", "decay", "weathering", "metal"],
            GrimeLook {
                color_a: [0.36, 0.15, 0.06],
                color_b: [0.2, 0.09, 0.04],
                amount: 0.4,
                cavities: 0.6,
                edges: 0.4,
                patches: 0.8,
                roughness: 0.85,
                metallic: 0.0,
                build_up: 0.03,
                scale: 6,
            },
        ),
        grime_node(
            node_type::LAYER_MOSS,
            "Moss",
            "Soft growth in damp hollows and joints, building up into cushions where it thrives.",
            &["moss", "lichen", "growth", "algae", "overgrown", "plants", "green"],
            GrimeLook {
                color_a: [0.27, 0.36, 0.12],
                color_b: [0.16, 0.24, 0.08],
                amount: 0.4,
                cavities: 0.9,
                edges: 0.0,
                patches: 0.6,
                roughness: 0.95,
                metallic: 0.0,
                build_up: 0.06,
                scale: 5,
            },
        ),
        node(node_type::LAYER_WETNESS, "Wetness", category::LAYER, vec![&WETNESS], wetness)
            .description("Rain on the surface: porous parts darken, everything gets shinier, and water pools into flat, mirror-smooth puddles below the water level.")
            .keywords(["wet", "rain", "puddle", "water", "damp", "weather", "gloss"])
            .inputs([material_in(), mask_in()])
            .outputs([material_out()])
            .params([
                param::float("wetness", 0.0, 1.0, 0.5).help("How damp the whole surface is."),
                param::float("level", 0.0, 1.0, 0.35).title("Water level").help("Height below which water pools. 0 means no puddles."),
                param::float("edge", 0.001, 0.2, 0.02).title("Shore softness"),
                param::float("darkening", 0.0, 1.0, 0.7).help("How much soaked porous surfaces darken."),
                param::float("puddleRoughness", 0.0, 1.0, 0.03).title("Puddle roughness"),
                param::float("ripples", 0.0, 1.0, 0.3),
                param::int("scale", 1, 32, 4).title("Shore scale"),
                param::seed(),
            ]),
        node(node_type::LAYER_SCRATCHES, "Scratches", category::LAYER, vec![&SCRATCHES], scratches)
            .description("Fine scratches across the material that catch the light: shallow grooves with their own roughness.")
            .keywords(["scratch", "scuff", "wear", "marks", "abrasion", "metal", "plastic"])
            .inputs([material_in(), mask_in()])
            .outputs([material_out()])
            .params([
                param::int("cells", 2, 64, 10).title("Count").help("Scratches across the tile (there are more small ones)."),
                param::float("density", 0.0, 1.0, 0.7),
                param::float("length", 0.01, 0.5, 0.12),
                param::float("width", 0.0005, 0.01, 0.0015).step(0.0005),
                param::float("angle", 0.0, 180.0, 20.0).unit(UNIT_DEGREES),
                param::float("spread", 0.0, 1.0, 0.6).help("How much directions vary."),
                param::float("depth", 0.0, 0.1, 0.02),
                param::float("roughness", 0.0, 1.0, 0.2).help("The roughness inside a scratch: low for polished metal, high for scuffed plastic."),
                param::float("brightness", -1.0, 1.0, 0.15).help("Lighter or darker color inside scratches."),
                param::seed(),
            ]),
        node(node_type::LAYER_ADJUST, "Adjust Material", category::LAYER, vec![&ADJUST], adjust)
            .description("Touch up a whole material: color, roughness, metalness, height range, occlusion and glow, optionally through a mask.")
            .keywords(["adjust", "tweak", "hue", "saturation", "brightness", "roughness", "tint", "correct"])
            .inputs([material_in(), mask_in()])
            .outputs([material_out()])
            .params([
                param::float("hue", -0.5, 0.5, 0.0).title("Hue shift"),
                param::float("saturation", 0.0, 2.0, 1.0),
                param::float("brightness", 0.0, 2.0, 1.0),
                param::float("contrast", 0.0, 2.0, 1.0),
                param::float("roughnessScale", 0.0, 2.0, 1.0).title("Roughness scale"),
                param::float("roughnessOffset", -1.0, 1.0, 0.0).title("Roughness offset"),
                param::float("metallicOffset", -1.0, 1.0, 0.0).title("Metallic offset"),
                param::float("heightScale", 0.0, 4.0, 1.0).title("Height contrast"),
                param::float("heightOffset", -0.5, 0.5, 0.0).title("Height offset"),
                param::float("occlusion", 0.0, 1.0, 1.0).title("Occlusion strength"),
                param::float("emission", 0.0, 4.0, 1.0).title("Glow strength"),
            ]),
        node(node_type::LAYER_TRANSFORM, "Transform Material", category::LAYER, vec![&TRANSFORM], transform)
            .description("Repeat, shift, turn or mirror a whole material. Only moves that keep it seamless.")
            .keywords(["tile", "repeat", "scale", "offset", "rotate", "mirror", "flip", "transform"])
            .inputs([material_in()])
            .outputs([material_out()])
            .params([
                param::int("tiles", 1, 16, 1).title("Repeat").help("How many times it repeats across the tile."),
                param::vector2("offset", -1.0, 1.0, [0.0, 0.0]).step(0.01),
                param::option("rotation", QUARTER_TURNS, "0"),
                param::bool("mirrorX", false).title("Mirror across"),
                param::bool("mirrorY", false).title("Mirror down"),
            ]),
    ]
}

fn blend(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let base = context.require_material(port::BASE)?;
    let top = context.require_material(port::TOP)?;
    let writer = UniformWriter::new()
        .u32(if p.string("mode") == "mix" { 0 } else { 1 })
        .f32(p.number("amount"))
        .f32(p.number("contrast"))
        .f32(p.number("bias"))
        .u32(option_index(&BLEND_HEIGHTS, p.string("heights")))
        .u32(0)
        .u32(0)
        .u32(0);
    let mask = mask_of(context)?;
    let mut reads = material_reads(&base);
    reads.extend(material_reads(&top));
    reads.push(mask);
    run_layer(context, &BLEND, writer, &reads)
}

fn coat(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let writer = UniformWriter::new()
        .color(p.color("color"))
        .f32(p.number("roughness"))
        .f32(p.number("metallic"))
        .f32(p.number("coverage"))
        .f32(p.number("fill"))
        .f32(p.number("breakup"))
        .f32(p.number("softness"))
        .f32(p.number("thickness"))
        .f32(p.number("levelling"))
        .i32(p.int("scale"))
        .u32(context.seed)
        .u32(0)
        .u32(0);
    run_material_layer(context, &COAT, writer)
}

fn edge_wear(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let top = context.require_material(port::MATERIAL)?;
    let under = match context.material(port::UNDER)? {
        Some(under) => under,
        None => {
            // A temporary constant material: Edge Wear's default bare metal.
            let [r, g, b] = p.color("underColor");
            MaterialValue {
                albedo: context.scratch_constant(FieldKind::Color, &[r, g, b, 1.0]),
                surface: context.scratch_constant(
                    FieldKind::Surface,
                    &[0.5, p.number("underRoughness"), p.number("underMetallic"), 1.0],
                ),
                emissive: context.scratch_constant(FieldKind::Color, &[0.0, 0.0, 0.0, 1.0]),
            }
        }
    };
    let writer = UniformWriter::new()
        .f32(p.number("amount"))
        .f32(p.number("radius"))
        .f32(p.number("sharpness"))
        .f32(p.number("breakup"))
        .f32(p.number("depth"))
        .i32(p.int("scale"))
        .u32(context.seed)
        .u32(0);
    let mask = mask_of(context)?;
    let mut reads = material_reads(&top);
    reads.extend(material_reads(&under));
    reads.push(mask);
    run_layer(context, &EDGE_WEAR, writer, &reads)
}

fn grime(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let writer = UniformWriter::new()
        .color(p.color("colorA"))
        .color(p.color("colorB"))
        .f32(p.number("amount"))
        .f32(p.number("softness"))
        .f32(p.number("cavities"))
        .f32(p.number("edges"))
        .f32(p.number("patches"))
        .f32(p.number("radius"))
        .f32(p.number("roughness"))
        .f32(p.number("metallic"))
        .f32(p.number("buildUp"))
        .f32(p.number("occlusion"))
        .i32(p.int("scale"))
        .u32(context.seed);
    run_material_layer(context, &GRIME, writer)
}

fn wetness(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let writer = UniformWriter::new()
        .f32(p.number("wetness"))
        .f32(p.number("level"))
        .f32(p.number("edge"))
        .f32(p.number("darkening"))
        .f32(p.number("puddleRoughness"))
        .f32(p.number("ripples"))
        .i32(p.int("scale"))
        .u32(context.seed);
    run_material_layer(context, &WETNESS, writer)
}

fn scratches(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let writer = UniformWriter::new()
        .i32(p.int("cells"))
        .f32(p.number("density"))
        .f32(p.number("length"))
        .f32(p.number("width"))
        .f32(p.number("angle") * std::f64::consts::PI / 180.0)
        .f32(p.number("spread"))
        .f32(p.number("depth"))
        .f32(p.number("roughness"))
        .f32(p.number("brightness"))
        .u32(context.seed)
        .u32(0)
        .u32(0);
    run_material_layer(context, &SCRATCHES, writer)
}

fn adjust(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let writer = UniformWriter::new()
        .f32(p.number("hue"))
        .f32(p.number("saturation"))
        .f32(p.number("brightness"))
        .f32(p.number("contrast"))
        .f32(p.number("roughnessScale"))
        .f32(p.number("roughnessOffset"))
        .f32(p.number("metallicOffset"))
        .f32(p.number("heightScale"))
        .f32(p.number("heightOffset"))
        .f32(p.number("occlusion"))
        .f32(p.number("emission"))
        .f32(0.0);
    run_material_layer(context, &ADJUST, writer)
}

fn transform(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let offset = p.vector2("offset");
    let writer = UniformWriter::new()
        .f32(p.number("tiles"))
        .f32(offset[0])
        .f32(offset[1])
        .u32(option_index(&QUARTER_TURNS, p.string("rotation")))
        .u32(u32::from(p.bool("mirrorX")))
        .u32(u32::from(p.bool("mirrorY")))
        .u32(0)
        .u32(0);
    let material = context.require_material(port::MATERIAL)?;
    run_layer(context, &TRANSFORM, writer, &material_reads(&material))
}

/// A material's three fields, in the order layer kernels read them.
fn material_reads(material: &MaterialValue) -> Vec<Field> {
    vec![material.albedo.clone(), material.surface.clone(), material.emissive.clone()]
}

/// The wired mask, or full strength everywhere.
fn mask_of(context: &mut NodeContext) -> Result<Field, String> {
    context.field_or(port::MASK, FieldKind::Gray, &[1.0])
}

/// The common shape: the input material plus the mask.
fn run_material_layer(context: &mut NodeContext, kernel: &KernelSpec, writer: UniformWriter) -> EvalResult {
    let material = context.require_material(port::MATERIAL)?;
    let mut reads = material_reads(&material);
    reads.push(mask_of(context)?);
    run_layer(context, kernel, writer, &reads)
}

/// Run a layer kernel into the node's material output.
fn run_layer(context: &mut NodeContext, kernel: &KernelSpec, writer: UniformWriter, reads: &[Field]) -> EvalResult {
    let output = context.output_material(port::OUT)?;
    context.run(
        kernel,
        Dispatch::new(writer).reads(reads).write(&output.albedo).write(&output.surface).write(&output.emissive),
    )
}
