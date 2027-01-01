// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The Material Output node: the material the document exports.

use super::{
    EvalResult,
    LabNodeDefinition,
    material_in,
    node,
};
use crate::constants::{
    AlphaMode,
    category,
    node_type,
    port,
    port_type,
};
use crate::gpu::node_context::NodeContext;
use crate::gpu::textures::NodeValue;
use joy_engine::node_graph::{
    ParamReader,
    PortSpec,
    param,
};

/// Output parameter ids, read by the bake and the exporters.
pub mod output_param {
    pub const ALPHA_MODE: &str = "alphaMode";
    pub const ALPHA_CUTOFF: &str = "alphaCutoff";
    pub const RELIEF: &str = "relief";
    pub const NORMAL_STRENGTH: &str = "normalStrength";
    pub const OCCLUSION: &str = "occlusion";
    pub const OCCLUSION_RADIUS: &str = "occlusionRadius";
}

pub const ALPHA_MODES: [(&str, &str); 3] =
    [("OPAQUE", "Opaque"), ("MASK", "Cutout (mask)"), ("BLEND", "Translucent (blend)")];

/// The material the document exports. The bake turns its input into the engine's maps: normals and cavity occlusion
/// come from the height, sized by Relief, so one setting keeps the normal map, the occlusion and the height map
/// consistent at every resolution.
pub fn nodes() -> Vec<LabNodeDefinition> {
    vec![
        node(node_type::OUTPUT, "Material Output", category::OUTPUT, vec![], output)
            .description("The finished material: what the preview shows and Export writes. Normals and occlusion are baked from the height here.")
            .keywords(["export", "result", "final", "pbr", "engine"])
            .unique()
            .inputs([material_in(), PortSpec::new(port::NORMAL, "Detail Normal", port_type::COLOR).optional()])
            .outputs([PortSpec::new(port::OUT, "Material", port_type::MATERIAL)])
            .params([
                param::float(output_param::RELIEF, 0.0, 0.25, 0.02).step(0.001).slider_max(0.1).help("How deep the full height range is, as a fraction of the tile. Normals and occlusion follow from it."),
                param::float(output_param::NORMAL_STRENGTH, 0.0, 4.0, 1.0).title("Normal strength").help("Exaggerates (or flattens) the normal map without changing the height."),
                param::float(output_param::OCCLUSION, 0.0, 1.0, 0.8).title("Cavity occlusion").help("Darkens ambient light in crevices, from the height. Multiplies the material's own occlusion."),
                param::float(output_param::OCCLUSION_RADIUS, 0.002, 0.1, 0.02).step(0.001).title("Occlusion reach").help("How far, as a fraction of the tile, crevices look for walls."),
                param::option(output_param::ALPHA_MODE, ALPHA_MODES, AlphaMode::Opaque.as_str()).title("Transparency"),
                param::float(output_param::ALPHA_CUTOFF, 0.0, 1.0, 0.5).title("Cutout threshold").visible_when(output_param::ALPHA_MODE, [AlphaMode::Mask.as_str()]),
            ]),
    ]
}

fn output(context: &mut NodeContext, _p: &ParamReader) -> EvalResult {
    // Pass the material through so the node shows the finished ball; the bake reads the input itself.
    let material = context.require_material(port::MATERIAL)?;
    let copy = context.copy_of_material(&material);
    context.set_output(port::OUT, NodeValue::Material(copy))
}
