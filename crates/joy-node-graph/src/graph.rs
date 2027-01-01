// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use crate::params::{
    ParamValue,
    ParamValues,
    coerce_param,
    resolve_params,
};
use crate::registry::{
    NodeDefinition,
    NodeRegistry,
};
use indexmap::{
    IndexMap,
    IndexSet,
};
use serde::{
    Deserialize,
    Serialize,
};
use std::collections::{
    HashMap,
    HashSet,
};

/// A canvas position in graph units (pixels at zoom 1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GraphPosition {
    /// Canvas units to the right.
    pub x: f64,
    /// Canvas units down.
    pub y: f64,
}

impl GraphPosition {
    /// A position on the canvas.
    pub const fn new(x: f64, y: f64) -> Self {
        GraphPosition {
            x,
            y,
        }
    }
}

impl From<(f64, f64)> for GraphPosition {
    fn from((x, y): (f64, f64)) -> Self {
        GraphPosition {
            x,
            y,
        }
    }
}

/// One node in a graph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GraphNode {
    /// `n1`, `n2`… unique within the graph.
    pub id: String,
    /// The [`NodeDefinition::id`] this node instantiates.
    #[serde(rename = "type")]
    pub node_type: String,
    /// The top-left corner of the node on the canvas.
    pub position: GraphPosition,
    /// Every parameter of a known type, resolved; a type this build doesn't know keeps whatever its file stored.
    pub params: ParamValues,
    /// A user label shown instead of the type's title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// A node's port.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PortRef {
    /// The node's id.
    pub node: String,
    /// The port's id on that node.
    pub port: String,
}

impl PortRef {
    /// The port `port` of the node `node`.
    pub fn new(node: impl Into<String>, port: impl Into<String>) -> Self {
        PortRef {
            node: node.into(),
            port: port.into(),
        }
    }
}

/// A wire from an output to an input.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GraphEdge {
    /// The output port the wire leaves.
    pub from: PortRef,
    /// The input port it enters.
    pub to: PortRef,
}

/// Why a connection is refused; editors show it next to the dragged wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum ConnectError {
    /// One of the nodes isn't in the graph, or its type isn't registered.
    #[error("a node is missing")]
    UnknownNode,
    /// One of the nodes doesn't have that port.
    #[error("a port is missing")]
    UnknownPort,
    /// The input doesn't accept the output's type.
    #[error("the ports carry different kinds of value")]
    TypeMismatch,
    /// The wire would close a loop.
    #[error("it would make a loop")]
    Cycle,
    /// Both ends are on the same node.
    #[error("it connects a node to itself")]
    SelfConnection,
}

impl ConnectError {
    /// The error's stable id (`"type-mismatch"`).
    pub fn as_str(self) -> &'static str {
        match self {
            ConnectError::UnknownNode => "unknown-node",
            ConnectError::UnknownPort => "unknown-port",
            ConnectError::TypeMismatch => "type-mismatch",
            ConnectError::Cycle => "cycle",
            ConnectError::SelfConnection => "self",
        }
    }
}

/// A node graph as a plain value: it serializes, clones and compares without help. The fields are public for reading;
/// the methods are the sanctioned way to change them, since each keeps the invariants (unique ids, one wire per input,
/// no cycles).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    /// The nodes, in the order they were added.
    pub nodes: Vec<GraphNode>,
    /// The wires.
    pub edges: Vec<GraphEdge>,
    /// The number in the next node id (`n<next>`). It only ever grows, so ids are never reused within a document.
    pub next: u64,
}

impl Default for Graph {
    fn default() -> Self {
        Graph::new()
    }
}

impl Graph {
    /// An empty graph.
    pub fn new() -> Self {
        Graph {
            nodes: Vec::new(),
            edges: Vec::new(),
            next: 1,
        }
    }

    /// The node with this id.
    pub fn node(&self, id: &str) -> Option<&GraphNode> {
        self.nodes.iter().find(|node| node.id == id)
    }

    /// The node with this id, to change in place.
    pub fn node_mut(&mut self, id: &str) -> Option<&mut GraphNode> {
        self.nodes.iter_mut().find(|node| node.id == id)
    }

    /// Adds a node of `definition`'s type with default parameters. Returns the new node's id.
    pub fn add_node<T>(&mut self, definition: &NodeDefinition<T>, position: impl Into<GraphPosition>) -> String {
        self.add_node_with(definition, position, &ParamValues::new())
    }

