// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Node graphs for authoring tools (content layer): typed ports, parameters, wiring rules, cache signatures, evaluation,
//! repairing files, and undo. The crate knows nothing about what the nodes do or how they're drawn, so each tool
//! brings its own nodes, GPU programs, and interface. MATERIAL LAB is built on it.
//!
//! Documents saved by the retired TypeScript version of MATERIAL LAB open unchanged: [`serialize_graph_file`] writes the
//! same bytes it did (sorted keys, two space indents, numbers formatted the way JavaScript formats them), and
//! [`hash_string`] and [`compute_signatures`] give the same strings.
//!
//! - [`NodeRegistry`], [`NodeDefinition`], [`PortSpec`], [`PortTypeInfo`]: port types with wire colors, the conversions
//!   allowed between them, and node types, each carrying the host's own data in [`NodeDefinition::host`].
//! - [`param`], [`ParamSpec`], [`ParamValue`], [`coerce_param`], [`resolve_params`], [`is_param_visible`],
//!   [`ParamReader`]: typed parameters, coerced and clamped on read.
//! - [`Graph`]: nodes and wires as a plain value, with the operations that keep its invariants.
//! - [`compute_signatures`], [`hash_string`]: cache keys.
//! - [`GraphEvaluator`], [`NodeRunner`], [`CancelToken`]: running a graph's nodes in order with a cache, whatever it is
//!   the nodes compute.
//! - [`parse_graph_file`], [`serialize_graph_file`], [`GraphFile`]: the document wrapper, read with problems repaired
//!   and reported.
//! - [`History`]: snapshot undo and redo with coalescing.
//! - [`bake_ramp`], [`bake_curve`]: color ramps and remap curves as lookup tables for shaders.
//! - [`io`]: PNG, ZIP, CRC-32 and base64. [`json`]: JSON written the way JavaScript writes it, for exports that must
//!   keep their old bytes. [`js`]: JavaScript's number formatting and rounding (`String(x)`, `Math.round`, `toFixed`…),
//!   which those formats were defined with.
//!
//! Nothing here draws: the graph editor (session, canvas, quick-add, library, parameter controls, and inspector) is
//! `joy_authoring::graph_editor`.
//!
//! ```
//! use joy_node_graph::*;
//!
//! // What the host keeps per node type: here, a shader; in an app, its
//! // kernels and evaluate function too.
//! struct Kernel(&'static str);
//!
//! const TERRAIN_FILE: GraphFormat = GraphFormat { name: "terrain-tool", version: 1, migrate: None };
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let mut registry: NodeRegistry<Kernel> = NodeRegistry::new();
//! registry.register_port_type(PortTypeInfo::new("height", "Height", 0xED6C39));
//! registry.register(
//!     NodeDefinition::new("terrain.noise", "Noise", "Generate", Kernel("noise.wgsl"))
//!         .outputs([PortSpec::new("out", "Out", "height")])
//!         .params([param::float("scale", 0.002, 4.0, 0.35).logarithmic(), param::seed()]),
//! )?;
//!
//! let mut graph = Graph::new();
//! let noise = graph.add_node(registry.get("terrain.noise").unwrap(), (0.0, 0.0));
//! graph.set_node_param(&registry, &noise, "scale", 9.0); // clamped to 4
//!
//! let text = serialize_graph_file(&GraphFile::new(&TERRAIN_FILE, serde_json::json!({"resolution": 513}), graph));
//! let (document, issues) = parse_graph_file::<serde_json::Value, _>(&text, &TERRAIN_FILE, &registry)?;
//! assert!(issues.is_empty());
//! assert_eq!(ParamReader::new(document.graph.nodes[0].params.clone()).number("scale"), 4.0);
//! # Ok(())
//! # }
//! ```

mod curves;
mod evaluate;
mod file;
mod graph;
mod history;
pub mod io;
pub mod js;
pub mod json;
mod params;
mod registry;
mod reports;
mod signature;

pub use curves::{
    bake_curve,
    bake_ramp,
    sample_curve,
    sample_ramp,
};
pub use evaluate::{
    CancelToken,
    CancelWatch,
    EvaluateOptions,
    EvaluationReport,
    GraphEvaluator,
    NodeCallback,
    NodeError,
    NodeOutputs,
    NodeResult,
    NodeRun,
    NodeRunner,
    missing_input,
    mix_seeds,
    node_title,
};
pub use file::{
    FileError,
    GraphAsset,
    GraphFile,
    GraphFormat,
    GraphIssue,
    GraphSettings,
    IssueKind,
    Migrate,
    parse_graph_file,
    parse_graph_json,
    repair_graph,
    repair_notice,
    serialize_graph_file,
};
pub use graph::{
    ConnectError,
    Graph,
    GraphEdge,
    GraphNode,
    GraphPosition,
    PortRef,
};
pub use history::History;
pub use params::{
    CurvePoint,
    POINT_LIMIT,
    ParamColor,
    ParamCondition,
    ParamKind,
    ParamOption,
    ParamReader,
    ParamSpec,
    ParamValue,
    ParamValues,
    RampStop,
    SEED_MAX,
    coerce_param,
    is_param_visible,
    param,
    resolve_params,
};
pub use registry::{
    NodeDefinition,
    NodeRegistry,
    PortSpec,
    PortTypeInfo,
    RegistryError,
};
pub use reports::{
    Built,
    NodeImage,
    NodeReport,
    ThumbnailQueue,
    progress_message,
};
pub use signature::{
    compute_signatures,
    hash_string,
};
