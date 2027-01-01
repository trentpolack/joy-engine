// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Evaluates material graphs on the GPU.

use super::builtin_kernels::{
    self,
    THUMBNAIL_FIELD,
    THUMBNAIL_MATERIAL,
};
use super::images::ImageCache;
use super::lab_gpu::LabGpu;
use super::node_context::{
    FrameInfo,
    NodeContext,
};
use super::readback::read_rgba8;
use super::recorder::{
    Dispatch,
    Recorder,
    WriteTarget,
};
use super::textures::{
    FieldKind,
    NodeValue,
};
use crate::document::MaterialDocument;
use crate::nodes::{
    LabNode,
    LabRegistry,
};
use crate::settings::MaterialSettings;
use joy_engine::compute::{
    GpuError,
    KernelSpec,
    UniformWriter,
    wgpu,
};
use joy_engine::node_graph::{
    EvaluateOptions,
    EvaluationReport,
    Graph,
    GraphAsset,
    GraphEvaluator,
    NodeError,
    NodeOutputs,
    NodeRun,
    NodeRunner,
    ParamReader,
};
use std::collections::{
    BTreeMap,
    HashMap,
};
use std::sync::Arc;
use std::time::Instant;

/// What the executor evaluates: a graph with its settings and embedded assets, at a size.
#[derive(Clone, Copy, Debug)]
pub struct MaterialScene<'a> {
    pub graph: &'a Graph,
    pub settings: &'a MaterialSettings,
    pub assets: &'a BTreeMap<String, GraphAsset>,
    /// Texels per side of every output.
    pub size: u32,
}

impl<'a> MaterialScene<'a> {
    /// A document's graph, settings, and assets, built at `size` texels per side.
    pub fn of_document(document: &'a MaterialDocument, size: u32) -> Self {
        MaterialScene {
            graph: &document.graph,
            settings: &document.settings,
            assets: &document.assets,
            size,
        }
    }
}

/// The last evaluation of one node.
pub type NodeResult = joy_engine::node_graph::NodeResult<NodeValue>;

/// A thumbnail of one node's primary output: RGBA8, `size * size` pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeThumbnail {
    pub pixels: Vec<u8>,
    pub size: u32,
}

// Thumbnails share one atlas texture, this many to a row.
const ATLAS_COLUMNS: u32 = 16;

/// Evaluates material graphs on the GPU, with [`GraphEvaluator`]'s caching. It waits for each node's GPU work, so
/// cancelling a build stops the GPU too and each node's duration means something.
///
/// Result values belong to the executor; fields are shared handles, so cloning one keeps it alive past the next
/// evaluation.
pub struct MaterialExecutor {
    gpu: Arc<LabGpu>,
    registry: Arc<LabRegistry>,
    evaluator: GraphEvaluator<NodeValue>,
    /// The frame of the last evaluation and its uniform.
    frame: Option<(FrameInfo, wgpu::Buffer)>,
    empty_uniform: wgpu::Buffer,
    images: ImageCache,
}

impl std::fmt::Debug for MaterialExecutor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MaterialExecutor(on {:?})", self.gpu)
    }
}

impl MaterialExecutor {
    /// `cache`: keep every node's outputs between evaluations (interactive editing); without it only the targets'
    /// outputs survive (large exports).
    pub fn new(gpu: Arc<LabGpu>, registry: Arc<LabRegistry>, cache: bool) -> Self {
        let empty_uniform = gpu.create_uniform(&[0; 16], "empty params");
        MaterialExecutor {
            gpu,
            registry,
            evaluator: GraphEvaluator::new(cache),
            frame: None,
            empty_uniform,
            images: ImageCache::default(),
        }
    }

    pub fn gpu(&self) -> &Arc<LabGpu> {
        &self.gpu
    }

    /// The last result for a node, if it has been evaluated.
    pub fn result(&self, node_id: &str) -> Option<&NodeResult> {
        self.evaluator.result(node_id)
    }