    /// Adds a node with default parameters overridden by `params` (coerced). Returns the new node's id.
    pub fn add_node_with<T>(
        &mut self,
        definition: &NodeDefinition<T>,
        position: impl Into<GraphPosition>,
        params: &ParamValues,
    ) -> String {
        let id = format!("n{}", self.next);
        self.next += 1;
        self.nodes.push(GraphNode {
            id: id.clone(),
            node_type: definition.id.clone(),
            position: position.into(),
            params: resolve_params(&definition.params, params),
            label: None,
        });
        id
    }

    /// Removes nodes and every wire touching them.
    pub fn remove_nodes<S: AsRef<str>>(&mut self, ids: impl IntoIterator<Item = S>) {
        let doomed: HashSet<String> = ids.into_iter().map(|id| id.as_ref().to_owned()).collect();
        self.nodes.retain(|node| !doomed.contains(&node.id));
        self.edges.retain(|edge| !doomed.contains(&edge.from.node) && !doomed.contains(&edge.to.node));
    }

    /// The wire feeding a node's input, if any.
    pub fn input_edge(&self, node: &str, port: &str) -> Option<&GraphEdge> {
        self.edges.iter().find(|edge| edge.to.node == node && edge.to.port == port)
    }

    /// Whether `from` (an output) may connect to `to` (an input), without changing the graph.
    pub fn check_connection<T>(
        &self,
        registry: &NodeRegistry<T>,
        from: &PortRef,
        to: &PortRef,
    ) -> Result<(), ConnectError> {
        let (Some(from_node), Some(to_node)) = (self.node(&from.node), self.node(&to.node)) else {
            return Err(ConnectError::UnknownNode);
        };
        if from_node.id == to_node.id {
            return Err(ConnectError::SelfConnection);
        }

        let output = registry.get(&from_node.node_type).and_then(|definition| definition.output(&from.port));
        let input = registry.get(&to_node.node_type).and_then(|definition| definition.input(&to.port));
        let (Some(output), Some(input)) = (output, input) else {
            return Err(ConnectError::UnknownPort);
        };
        if !registry.can_connect(&output.port_type, &input.port_type) {
            return Err(ConnectError::TypeMismatch);
        }

        // The new wire closes a loop if the source already depends on the target.
        if self.depends_on(&from_node.id, &to_node.id) {
            return Err(ConnectError::Cycle);
        }
        Ok(())
    }

    /// Connects an output to an input, replacing whatever fed that input before. The graph is unchanged when the
    /// connection is refused.
    pub fn connect<T>(&mut self, registry: &NodeRegistry<T>, from: PortRef, to: PortRef) -> Result<(), ConnectError> {
        self.check_connection(registry, &from, &to)?;
        self.disconnect(&to.node, &to.port);
        self.edges.push(GraphEdge {
            from,
            to,
        });
        Ok(())
    }

    /// Removes the wire feeding a node's input. Returns whether there was one.
    pub fn disconnect(&mut self, node: &str, port: &str) -> bool {
        let before = self.edges.len();
        self.edges.retain(|edge| !(edge.to.node == node && edge.to.port == port));
        self.edges.len() != before
    }

    /// Stores a parameter value on a node, coerced against its spec. Returns whether the stored value changed (false
    /// for an unknown node, node type or parameter, too).
    pub fn set_node_param<T>(
        &mut self,
        registry: &NodeRegistry<T>,
        node: &str,
        param: &str,
        value: impl Into<ParamValue>,
    ) -> bool {
        let Some(node) = self.nodes.iter_mut().find(|candidate| candidate.id == node) else { return false };
        let Some(spec) = registry.get(&node.node_type).and_then(|definition| definition.param(param)) else {
            return false;
        };
        let coerced = coerce_param(spec, Some(&value.into()));
        if node.params.get(param) == Some(&coerced) {
            return false;
        }
        node.params.insert(param.to_owned(), coerced);
        true
    }

