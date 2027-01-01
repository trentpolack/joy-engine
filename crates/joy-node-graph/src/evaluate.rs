// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Evaluating a graph node by node, with a cache: everything about it that doesn't depend on what a node computes.
//!
//! [`GraphEvaluator`] decides which nodes run and in what order, gathers their inputs, records failures on the nodes,
//! and drops outputs nothing needs any more. The tool's [`NodeRunner`] runs one node. Values are whatever the tool's
//! wires carry; they're cloned along wires, so they should be handles (a pooled GPU field) rather than the data itself.

use std::collections::{
    HashMap,
    HashSet,
};
use std::sync::Arc;
use std::sync::atomic::{
    AtomicU64,
    Ordering,
};
use std::time::Duration;

use indexmap::IndexMap;
use web_time::Instant;

use crate::graph::{
    Graph,
    GraphNode,
};
use crate::params::{
    ParamKind,
    ParamValues,
    resolve_params,
};
use crate::registry::{
    NodeDefinition,
    NodeRegistry,
    PortSpec,
};
use crate::signature::compute_signatures;

/// A node's outputs by port id.
pub type NodeOutputs<V> = IndexMap<String, V>;

/// Why a node didn't produce its outputs.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NodeError {
    /// A readable message, shown on the node.
    #[error("{0}")]
    Message(String),
    /// The evaluation was cancelled part-way through the node.
    #[error("Evaluation cancelled.")]
    Cancelled,
}

impl NodeError {
    /// A failure with a readable message.
    pub fn message(text: impl Into<String>) -> Self {
        NodeError::Message(text.into())
    }
}

impl From<String> for NodeError {
    fn from(message: String) -> Self {
        NodeError::Message(message)
    }
}

impl From<&str> for NodeError {
    fn from(message: &str) -> Self {
        NodeError::Message(message.to_owned())
    }
}

/// The last evaluation of one node.
#[derive(Clone, Debug)]
pub struct NodeResult<V> {
    /// What the outputs were computed from; see [`compute_signatures`].
    pub signature: String,
    /// The node's values, by output port id (empty after a failure).
    pub outputs: NodeOutputs<V>,
    /// Why the node failed, when it did.
    pub error: Option<String>,
    /// How long the node took to run.
    pub duration: Duration,
}

impl<V> NodeResult<V> {
    /// The value of one output port.
    pub fn output(&self, port: &str) -> Option<&V> {
        self.outputs.get(port)
    }
}

/// Called after each node that actually ran (not cache hits), with its id.
pub type NodeCallback<'a, V> = dyn FnMut(&str, &NodeResult<V>) + 'a;

/// How an evaluation runs.
pub struct EvaluateOptions<'a, V> {
    /// Evaluate only what these nodes need (default: every node).
    pub targets: Option<&'a [String]>,
    /// Checked between nodes (and by long-running nodes); returning true stops the evaluation. Usually
    /// [`CancelWatch::is_cancelled`].
    pub is_cancelled: &'a dyn Fn() -> bool,
    /// Called after each node runs, in order, so an editor can update before the whole graph is done.
    pub on_node_evaluated: Option<&'a mut NodeCallback<'a, V>>,
}

impl<V> Default for EvaluateOptions<'_, V> {
    fn default() -> Self {
        EvaluateOptions {
            targets: None,
            is_cancelled: &|| false,
            on_node_evaluated: None,
        }
    }
}

/// What an evaluation did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EvaluationReport {
    /// Whether the evaluation stopped early because it was cancelled.
    pub cancelled: bool,
    /// Nodes that ran this time, in order.
    pub evaluated: Vec<String>,
    /// How long the whole evaluation took.
    pub duration: Duration,
}

impl EvaluationReport {
    /// The report of an evaluation cancelled before any node ran.
    pub fn cancelled() -> Self {
        EvaluationReport {
            cancelled: true,
            ..Default::default()
        }
    }
}

/// One node to run, with everything resolved.
pub struct NodeRun<'a, T, V> {
    /// The node being run.
    pub node: &'a GraphNode,
    /// The node's type.
    pub definition: &'a NodeDefinition<T>,
    /// The node's label, or its type's title.
    pub label: String,
    /// The node's parameters, coerced, with defaults filled in.
    pub params: ParamValues,
    /// What's wired into each connected input, by port id. Required inputs are always here.
    pub inputs: HashMap<String, V>,
    /// Whether the evaluation was cancelled; long nodes check it between steps.
    pub is_cancelled: &'a dyn Fn() -> bool,
}

impl<T, V> NodeRun<'_, T, V> {
    /// The node's own random seed (0 for a node without one).
    pub fn seed(&self) -> u32 {
        self.definition
            .params
            .iter()
            .find(|spec| matches!(spec.kind, ParamKind::Seed { .. }))
            .and_then(|spec| self.params.get(&spec.id))
            .and_then(|value| value.as_number())
            .map_or(0, |seed| seed as u32)
    }
}

