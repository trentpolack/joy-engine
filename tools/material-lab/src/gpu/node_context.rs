// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! What a node's `evaluate` works with: its inputs, the frame, and a recorder for its kernels.

use super::builtin_kernels;
use super::images::ImageCache;
use super::lab_gpu::LabGpu;
use super::recorder::{
    Dispatch,
    Recorder,
};
use super::textures::{
    Field,
    FieldKind,
    MaterialValue,
    NodeValue,
};
use crate::constants::port_type;
use crate::nodes::LabNodeDefinition;
use joy_engine::compute::{
    KernelSpec,
    wgpu,
};
use joy_engine::node_graph::{
    GraphAsset,
    NodeOutputs,
    mix_seeds,
};
use std::collections::{
    BTreeMap,
    HashMap,
};

/// The frame as nodes see it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameInfo {
    /// Texels per side of every output.
    pub size: u32,
    /// The document seed.
    pub seed: u32,
    /// Meters one tile covers (for display; kernels work in texture space).
    pub tile_size: f64,
}

/// What a node's evaluation reads and records into.
///
/// Ownership: outputs belong to the executor once [`NodeContext::finish`] runs. Scratch fields and buffers made through
/// the context live until the node finishes, so nodes never free anything themselves. Inputs are shared: a node must
/// not write to them or hand them on as outputs (use [`NodeContext::copy_of`]).
pub struct NodeContext<'a> {
    pub recorder: Recorder<'a>,
    pub frame: FrameInfo,
    /// The node's own seed mixed with the document seed.
    pub seed: u32,
    /// The node's label, or its type's title.
    pub label: String,
    definition: &'a LabNodeDefinition,
    inputs: HashMap<String, NodeValue>,
    outputs: NodeOutputs<NodeValue>,
    converted: HashMap<String, Field>,
    images: &'a mut ImageCache,
    assets: &'a BTreeMap<String, GraphAsset>,
}