    /// Copies nodes (with their parameters and labels), moved by `offset`, and the wires between them. With
    /// `keep_inputs`, wires from outside the set into it are copied too, so a duplicate stays plugged into the same
    /// sources. Returns each original id with its copy's, in document order.
    pub fn duplicate_nodes<S: AsRef<str>>(
        &mut self,
        ids: impl IntoIterator<Item = S>,
        offset: impl Into<GraphPosition>,
        keep_inputs: bool,
    ) -> IndexMap<String, String> {
        let wanted: HashSet<String> = ids.into_iter().map(|id| id.as_ref().to_owned()).collect();
        let offset = offset.into();
        let originals: Vec<GraphNode> = self.nodes.iter().filter(|node| wanted.contains(&node.id)).cloned().collect();
        let mut mapping = IndexMap::new();
        for original in originals {
            let id = format!("n{}", self.next);
            self.next += 1;
            let position = GraphPosition::new(original.position.x + offset.x, original.position.y + offset.y);
            self.nodes.push(GraphNode {
                id: id.clone(),
                position,
                ..original.clone()
            });
            mapping.insert(original.id, id);
        }

        let mut new_edges = Vec::new();
        for edge in &self.edges {
            let Some(to_copy) = mapping.get(&edge.to.node) else { continue };
            let to = PortRef::new(to_copy, &edge.to.port);
            if let Some(from_copy) = mapping.get(&edge.from.node) {
                new_edges.push(GraphEdge {
                    from: PortRef::new(from_copy, &edge.from.port),
                    to,
                });
            } else if keep_inputs {
                new_edges.push(GraphEdge {
                    from: edge.from.clone(),
                    to,
                });
            }
        }
        self.edges.extend(new_edges);
        mapping
    }

    /// Every node the given nodes depend on, including the nodes themselves.
    pub fn upstream<S: AsRef<str>>(&self, ids: impl IntoIterator<Item = S>) -> IndexSet<String> {
        let ids: Vec<S> = ids.into_iter().collect();
        let found = self.walk(ids.iter().map(AsRef::as_ref).collect(), Direction::Upstream);
        found.into_iter().map(str::to_owned).collect()
    }

    /// Every node that depends on the given node, including the node itself.
    pub fn downstream(&self, id: &str) -> IndexSet<String> {
        self.walk(vec![id], Direction::Downstream).into_iter().map(str::to_owned).collect()
    }

    /// Nodes in dependency order (sources first). Ties keep document order, so evaluation order is stable across runs.
    /// Nodes caught in a cycle are left out.
    pub fn topological_order(&self) -> Vec<&GraphNode> {
        let wanted: IndexSet<&str> = self.nodes.iter().map(|node| node.id.as_str()).collect();
        self.order(&wanted)
    }

    /// [`Graph::topological_order`] limited to what `targets` need.
    pub fn topological_order_for<S: AsRef<str>>(&self, targets: impl IntoIterator<Item = S>) -> Vec<&GraphNode> {
        let targets: Vec<S> = targets.into_iter().collect();
        let wanted = self.walk(targets.iter().map(AsRef::as_ref).collect(), Direction::Upstream);
        self.order(&wanted)
    }

    /// Whether `node` is `other` or reads from it, directly or further up.
    pub(crate) fn depends_on(&self, node: &str, other: &str) -> bool {
        self.walk(vec![node], Direction::Upstream).contains(other)
    }

    // Depth-first along the wires, keeping the order nodes are first reached in (as the retired TypeScript's Set did),
    // so evaluation order and signatures stay what they were.
    fn walk<'a>(&'a self, mut pending: Vec<&'a str>, direction: Direction) -> IndexSet<&'a str> {
        let mut found = IndexSet::new();
        while let Some(id) = pending.pop() {
            if !found.insert(id) {
                continue;
            }
            for edge in &self.edges {
                let (near, far) = match direction {
                    Direction::Upstream => (&edge.to.node, &edge.from.node),
                    Direction::Downstream => (&edge.from.node, &edge.to.node),
                };
                if near == id {
                    pending.push(far);
                }
            }
        }
        found
    }

    // Kahn's algorithm, repeatedly scanning in document order for ready nodes.
    fn order(&self, wanted: &IndexSet<&str>) -> Vec<&GraphNode> {
        let nodes: Vec<&GraphNode> = self.nodes.iter().filter(|node| wanted.contains(node.id.as_str())).collect();
        let mut remaining: HashMap<&str, usize> = nodes.iter().map(|node| (node.id.as_str(), 0)).collect();
        for edge in &self.edges {
            if wanted.contains(edge.from.node.as_str())
                && let Some(count) = remaining.get_mut(edge.to.node.as_str())
            {
                *count += 1;
            }
        }

        let mut ordered = Vec::with_capacity(nodes.len());
        let mut placed = HashSet::new();
        let mut progressed = true;
        while progressed {
            progressed = false;
            for node in &nodes {
                if placed.contains(node.id.as_str()) || remaining[node.id.as_str()] != 0 {
                    continue;
                }
                placed.insert(node.id.as_str());
                ordered.push(*node);
                progressed = true;
                for edge in &self.edges {
                    if edge.from.node == node.id
                        && let Some(count) = remaining.get_mut(edge.to.node.as_str())
                    {
                        *count -= 1;
                    }
                }
            }
        }
        ordered
    }
}

#[derive(Clone, Copy)]
enum Direction {
    Upstream,
    Downstream,
}