/// Runs a tool's nodes.
pub trait NodeRunner<T> {
    /// What a wire carries; cloned along wires, so a handle rather than the data itself.
    type Value: Clone;

    /// Compute one node's outputs, by port id.
    fn run(&mut self, run: NodeRun<'_, T, Self::Value>) -> Result<NodeOutputs<Self::Value>, NodeError>;
}

/// Results by node, and the loop that brings them up to date.
///
/// With caching, each node's outputs are kept under a signature of its type, parameters, wiring, upstream and the
/// host's context, so a parameter change re-runs only that node and what depends on it. Without it, intermediate
/// outputs are dropped as soon as nothing downstream needs them and only the targets survive (large exports).
#[derive(Debug)]
pub struct GraphEvaluator<V> {
    cache: bool,
    results: HashMap<String, NodeResult<V>>,
    /// The first output port of each node in the last graph.
    primary_outputs: HashMap<String, PortSpec>,
}

impl<V: Clone> GraphEvaluator<V> {
    /// `cache`: keep every node's outputs between evaluations (interactive editing).
    pub fn new(cache: bool) -> Self {
        GraphEvaluator {
            cache,
            results: HashMap::new(),
            primary_outputs: HashMap::new(),
        }
    }

    /// The last result for a node, if it has been evaluated.
    pub fn result(&self, node_id: &str) -> Option<&NodeResult<V>> {
        self.results.get(node_id)
    }

    /// One output of a node (its first when `port` is `None`), or `None` when the node hasn't produced it.
    pub fn value(&self, node_id: &str, port: Option<&str>) -> Option<&V> {
        let result = self.results.get(node_id).filter(|result| result.error.is_none())?;
        match port {
            Some(port) => result.output(port),
            None => result.output(&self.primary_output(node_id)?.id),
        }
    }

    /// The first output port of a node in the last graph evaluated.
    pub fn primary_output(&self, node_id: &str) -> Option<&PortSpec> {
        self.primary_outputs.get(node_id)
    }

    /// Drop every result.
    pub fn clear(&mut self) {
        self.results.clear();
    }

    /// Bring the results up to date with `graph`. `context` is the state every node depends on, as
    /// [`compute_signatures`] takes it. Node errors don't fail the evaluation; they're recorded on the nodes.
    pub fn evaluate<T, R: NodeRunner<T, Value = V>>(
        &mut self,
        graph: &Graph,
        registry: &NodeRegistry<T>,
        context: &str,
        mut options: EvaluateOptions<'_, V>,
        runner: &mut R,
    ) -> EvaluationReport {
        let started = Instant::now();
        let mut report = EvaluationReport::default();
        let signatures = compute_signatures(graph, registry, context);
        let order: Vec<String> = match options.targets {
            Some(targets) => graph.topological_order_for(targets),
            None => graph.topological_order(),
        }
        .into_iter()
        .map(|node| node.id.clone())
        .collect();

        // Drop results for nodes that no longer exist.
        self.results.retain(|id, _| graph.node(id).is_some());
        self.primary_outputs = graph
            .nodes
            .iter()
            .filter_map(|node| {
                let port = registry.get(&node.node_type)?.outputs.first()?;
                Some((node.id.clone(), port.clone()))
            })
            .collect();

        // Without caching, count how many evaluated consumers still need each node, so its outputs go as soon as the
        // last one has run.
        let targets: HashSet<&String> = options.targets.unwrap_or(&order).iter().collect();
        let mut pending_consumers = count_consumers(graph, &order);

        for node_id in &order {
            if (options.is_cancelled)() {
                report.cancelled = true;
                break;
            }
            let (Some(signature), Some(node)) = (signatures.get(node_id), graph.node(node_id)) else { continue };
            if self.results.get(node_id).is_some_and(|cached| cached.signature == *signature) {
                continue;
            }
            // The outgoing outputs go first, so the node can reuse their memory.
            self.results.remove(node_id);

            let node_started = Instant::now();
            let (outputs, error) = match self.run_node(graph, registry, node, options.is_cancelled, runner) {
                Ok(outputs) => (outputs, None),
                Err(NodeError::Message(message)) => (NodeOutputs::new(), Some(message)),
                Err(NodeError::Cancelled) => {
                    report.cancelled = true;
                    break;
                }
            };
            let result = NodeResult {
                signature: signature.clone(),
                outputs,
                error,
                duration: node_started.elapsed(),
            };
            if let Some(callback) = options.on_node_evaluated.as_deref_mut() {
                callback(node_id, &result);
            }
            self.results.insert(node_id.clone(), result);
            report.evaluated.push(node_id.clone());

            if !self.cache {
                self.release_finished_inputs(graph, node_id, &mut pending_consumers, &targets);
            }
        }

        if !self.cache {
            self.results.retain(|id, _| targets.contains(id));
        }
        report.duration = started.elapsed();
        report
    }

