// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Evaluation on a worker thread: re-evaluates the graph on the GPU whenever it changes (at the preview resolution),
//! makes node thumbnails, bakes the previewed material and reads its channels back for the channel strip.
//!
//! The worker owns a caching [`MaterialExecutor`], so a parameter change re-runs only that node and what depends on it.
//! It always takes the latest request, and a new build cancels the one in flight at its next node. It works on a device
//! of its own (see [`LabGpu::on_adapter`]), so the previewed maps come back as pixels for the preview to upload to
//! the renderer's.

use crate::bake::{
    BakeOptions,
    BakeSettings,
    bake_material,
    display_field,
};
use crate::constants::{
    node_type,
    port,
};
use crate::gpu::executor::{
    MaterialExecutor,
    MaterialScene,
    NodeResult,
};
use crate::gpu::lab_gpu::LabGpu;
use crate::gpu::textures::{
    FieldKind,
    NodeValue,
};
use crate::nodes::LabRegistry;
use crate::preview::material::{
    BakedMapPixels,
    MipChain,
    read_mip_chains,
};
use crate::settings::MaterialSettings;
use crate::workbench::background_work::{
    Reporter,
    Request,
    Worker,
};
use joy_engine::node_graph::{
    Built,
    CancelWatch,
    EvaluateOptions,
    Graph,
    GraphAsset,
    NodeImage,
    NodeReport,
    ThumbnailQueue,
    progress_message,
    resolve_params,
};
use std::collections::{
    BTreeMap,
    HashMap,
};
use std::sync::Arc;

/// Node thumbnails' edge length in pixels.
pub const THUMBNAIL_SIZE: u32 = 112;

/// The channel strip's images, pixels (at most).
const CHANNEL_THUMBNAIL_SIZE: u32 = 64;

/// A channel of the previewed material the 2D view can show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MapChannel {
    #[default]
    BaseColor,
    Normal,
    Height,
    Roughness,
    Metallic,
    Occlusion,
    Emissive,
    Opacity,
}

impl MapChannel {
    pub const ALL: [MapChannel; 8] = [
        MapChannel::BaseColor,
        MapChannel::Normal,
        MapChannel::Height,
        MapChannel::Roughness,
        MapChannel::Metallic,
        MapChannel::Occlusion,
        MapChannel::Emissive,
        MapChannel::Opacity,
    ];

    pub fn title(self) -> &'static str {
        match self {
            MapChannel::BaseColor => "Base",
            MapChannel::Normal => "Normal",
            MapChannel::Height => "Height",
            MapChannel::Roughness => "Rough",
            MapChannel::Metallic => "Metal",
            MapChannel::Occlusion => "AO",
            MapChannel::Emissive => "Glow",
            MapChannel::Opacity => "Alpha",
        }
    }
}

/// What to build.
#[derive(Clone, Debug)]
pub struct BuildRequest {
    pub graph: Graph,
    pub settings: MaterialSettings,
    pub assets: Arc<BTreeMap<String, GraphAsset>>,
    /// Texels per side.
    pub resolution: u32,
    /// The node the preview shows.
    pub preview: Option<String>,
    /// Evaluate the graph (false: only the preview changed).
    pub evaluate: bool,
    /// Draw every node's thumbnail, not only the ones that ran (after opening a document).
    pub all_thumbnails: bool,
}

impl Request for BuildRequest {
    /// Only the newest graph matters, but a skipped request may have asked for more than it does.
    fn merge(self, newer: Self) -> Self {
        BuildRequest {
            evaluate: self.evaluate || newer.evaluate,
            all_thumbnails: self.all_thumbnails || newer.all_thumbnails,
            ..newer
        }
    }
}

/// What the preview shows after a build, as pixels.
#[derive(Clone, Debug, Default)]
pub struct PreviewResult {
    /// The previewed node's material, baked (or none for fields).
    pub maps: Option<BakedMapPixels>,
    /// The baked height as an 8-bit display image with mips.
    pub height_display: Option<MipChain>,
    /// A previewed gray or color field as a display image with mips.
    pub field_display: Option<MipChain>,
    /// Small RGBA8 images of each channel: (channel, size, pixels).
    pub channels: Vec<(MapChannel, u32, Vec<u8>)>,
}

