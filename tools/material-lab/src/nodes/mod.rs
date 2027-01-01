// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Every Material Lab node type: graph metadata (ids, ports, parameters; tests/fixtures/registry.json keeps the
//! original TypeScript version's, so documents stay compatible) plus the kernels each dispatches and the function that
//! records them.

pub mod adjust;
pub mod color;
pub mod generate;
pub mod height;
pub mod layer;
pub mod material;
pub mod output;
pub mod pattern;
pub mod script;
pub mod surface;

use crate::constants::{
    port,
    port_type,
};
use crate::gpu::kernel::KernelSpec;
use crate::gpu::node_context::NodeContext;
use joy_engine::node_graph::{
    NodeDefinition,
    NodeRegistry,
    ParamReader,
    ParamValues,
    PortSpec,
    PortTypeInfo,
};

/// What a node's evaluation returns: nothing, or a readable message the editor shows on the node.
pub type EvalResult = Result<(), String>;

/// Records a node's work.
pub type Evaluate = fn(&mut NodeContext, &ParamReader) -> EvalResult;

/// Kernels that depend on a node's parameters (a pixel script's compiled source), or a readable message for bad
/// parameters.
pub type DynamicKernels = fn(&ParamValues) -> Result<Vec<KernelSpec>, String>;

/// Material Lab's half of a node type: the kernels `evaluate` may run (compiled before the first evaluation) and the
/// function itself.
pub struct LabNode {
    pub kernels: Vec<&'static KernelSpec>,
    pub dynamic_kernels: Option<DynamicKernels>,
    pub evaluate: Evaluate,
}

impl std::fmt::Debug for LabNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "LabNode({} kernels)", self.kernels.len())
    }
}

pub type LabNodeDefinition = NodeDefinition<LabNode>;
pub type LabRegistry = NodeRegistry<LabNode>;

/// A node definition with its kernels and evaluate function.
pub fn node(
    id: &str,
    title: &str,
    category: &str,
    kernels: Vec<&'static KernelSpec>,
    evaluate: Evaluate,
) -> LabNodeDefinition {
    NodeDefinition::new(
        id,
        title,
        category,
        LabNode {
            kernels,
            dynamic_kernels: None,
            evaluate,
        },
    )
}

/// Wire colors: gray reads as neutral, color as the editor's violet, and materials in the brand orange, since they're
/// the main path.
pub const GRAY_COLOR: u32 = 0xc4d4e8;
pub const COLOR_COLOR: u32 = 0xc9a7ff;
pub const MATERIAL_COLOR: u32 = 0xed6c39;

/// A registry with Material Lab's port types, conversions and node types, in library order: the approachable path
/// (whole surfaces and layers) first, the detailed field nodes after. Gray and color convert into each other
/// automatically; materials only travel between material ports (Split and Compose cross over).
pub fn create_registry() -> LabRegistry {
    let mut registry = LabRegistry::new();
    registry.register_port_type(PortTypeInfo::new(port_type::GRAY, "Gray", GRAY_COLOR));
    registry.register_port_type(PortTypeInfo::new(port_type::COLOR, "Color", COLOR_COLOR));
    registry.register_port_type(PortTypeInfo::new(port_type::MATERIAL, "Material", MATERIAL_COLOR));
    registry.register_conversion(port_type::GRAY, port_type::COLOR);
    registry.register_conversion(port_type::COLOR, port_type::GRAY);
    let nodes = surface::nodes()
        .into_iter()
        .chain(layer::nodes())
        .chain(material::nodes())
        .chain(script::nodes())
        .chain(generate::nodes())
        .chain(pattern::nodes())
        .chain(adjust::nodes())
        .chain(color::nodes())
        .chain(height::nodes())
        .chain(output::nodes());
    for definition in nodes {
        registry.register(definition).expect("Material Lab's node table is valid");
    }
    registry
}

// Port shorthands shared by the node files.
pub fn gray_in() -> PortSpec {
    PortSpec::new(port::IN, "In", port_type::GRAY)
}

pub fn color_in() -> PortSpec {
    PortSpec::new(port::IN, "In", port_type::COLOR)
}

pub fn gray_out() -> PortSpec {
    PortSpec::new(port::OUT, "Out", port_type::GRAY)
}

pub fn color_out() -> PortSpec {
    PortSpec::new(port::OUT, "Color", port_type::COLOR)
}

pub fn mask_in() -> PortSpec {
    PortSpec::new(port::MASK, "Mask", port_type::GRAY).optional()
}

pub fn material_in() -> PortSpec {
    PortSpec::new(port::MATERIAL, "Material", port_type::MATERIAL)
}

pub fn material_out() -> PortSpec {
    PortSpec::new(port::OUT, "Material", port_type::MATERIAL)
}

/// The index of an option id in its list (for packing into uniforms).
pub fn option_index(options: &[(&str, &str)], id: &str) -> u32 {
    options.iter().position(|(option, _)| *option == id).unwrap_or(0) as u32
}

pub const DEGREES: f64 = std::f64::consts::PI / 180.0;

/// The unit a float parameter carries when it's a fraction of the tile's width, shown in cm or m from the document's
/// tile size.
pub const UNIT_TILE: &str = "tile";
pub const UNIT_DEGREES: &str = "°";

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