    /// Gather a node's inputs and run it; a missing or failed upstream stops it before it runs.
    fn run_node<T, R: NodeRunner<T, Value = V>>(
        &self,
        graph: &Graph,
        registry: &NodeRegistry<T>,
        node: &GraphNode,
        is_cancelled: &dyn Fn() -> bool,
        runner: &mut R,
    ) -> Result<NodeOutputs<V>, NodeError> {
        let Some(definition) = registry.get(&node.node_type) else {
            return Err(NodeError::Message(format!("Unknown node type \"{}\".", node.node_type)));
        };
        let mut inputs = HashMap::new();
        for port in &definition.inputs {
            let Some(edge) = graph.input_edge(&node.id, &port.id) else {
                if port.optional {
                    continue;
                }
                return Err(missing_input(&port.title));
            };
            let Some(value) = self.value(&edge.from.node, Some(&edge.from.port)) else {
                return Err(NodeError::Message(format!("The node feeding {} has an error.", port.title)));
            };
            inputs.insert(port.id.clone(), value.clone());
        }
        runner.run(NodeRun {
            node,
            definition,
            label: node_title(node, registry),
            params: resolve_params(&definition.params, &node.params),
            inputs,
            is_cancelled,
        })
    }

    fn release_finished_inputs(
        &mut self,
        graph: &Graph,
        node_id: &str,
        pending_consumers: &mut HashMap<String, usize>,
        targets: &HashSet<&String>,
    ) {
        for edge in graph.edges.iter().filter(|edge| edge.to.node == node_id) {
            let remaining = pending_consumers.entry(edge.from.node.clone()).or_insert(0);
            *remaining = remaining.saturating_sub(1);
            if *remaining == 0 && !targets.contains(&edge.from.node) {
                self.results.remove(&edge.from.node);
            }
        }
    }
}

/// What a node says when nothing is wired into an input it needs.
pub fn missing_input(port_title: &str) -> NodeError {
    NodeError::Message(format!("Connect something to {port_title}."))
}

/// What to call a node: its label, or its type's title.
pub fn node_title<T>(node: &GraphNode, registry: &NodeRegistry<T>) -> String {
    node.label.clone().unwrap_or_else(|| {
        registry.get(&node.node_type).map_or_else(|| node.node_type.clone(), |definition| definition.title.clone())
    })
}

/// Combine the document seed and a node's seed into one well-mixed u32, so seeds 1 and 2 don't produce correlated
/// noise. The bits are fixed: a change would rebuild every saved document differently.
pub fn mix_seeds(document_seed: u32, node_seed: u32) -> u32 {
    let mut hash = (document_seed ^ 0x9e37_79b9).wrapping_mul(0x85eb_ca6b);
    hash = (hash ^ (hash >> 13) ^ node_seed).wrapping_mul(0xc2b2_ae35);
    hash ^= hash >> 16;
    hash = (hash ^ node_seed.wrapping_mul(0x27d4_eb2f)).wrapping_mul(0x1656_67b1);
    hash ^= hash >> 15;
    hash
}

/// Cancels evaluations from another thread. Each evaluation gets a [`CancelWatch`]; starting the next one cancels the
/// ones before it.
#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicU64>);

impl CancelToken {
    /// Cancel everything started so far, and return a watch for what comes next.
    pub fn restart(&self) -> CancelWatch {
        let generation = self.0.fetch_add(1, Ordering::SeqCst) + 1;
        CancelWatch {
            current: Arc::clone(&self.0),
            generation,
        }
    }

    /// A watch for work that goes along with what's already started.
    pub fn watch(&self) -> CancelWatch {
        CancelWatch {
            current: Arc::clone(&self.0),
            generation: self.0.load(Ordering::SeqCst),
        }
    }

    /// Cancel everything started so far.
    pub fn cancel(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// Whether one evaluation has been superseded. See [`CancelToken`].
#[derive(Clone, Debug)]
pub struct CancelWatch {
    current: Arc<AtomicU64>,
    generation: u64,
}

impl CancelWatch {
    /// Whether a newer evaluation started or this one was cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.current.load(Ordering::SeqCst) != self.generation
    }
}

fn count_consumers(graph: &Graph, evaluated: &[String]) -> HashMap<String, usize> {
    let included: HashSet<&String> = evaluated.iter().collect();
    let mut counts = HashMap::new();
    for edge in &graph.edges {
        if included.contains(&edge.from.node) && included.contains(&edge.to.node) {
            *counts.entry(edge.from.node.clone()).or_insert(0) += 1;
        }
    }
    counts
}

#[cfg(test)]
#[path = "evaluate.test.rs"]
mod tests;