impl<'a> NodeContext<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        recorder: Recorder<'a>,
        frame: FrameInfo,
        node_seed: u32,
        label: String,
        definition: &'a LabNodeDefinition,
        inputs: HashMap<String, NodeValue>,
        images: &'a mut ImageCache,
        assets: &'a BTreeMap<String, GraphAsset>,
    ) -> Self {
        NodeContext {
            recorder,
            seed: mix_seeds(frame.seed, node_seed),
            frame,
            label,
            definition,
            inputs,
            outputs: NodeOutputs::new(),
            converted: HashMap::new(),
            images,
            assets,
        }
    }

    pub fn gpu(&self) -> &'a LabGpu {
        self.recorder.gpu
    }

    /// Texels per side of every output.
    pub fn size(&self) -> u32 {
        self.frame.size
    }

    /// Whether something is wired into `port`.
    pub fn has(&self, port: &str) -> bool {
        self.inputs.contains_key(port)
    }

    /// The field wired into a gray or color `port`, converted to the port's type, or `None`. A color feeding a gray
    /// port becomes its luma; a gray feeding a color port becomes an opaque gray.
    pub fn field(&mut self, port: &str) -> Result<Option<Field>, String> {
        let Some(value) = self.inputs.get(port) else { return Ok(None) };
        let NodeValue::Field(field) = value else {
            return Err(format!("{} takes a gray or color wire, not a material.", self.port_title(port)));
        };
        let field = field.clone();
        let wanted = match self.definition.input(port).map(|spec| spec.port_type.as_str()) {
            Some(port_type::COLOR) => FieldKind::Color,
            Some(port_type::GRAY) => FieldKind::Gray,
            _ => field.kind(),
        };
        if wanted == field.kind() {
            return Ok(Some(field));
        }
        if let Some(existing) = self.converted.get(port) {
            return Ok(Some(existing.clone()));
        }
        let converted = self.recorder.scratch(wanted, field.size());
        let kernel =
            if wanted == FieldKind::Color { &builtin_kernels::GRAY_TO_COLOR } else { &builtin_kernels::COLOR_TO_GRAY };
        self.recorder.run(kernel, Dispatch::plain().reads([&field]).write(&converted))?;
        self.converted.insert(port.to_owned(), converted.clone());
        Ok(Some(converted))
    }

    /// Like [`NodeContext::field`], but an error when nothing is connected.
    pub fn require_field(&mut self, port: &str) -> Result<Field, String> {
        match self.field(port)? {
            Some(field) => Ok(field),
            None => Err(format!("Connect something to {}.", self.port_title(port))),
        }
    }

    /// The field wired into `port`, or a temporary 1×1 constant when nothing is.
    pub fn field_or(&mut self, port: &str, kind: FieldKind, value: &[f64]) -> Result<Field, String> {
        match self.field(port)? {
            Some(field) => Ok(field),
            None => Ok(self.recorder.scratch_constant(kind, value)),
        }
    }

    /// The material wired into `port`, or `None`.
    pub fn material(&self, port: &str) -> Result<Option<MaterialValue>, String> {
        match self.inputs.get(port) {
            None => Ok(None),
            Some(NodeValue::Material(material)) => Ok(Some(material.clone())),
            Some(NodeValue::Field(_)) => Err(format!("{} takes a material wire.", self.port_title(port))),
        }
    }

    /// Like [`NodeContext::material`], but an error when nothing is connected.
    pub fn require_material(&self, port: &str) -> Result<MaterialValue, String> {
        match self.material(port)? {
            Some(material) => Ok(material),
            None => Err(format!("Connect a material to {}.", self.port_title(port))),
        }
    }

    /// The full-size field for gray or color output `port`, allocated on first use.
    pub fn output(&mut self, port: &str) -> Result<Field, String> {
        if let Some(existing) = self.outputs.get(port) {
            return match existing {
                NodeValue::Field(field) => Ok(field.clone()),
                NodeValue::Material(_) => Err(format!("{}: output \"{port}\" is a material.", self.label)),
            };
        }
        let kind = match self.output_type(port)? {
            port_type::MATERIAL => {
                return Err(format!("{}: output \"{port}\" is a material; use output_material.", self.label));
            }
            port_type::COLOR => FieldKind::Color,
            _ => FieldKind::Gray,
        };
        let field = self.gpu().acquire_field(kind, self.size());
        self.outputs.insert(port.to_owned(), NodeValue::Field(field.clone()));
        Ok(field)
    }

    /// Full-size fields for material output `port`, allocated on first use.
    pub fn output_material(&mut self, port: &str) -> Result<MaterialValue, String> {
        if let Some(existing) = self.outputs.get(port) {
            return match existing {
                NodeValue::Material(material) => Ok(material.clone()),
                NodeValue::Field(_) => Err(format!("{}: output \"{port}\" is not a material.", self.label)),
            };
        }
        if self.output_type(port)? != port_type::MATERIAL {
            return Err(format!("{}: output \"{port}\" is not a material.", self.label));
        }
        let size = self.size();
        let gpu = self.gpu();
        let material = MaterialValue {
            albedo: gpu.acquire_field(FieldKind::Color, size),
            surface: gpu.acquire_field(FieldKind::Surface, size),
            emissive: gpu.acquire_field(FieldKind::Color, size),
        };
        self.outputs.insert(port.to_owned(), NodeValue::Material(material.clone()));
        Ok(material)
    }

    /// Hand a value the node made itself (constants, copies) to output `port`.
    pub fn set_output(&mut self, port: &str, value: NodeValue) -> Result<(), String> {
        self.output_type(port)?;
        self.outputs.insert(port.to_owned(), value);
        Ok(())
    }

    /// A 1×1 field holding `value`, for an output or a material channel.
    pub fn constant(&self, kind: FieldKind, value: &[f64]) -> Field {
        self.gpu().constant_field(kind, value)
    }

    /// A copy of a field (to pass an input through unchanged).
    pub fn copy_of(&mut self, field: &Field) -> Field {
        let copy = self.gpu().acquire_field(field.kind(), field.size());
        self.recorder.copy_field(field, &copy);
        copy
    }

    /// A copy of a material.
    pub fn copy_of_material(&mut self, material: &MaterialValue) -> MaterialValue {
        MaterialValue {
            albedo: self.copy_of(&material.albedo),
            surface: self.copy_of(&material.surface),
            emissive: self.copy_of(&material.emissive),
        }
    }

    /// A temporary field (at the working size when `size` is `None`).
    pub fn scratch(&mut self, kind: FieldKind, size: Option<u32>) -> Field {
        let size = size.unwrap_or(self.frame.size);
        self.recorder.scratch(kind, size)
    }

    /// A temporary 1×1 constant.
    pub fn scratch_constant(&mut self, kind: FieldKind, value: &[f64]) -> Field {
        self.recorder.scratch_constant(kind, value)
    }

    /// Record one dispatch.
    pub fn run(&mut self, kernel: &KernelSpec, dispatch: Dispatch<'_>) -> Result<(), String> {
        Ok(self.recorder.run(kernel, dispatch)?)
    }

    /// An embedded image on the GPU (`None` when the asset is missing): RGBA floats holding the file's values (sRGB color
    /// as stored), at the file's own size.
    pub fn load_image(&mut self, asset_id: &str) -> Result<Option<wgpu::TextureView>, String> {
        self.images.load(self.recorder.gpu, self.assets, asset_id)
    }

    /// Executor only: submit remaining work and hand over the outputs. Fails when the node didn't produce every
    /// declared output.
    pub fn finish(mut self) -> Result<NodeOutputs<NodeValue>, String> {
        self.recorder.submit();
        if let Some(missing) =
            self.definition.outputs.iter().find(|spec| !spec.optional && !self.outputs.contains_key(&spec.id))
        {
            return Err(format!("{} didn't write its {} output.", self.label, missing.title));
        }
        Ok(std::mem::take(&mut self.outputs))
    }

    fn output_type(&self, port: &str) -> Result<&'a str, String> {
        let definition: &'a LabNodeDefinition = self.definition;
        definition
            .output(port)
            .map(|spec| spec.port_type.as_str())
            .ok_or_else(|| format!("{} has no output \"{port}\".", self.label))
    }

    fn port_title(&self, port: &str) -> String {
        self.definition.input(port).map_or_else(|| port.to_owned(), |spec| spec.title.clone())
    }
}