/// What the worker reports back.
#[derive(Debug)]
pub enum Update {
    Progress(String),
    Built(Built),
    Preview(Box<PreviewResult>),
    Failed(String),
}

/// The handle the editor keeps: send requests, poll updates.
pub struct Evaluator(Worker<BuildRequest, Update>);

impl Evaluator {
    /// Start the worker.
    pub fn start(gpu: Arc<LabGpu>, registry: Arc<LabRegistry>) -> Evaluator {
        let executor = MaterialExecutor::new(gpu, Arc::clone(&registry), true);
        let mut builder = Builder {
            executor,
            registry,
            thumbnails: ThumbnailQueue::default(),
        };
        Evaluator(Worker::start("material-lab evaluation", move |request, watch, reporter| {
            builder.handle(&request, watch, reporter);
        }))
    }

    /// Re-evaluate (cancelling a build in flight) and refresh the preview.
    pub fn build(&mut self, request: BuildRequest) {
        if request.evaluate {
            self.0.restart(request);
        } else {
            self.0.follow(request);
        }
    }

    /// Everything the worker posted since the last poll.
    pub fn poll(&mut self) -> Vec<Update> {
        self.0.poll()
    }

    /// Whether the worker has work in hand.
    pub fn is_busy(&self) -> bool {
        self.0.is_busy()
    }
}

/// The worker's side: the executor and what it still has to draw.
struct Builder {
    executor: MaterialExecutor,
    registry: Arc<LabRegistry>,
    thumbnails: ThumbnailQueue,
}

impl Builder {
    fn handle(&mut self, request: &BuildRequest, watch: &CancelWatch, reporter: &Reporter<Update>) {
        // A cancelled build leaves the preview to the one replacing it.
        if request.evaluate && !self.build(request, watch, reporter) {
            return;
        }
        reporter.send(match self.preview(request) {
            Ok(result) => Update::Preview(Box::new(result)),
            Err(message) => Update::Failed(message),
        });
    }

    /// Returns false when cancelled.
    fn build(&mut self, request: &BuildRequest, watch: &CancelWatch, reporter: &Reporter<Update>) -> bool {
        let BuildRequest {
            graph,
            settings,
            assets,
            resolution,
            ..
        } = request;
        reporter.send(Update::Progress("Building…".into()));
        self.thumbnails.start(graph, *resolution, request.all_thumbnails);
        let scene = MaterialScene {
            graph,
            settings,
            assets,
            size: *resolution,
        };
        let mut on_node =
            |id: &str, _: &NodeResult| reporter.send(Update::Progress(progress_message(graph, &self.registry, id)));
        let report = self.executor.evaluate(
            &scene,
            EvaluateOptions {
                targets: None,
                is_cancelled: &|| watch.is_cancelled(),
                on_node_evaluated: Some(&mut on_node),
            },
        );
        let Some(undrawn) = self.thumbnails.finish(&report) else { return false };
        let mut thumbnails = self.executor.thumbnails(&undrawn, THUMBNAIL_SIZE).unwrap_or_else(|error| {
            reporter.send(Update::Failed(error.to_string()));
            HashMap::new()
        });
        let nodes = graph.nodes.iter().map(|node| {
            let mut report = NodeReport::from(self.executor.result(&node.id));
            report.thumbnail = thumbnails.remove(&node.id).map(|thumbnail| NodeImage {
                size: THUMBNAIL_SIZE,
                pixels: thumbnail.pixels,
            });
            (node.id.clone(), report)
        });
        reporter.send(Update::Built(Built {
            nodes: nodes.collect(),
            evaluated: report.evaluated.len(),
            duration: report.duration,
            resolution: *resolution,
        }));
        true
    }