    /// One output of a node (its first output when `port` is `None`), or `None` when the node hasn't produced it.
    pub fn value(&self, node_id: &str, port: Option<&str>) -> Option<&NodeValue> {
        self.evaluator.value(node_id, port)
    }

    /// The frame uniform of the last evaluation (for recorders sharing kernels).
    pub fn current_frame_uniform(&self) -> Option<&wgpu::Buffer> {
        self.frame.as_ref().map(|(_, uniform)| uniform)
    }

    /// The empty uniform kernels without parameters bind.
    pub fn empty_uniform(&self) -> &wgpu::Buffer {
        &self.empty_uniform
    }

    /// Draw each node's primary output into a thumbnail (fields as images, materials as lit balls) and read them back.
    /// Nodes without a result (or with an error) are skipped.
    pub fn thumbnails(&self, node_ids: &[String], size: u32) -> Result<HashMap<String, NodeThumbnail>, GpuError> {
        let mut thumbnails = HashMap::new();
        let entries: Vec<(&String, &NodeValue)> =
            node_ids.iter().filter_map(|id| self.value(id, None).map(|value| (id, value))).collect();
        let Some((frame, frame_uniform)) = &self.frame else { return Ok(thumbnails) };
        if entries.is_empty() || size == 0 {
            return Ok(thumbnails);
        }
        self.gpu.compile_all(&builtin_kernels::ALL);

        let count = entries.len() as u32;
        let columns = ATLAS_COLUMNS.min(count);
        let rows = count.div_ceil(columns);
        let (atlas_width, atlas_height) = (columns * size, rows * size);
        let atlas = self.gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("thumbnail atlas"),
            size: wgpu::Extent3d {
                width: atlas_width,
                height: atlas_height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = atlas.create_view(&wgpu::TextureViewDescriptor::default());
        let target = || WriteTarget {
            view: &view,
            width: atlas_width,
            height: atlas_height,
        };
        let errors = self.gpu.capture_errors();
        let mut recorder = Recorder::new(&self.gpu, frame_uniform, &self.empty_uniform, frame.size, "thumbnails");
        let origin = |slot: u32| ((slot % columns) * size, (slot / columns) * size);
        for (slot, (_, value)) in entries.iter().enumerate() {
            let (x, y) = origin(slot as u32);
            match value {
                NodeValue::Material(material) => {
                    let params = UniformWriter::new().u32(size).u32(x).u32(y).u32(0);
                    recorder.run(
                        &THUMBNAIL_MATERIAL,
                        Dispatch::new(params).reads(material.fields()).write(target()).size(size, size),
                    )?;
                }
                NodeValue::Field(field) => {
                    let is_color = u32::from(field.kind() == FieldKind::Color);
                    let params = UniformWriter::new().u32(size).u32(x).u32(y).u32(is_color);
                    recorder
                        .run(&THUMBNAIL_FIELD, Dispatch::new(params).reads([field]).write(target()).size(size, size))?;
                }
            }
        }
        recorder.submit();
        drop(recorder);
        if let Some(error) = errors.finish() {
            return Err(GpuError::Validation(error));
        }
        let bytes = read_rgba8(&self.gpu, &atlas, 0, atlas_width, atlas_height)?;

        let row_bytes = (size * 4) as usize;
        for (slot, (id, _)) in entries.iter().enumerate() {
            let (x, y) = origin(slot as u32);
            let mut pixels = Vec::with_capacity(row_bytes * size as usize);
            for row in 0..size {
                let start = ((y + row) * atlas_width + x) as usize * 4;
                pixels.extend_from_slice(&bytes[start..start + row_bytes]);
            }
            thumbnails.insert(
                (*id).clone(),
                NodeThumbnail {
                    pixels,
                    size,
                },
            );
        }
        Ok(thumbnails)
    }

    /// Evaluate the scene. Node errors don't fail the evaluation; they're recorded on the nodes.
    pub fn evaluate(&mut self, scene: &MaterialScene<'_>, options: EvaluateOptions<'_, NodeValue>) -> EvaluationReport {
        let started = Instant::now();
        // Compile what this graph uses before recording anything.
        self.compile_kernels(scene.graph);
        if (options.is_cancelled)() {
            return EvaluationReport::cancelled();
        }
        let (frame, frame_uniform) = self.prepare_frame(scene);
        let assets_key = scene.assets.keys().cloned().collect::<Vec<_>>().join(",");
        let context = format!("[{},{}]|{assets_key}", frame.size, frame.seed);
        let mut runner = MaterialRunner {
            gpu: &self.gpu,
            frame,
            frame_uniform,
            empty_uniform: &self.empty_uniform,
            assets: scene.assets,
            images: &mut self.images,
        };
        let mut report = self.evaluator.evaluate(scene.graph, &self.registry, &context, options, &mut runner);
        self.gpu.trim_pool();
        report.duration = started.elapsed();
        report
    }

    /// Compile every kernel the graph's nodes may run. A shader that fails to compile surfaces as its node's error when
    /// it runs.
    fn compile_kernels(&self, graph: &Graph) {
        let node_types = graph.nodes.iter().filter_map(|node| self.registry.get(&node.node_type));
        let node_kernels = node_types.flat_map(|definition| definition.host.kernels.iter().copied());
        let kernels: Vec<&KernelSpec> = builtin_kernels::ALL.iter().copied().chain(node_kernels).collect();
        self.gpu.compile_all(&kernels);
    }

    /// The scene's frame and its uniform, remade when the size or seed changes.
    fn prepare_frame(&mut self, scene: &MaterialScene<'_>) -> (FrameInfo, wgpu::Buffer) {
        let MaterialSettings {
            seed,
            tile_size,
            ..
        } = *scene.settings;
        let frame = FrameInfo {
            size: scene.size,
            seed,
            tile_size,
        };
        let current = self.frame.as_ref().filter(|(current, _)| (current.size, current.seed) == (frame.size, seed));
        let uniform = match current {
            Some((_, uniform)) => uniform.clone(),
            None => {
                // A new frame: nothing cached was computed for it.
                self.evaluator.clear();
                let writer = UniformWriter::new().u32(frame.size).u32(seed).f32(1.0 / f64::from(frame.size)).u32(0);
                self.gpu.create_uniform(&writer.bytes(), "frame")
            }
        };
        self.frame = Some((frame, uniform.clone()));
        (frame, uniform)
    }
}

/// Runs material nodes in one frame.
struct MaterialRunner<'a> {
    gpu: &'a LabGpu,
    frame: FrameInfo,
    frame_uniform: wgpu::Buffer,
    empty_uniform: &'a wgpu::Buffer,
    assets: &'a BTreeMap<String, GraphAsset>,
    images: &'a mut ImageCache,
}

