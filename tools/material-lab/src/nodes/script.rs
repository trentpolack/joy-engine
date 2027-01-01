// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! FORM-flavored pixel scripts: the script parameter compiles to a WGSL kernel that runs once per texel. The compiler
//! caches by source and the device caches pipelines by kernel source, so an unchanged script keeps its GPU pipeline;
//! changing a slider only rewrites the uniform buffer.

use super::{
    EvalResult,
    LabNode,
    LabNodeDefinition,
    material_in,
    material_out,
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
    kernel,
};
use crate::gpu::node_context::NodeContext;
use crate::gpu::recorder::Dispatch;
use crate::gpu::textures::{
    Field,
    FieldKind,
};
use crate::script::{
    CompiledPixelScript,
    DEFAULT_MATERIAL_SCRIPT,
    DEFAULT_PIXEL_SCRIPT,
    ScriptKind,
    compile_pixel_script,
    material_channel,
    resolve_script_values_text,
    script_kernel_layout,
};
use crate::shaders::lib;
use joy_engine::node_graph::{
    NodeDefinition,
    ParamReader,
    ParamValues,
    PortSpec,
    param,
};
use std::borrow::Cow;
use std::sync::Arc;

/// Script node parameter ids. `values` holds JSON overrides for the script's own params, `{"name": number | number[]}`,
/// written by the inspector.
pub const SCRIPT: &str = "script";
pub const VALUES: &str = "values";

// What an unwired color input reads.
const UNWIRED_COLOR: [f64; 4] = [0.0, 0.0, 0.0, 1.0];

// An unwired material: Compose Material's defaults.
const UNWIRED_ALBEDO: [f64; 4] = [0.75, 0.75, 0.75, 1.0];
const UNWIRED_SURFACE: [f64; 4] = [0.5, 0.5, 0.0, 1.0];
const UNWIRED_EMISSIVE: [f64; 4] = [0.0, 0.0, 0.0, 1.0];

/// The compiled script in a node's parameters, with script errors turned into the message the node shows (`Line 4,
/// column 9: …`).
pub fn compile_script(source: &str, kind: ScriptKind) -> Result<Arc<CompiledPixelScript>, String> {
    compile_pixel_script(source, kind).map_err(|error| error.formatted())
}

/// The kernel for a compiled script.
pub fn script_kernel(compiled: &CompiledPixelScript) -> KernelSpec {
    let layout = script_kernel_layout(compiled.kind);
    let label = if compiled.kind == ScriptKind::Material { "material script" } else { "pixel script" };
    let reads = layout.reads.len();
    let kernel =
        kernel(label, "", compiled.entry, reads, layout.writes).libraries(&[lib::HASH, lib::NOISE, lib::SCRIPT]);
    KernelSpec {
        source: Cow::Owned(compiled.wgsl.clone()),
        ..kernel
    }
}

fn source_of(params: &ParamValues) -> &str {
    params.get(SCRIPT).and_then(|value| value.as_str()).unwrap_or("")
}

fn pixel_kernels(params: &ParamValues) -> Result<Vec<KernelSpec>, String> {
    let compiled = compile_script(source_of(params), ScriptKind::Pixel)?;
    Ok(vec![script_kernel(&compiled)])
}

fn material_kernels(params: &ParamValues) -> Result<Vec<KernelSpec>, String> {
    let compiled = compile_script(source_of(params), ScriptKind::Material)?;
    Ok(vec![script_kernel(&compiled)])
}

/// The kernel's `Params`: the node seed, then every parameter component (defaults overridden by the stored values,
/// clamped to their bounds).
fn script_uniforms(context: &NodeContext, p: &ParamReader, compiled: &CompiledPixelScript) -> UniformWriter {
    let mut writer = UniformWriter::new().u32(context.seed);
    for value in resolve_script_values_text(&compiled.parameters, p.string(VALUES)) {
        for component in value {
            writer = writer.f32(component);
        }
    }
    writer
}

/// A color input the script reads, or a constant for one it doesn't (so wired-but-unused inputs cost nothing).
fn color_read(context: &mut NodeContext, compiled: &CompiledPixelScript, port: &str) -> Result<Field, String> {
    if compiled.inputs.iter().any(|input| input == port) {
        return context.field_or(port, FieldKind::Color, &UNWIRED_COLOR);
    }
    Ok(context.scratch_constant(FieldKind::Color, &UNWIRED_COLOR))
}