    /// Bake the previewed node's material (or show its field). The Material Output bakes its input with its own
    /// settings; other material nodes bake with the Output's settings so they match.
    fn preview(&mut self, request: &BuildRequest) -> Result<PreviewResult, String> {
        let mut result = PreviewResult::default();
        let (Some(frame_uniform), Some(node)) = (
            self.executor.current_frame_uniform().cloned(),
            request.preview.as_deref().and_then(|id| request.graph.node(id)),
        ) else {
            return Ok(result);
        };
        let gpu = Arc::clone(self.executor.gpu());
        let empty_uniform = self.executor.empty_uniform().clone();
        let settings = self.output_bake_settings(&request.graph);
        let mut material = None;
        let mut detail_normal = None;
        let mut field = None;
        match self.executor.value(&node.id, None) {
            Some(NodeValue::Material(value)) => {
                material = Some(value.clone());
                if node.node_type == node_type::OUTPUT {
                    detail_normal = request
                        .graph
                        .input_edge(&node.id, port::NORMAL)
                        .and_then(|edge| self.executor.value(&edge.from.node, Some(&edge.from.port)))
                        .and_then(NodeValue::as_field)
                        .filter(|field| field.kind() == FieldKind::Color)
                        .cloned();
                }
            }
            Some(NodeValue::Field(value)) => field = Some(value.clone()),
            None => {}
        }
        if let Some(material) = material {
            let maps = bake_material(BakeOptions {
                gpu: &gpu,
                frame_uniform: &frame_uniform,
                empty_uniform: &empty_uniform,
                material: &material,
                detail_normal: detail_normal.as_ref(),
                settings,
                size: None,
            })?;
            let height = display_field(&gpu, &frame_uniform, &empty_uniform, &maps.height)?;
            let pixels = BakedMapPixels::read(&gpu, &maps)?;
            let height = read_mip_chains(&gpu, &[&height])?.remove(0);
            result.channels = channel_images(&pixels, &height);
            result.maps = Some(pixels);
            result.height_display = Some(height);
        } else if let Some(field) = field {
            let display = display_field(&gpu, &frame_uniform, &empty_uniform, &field)?;
            result.field_display = Some(read_mip_chains(&gpu, &[&display])?.remove(0));
        }
        Ok(result)
    }

    fn output_bake_settings(&self, graph: &Graph) -> BakeSettings {
        graph
            .nodes
            .iter()
            .find(|node| node.node_type == node_type::OUTPUT)
            .and_then(|node| {
                let definition = self.registry.get(&node.node_type)?;
                Some(BakeSettings::from_params(&resolve_params(&definition.params, &node.params)))
            })
            .unwrap_or_default()
    }
}

/// Small versions of each baked channel, from the maps' mips.
fn channel_images(maps: &BakedMapPixels, height: &MipChain) -> Vec<(MapChannel, u32, Vec<u8>)> {
    let (size, base) = maps.base_color.level_at_most(CHANNEL_THUMBNAIL_SIZE);
    let (_, normal) = maps.normal.level_at_most(CHANNEL_THUMBNAIL_SIZE);
    let (_, orm) = maps.orm.level_at_most(CHANNEL_THUMBNAIL_SIZE);
    let (_, emissive) = maps.emissive.level_at_most(CHANNEL_THUMBNAIL_SIZE);
    let (height_size, height) = height.level_at_most(CHANNEL_THUMBNAIL_SIZE);
    let image = |source: &[u8], channel: Option<usize>| -> Vec<u8> {
        source
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|texel| match channel {
                None => [texel[0], texel[1], texel[2], 255],
                Some(channel) => [texel[channel], texel[channel], texel[channel], 255],
            })
            .collect()
    };
    vec![
        (MapChannel::BaseColor, size, image(base, None)),
        (MapChannel::Normal, size, image(normal, None)),
        (MapChannel::Height, height_size, image(height, Some(0))),
        (MapChannel::Roughness, size, image(orm, Some(1))),
        (MapChannel::Metallic, size, image(orm, Some(2))),
        (MapChannel::Occlusion, size, image(orm, Some(0))),
        (MapChannel::Emissive, size, image(emissive, None)),
        (MapChannel::Opacity, size, image(base, Some(3))),
    ]
}
