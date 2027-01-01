// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Material plumbing between the two paths: Compose Material builds a material from separate maps, Split Material takes
//! one apart.

use super::{
    EvalResult,
    LabNodeDefinition,
    material_in,
    material_out,
    node,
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
    MaterialValue,
    NodeValue,
};
use crate::shaders::nodes as source;
use joy_engine::node_graph::{
    ParamReader,
    PortSpec,
    param,
};

pub static COMPOSE: KernelSpec =
    kernel("material compose", source::MATERIAL_COMPOSE, "compose", 6, &[Rgba32Float, Rgba32Float, Rgba32Float]);
pub static SPLIT: KernelSpec =
    kernel("material split", source::MATERIAL_SPLIT, "splitSurface", 1, &[R32Float, R32Float, R32Float, R32Float]);

/// The channels of a material made from constants.
pub struct MaterialConstants {
    pub base_color: [f64; 3],
    pub opacity: f64,
    pub height: f64,
    pub roughness: f64,
    pub metallic: f64,
    pub occlusion: f64,
    pub emissive: [f64; 3],
}

/// A material whose channels are all 1×1 constants.
pub fn constant_material(context: &NodeContext, values: &MaterialConstants) -> MaterialValue {
    let [r, g, b] = values.base_color;
    let [er, eg, eb] = values.emissive;
    MaterialValue {
        albedo: context.constant(FieldKind::Color, &[r, g, b, values.opacity]),
        surface: context
            .constant(FieldKind::Surface, &[values.height, values.roughness, values.metallic, values.occlusion]),
        emissive: context.constant(FieldKind::Color, &[er, eg, eb, 1.0]),
    }
}

const COMPOSE_CHANNELS: [&str; 6] = ["baseColor", port::HEIGHT, "roughness", "metallic", "occlusion", "emissive"];

pub fn nodes() -> Vec<LabNodeDefinition> {
    vec![
        node(node_type::MATERIAL_COMPOSE, "Compose Material", category::MATERIAL, vec![&COMPOSE], compose)
            .description("Build a material from separate maps: wire in any channel, and the settings fill the rest. The bridge from detailed gray and color graphs to the material layers.")
            .keywords(["material", "channels", "pbr", "merge", "combine", "maps", "basecolor", "albedo"])
            .inputs([
                PortSpec::new("baseColor", "Base Color", port_type::COLOR).optional(),
                PortSpec::new(port::HEIGHT, "Height", port_type::GRAY).optional(),
                PortSpec::new("roughness", "Roughness", port_type::GRAY).optional(),
                PortSpec::new("metallic", "Metallic", port_type::GRAY).optional(),
                PortSpec::new("occlusion", "Occlusion", port_type::GRAY).optional(),
                PortSpec::new("emissive", "Emissive", port_type::COLOR).optional(),
            ])
            .outputs([material_out()])
            .params([
                param::color("baseColor", [0.75, 0.75, 0.75]).title("Base color").help("Used when Base Color isn't wired."),
                param::float("opacity", 0.0, 1.0, 1.0),
                param::float("height", 0.0, 1.0, 0.5).help("Used when Height isn't wired."),
                param::float("roughness", 0.0, 1.0, 0.5).help("Used when Roughness isn't wired."),
                param::float("metallic", 0.0, 1.0, 0.0).help("Used when Metallic isn't wired."),
                param::float("occlusion", 0.0, 1.0, 1.0).help("Used when Occlusion isn't wired. 1 is fully open."),
                param::color("emissive", [0.0, 0.0, 0.0]).title("Emissive color").help("Used when Emissive isn't wired."),
                param::float("emission", 0.0, 1.0, 1.0).title("Emission strength").help("Scales the emissive color, wired or not."),
            ]),
        node(node_type::MATERIAL_SPLIT, "Split Material", category::MATERIAL, vec![&SPLIT], split)
            .description("A material's channels as separate maps, to rework one of them (say, roughness) with the detailed nodes before composing a material again.")
            .keywords(["material", "channels", "split", "separate", "maps", "extract", "height", "roughness"])
            .inputs([material_in()])
            .outputs([
                PortSpec::new("baseColor", "Base Color", port_type::COLOR),
                PortSpec::new(port::HEIGHT, "Height", port_type::GRAY),
                PortSpec::new("roughness", "Roughness", port_type::GRAY),
                PortSpec::new("metallic", "Metallic", port_type::GRAY),
                PortSpec::new("occlusion", "Occlusion", port_type::GRAY),
                PortSpec::new("emissive", "Emissive", port_type::COLOR),
            ]),
    ]
}

fn compose(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let emission = p.number("emission");
    let wired = COMPOSE_CHANNELS.iter().any(|port| context.has(port));
    if !wired {
        let emissive = p.color("emissive").map(|channel| channel * emission);
        let material = constant_material(
            context,
            &MaterialConstants {
                base_color: p.color("baseColor"),
                opacity: p.number("opacity"),
                height: p.number("height"),
                roughness: p.number("roughness"),
                metallic: p.number("metallic"),
                occlusion: p.number("occlusion"),
                emissive,
            },
        );
        return context.set_output(port::OUT, NodeValue::Material(material));
    }

    // Unwired channels read their settings as 1×1 constants.
    let [r, g, b] = p.color("baseColor");
    let [er, eg, eb] = p.color("emissive");
    let base_color = context.field_or("baseColor", FieldKind::Color, &[r, g, b, 1.0])?;
    let emissive = context.field_or("emissive", FieldKind::Color, &[er, eg, eb, 1.0])?;
    let height = context.field_or(port::HEIGHT, FieldKind::Gray, &[p.number("height")])?;
    let roughness = context.field_or("roughness", FieldKind::Gray, &[p.number("roughness")])?;
    let metallic = context.field_or("metallic", FieldKind::Gray, &[p.number("metallic")])?;
    let occlusion = context.field_or("occlusion", FieldKind::Gray, &[p.number("occlusion")])?;
    let writer = UniformWriter::new()
        .f32(1.0)
        .f32(1.0)
        .f32(1.0)
        .f32(p.number("opacity"))
        .f32(emission)
        .f32(emission)
        .f32(emission)
        .f32(1.0);
    let material = context.output_material(port::OUT)?;
    context.run(
        &COMPOSE,
        Dispatch::new(writer)
            .reads([&base_color, &height, &roughness, &metallic, &occlusion, &emissive])
            .write(&material.albedo)
            .write(&material.surface)
            .write(&material.emissive),
    )
}

fn split(context: &mut NodeContext, _p: &ParamReader) -> EvalResult {
    let material = context.require_material(port::MATERIAL)?;
    let albedo = context.copy_of(&material.albedo);
    let emissive = context.copy_of(&material.emissive);
    context.set_output("baseColor", NodeValue::Field(albedo))?;
    context.set_output("emissive", NodeValue::Field(emissive))?;

    // The surface channels keep the material's resolution (1×1 stays 1×1).
    let size = material.surface.size();
    let mut channels = Vec::new();
    for port in [port::HEIGHT, "roughness", "metallic", "occlusion"] {
        let field = context.gpu().acquire_field(FieldKind::Gray, size);
        context.set_output(port, NodeValue::Field(field.clone()))?;
        channels.push(field);
    }
    let mut dispatch = Dispatch::plain().reads([&material.surface]);
    for channel in &channels {
        dispatch = dispatch.write(channel);
    }
    context.run(&SPLIT, dispatch)
}