fn color_input(id: &str) -> PortSpec {
    PortSpec::new(id, id.to_uppercase(), port_type::COLOR).optional()
}

const KEYWORDS: [&str; 10] =
    ["form", "script", "wrangle", "expression", "code", "custom", "shader", "formula", "math", "programmable"];

pub fn nodes() -> Vec<LabNodeDefinition> {
    let keywords = |extra: &[&'static str]| KEYWORDS.iter().chain(extra).copied().collect::<Vec<&'static str>>();
    vec![
        NodeDefinition::new(
            node_type::SCRIPT_PIXEL,
            "Pixel Script",
            category::SCRIPT,
            LabNode { kernels: vec![], dynamic_kernels: Some(pixel_kernels), evaluate: pixel_script },
        )
        .description("Your own per-pixel effect, written in FORM, the scripting language of FORM EDITOR. Params become controls; a wrangle block sets each pixel's color and gray from inputs A–D, tileable noise and maths. Runs on the GPU.")
        .keywords(keywords(&["pixel", "filter"]))
        .inputs([color_input(port::A), color_input(port::B), color_input(port::C), color_input(port::D)])
        .outputs([PortSpec::new(port::COLOR, "Color", port_type::COLOR), PortSpec::new(port::GRAY, "Gray", port_type::GRAY)])
        .params([
            param::string(SCRIPT, DEFAULT_PIXEL_SCRIPT).title("Script"),
            param::string(VALUES, "{}").title("Values"),
            param::seed(),
        ]),
        NodeDefinition::new(
            node_type::SCRIPT_MATERIAL,
            "Material Script",
            category::SCRIPT,
            LabNode { kernels: vec![], dynamic_kernels: Some(material_kernels), evaluate: material_script },
        )
        .description("Rework a whole material per pixel with a FORM script, the language of FORM EDITOR: wrangle its base color, height, roughness, metallic, occlusion, and emission together, with color inputs A and B. Runs on the GPU.")
        .keywords(keywords(&["material", "pbr", "weathering"]))
        .inputs([material_in().optional(), color_input(port::A), color_input(port::B)])
        .outputs([material_out()])
        .params([
            param::string(SCRIPT, DEFAULT_MATERIAL_SCRIPT).title("Script"),
            param::string(VALUES, "{}").title("Values"),
            param::seed(),
        ]),
    ]
}

fn pixel_script(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let compiled = compile_script(p.string(SCRIPT), ScriptKind::Pixel)?;
    let mut reads = Vec::new();
    for port in script_kernel_layout(ScriptKind::Pixel).reads {
        reads.push(color_read(context, &compiled, port)?);
    }
    let writer = script_uniforms(context, p, &compiled);
    let color = context.output(port::COLOR)?;
    let gray = context.output(port::GRAY)?;
    context.run(&script_kernel(&compiled), Dispatch::new(writer).reads(&reads).write(&color).write(&gray))
}

fn material_script(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let compiled = compile_script(p.string(SCRIPT), ScriptKind::Material)?;
    let material = context.material(port::MATERIAL)?;
    let mut reads = Vec::new();
    for read in script_kernel_layout(ScriptKind::Material).reads {
        let field = match (*read, &material) {
            (material_channel::ALBEDO, Some(material)) => material.albedo.clone(),
            (material_channel::SURFACE, Some(material)) => material.surface.clone(),
            (material_channel::EMISSIVE, Some(material)) => material.emissive.clone(),
            (material_channel::ALBEDO, None) => context.scratch_constant(FieldKind::Color, &UNWIRED_ALBEDO),
            (material_channel::SURFACE, None) => context.scratch_constant(FieldKind::Surface, &UNWIRED_SURFACE),
            (material_channel::EMISSIVE, None) => context.scratch_constant(FieldKind::Color, &UNWIRED_EMISSIVE),
            (port, _) => color_read(context, &compiled, port)?,
        };
        reads.push(field);
    }
    let writer = script_uniforms(context, p, &compiled);
    let output = context.output_material(port::OUT)?;
    context.run(
        &script_kernel(&compiled),
        Dispatch::new(writer).reads(&reads).write(&output.albedo).write(&output.surface).write(&output.emissive),
    )
}