impl NodeRunner<LabNode> for MaterialRunner<'_> {
    type Value = NodeValue;

    fn run(&mut self, run: NodeRun<'_, LabNode, NodeValue>) -> Result<NodeOutputs<NodeValue>, NodeError> {
        // Kernels that depend on parameters (pixel scripts) compile here, so a script error lands on its node.
        let host = &run.definition.host;
        if let Some(dynamic_kernels) = host.dynamic_kernels {
            for kernel in dynamic_kernels(&run.params)? {
                self.gpu.compile(&kernel)?;
            }
            if (run.is_cancelled)() {
                return Err(NodeError::Cancelled);
            }
        }

        let node_seed = run.seed();
        let recorder =
            Recorder::new(self.gpu, &self.frame_uniform, self.empty_uniform, self.frame.size, run.label.clone());
        // Blame GPU errors while it runs on this node.
        let errors = self.gpu.capture_errors();
        let mut context = NodeContext::new(
            recorder,
            self.frame,
            node_seed,
            run.label,
            run.definition,
            run.inputs,
            self.images,
            self.assets,
        );
        let outputs = (host.evaluate)(&mut context, &ParamReader::new(run.params)).and_then(|()| context.finish());
        let error = errors.finish();
        self.gpu.wait()?;
        let outputs = outputs?;
        match error {
            Some(error) => Err(GpuError::Validation(error).into()),
            None => Ok(outputs),
        }
    }
}
