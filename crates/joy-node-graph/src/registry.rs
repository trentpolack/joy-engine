// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use crate::params::ParamSpec;
use indexmap::IndexMap;
use serde::{
    Deserialize,
    Serialize,
};
use std::collections::{
    HashMap,
    HashSet,
};

/// A kind of value that travels along wires. Hosts declare their own ids (`"height"`, `"material"`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PortTypeInfo {
    /// The id ports name the type by.
    pub id: String,
    /// The name interfaces show.
    pub title: String,
    /// `0xRRGGBB` for ports and wires of this type.
    pub color: u32,
}

impl PortTypeInfo {
    /// The port type `id`, drawn in `color` (`0xRRGGBB`).
    pub fn new(id: impl Into<String>, title: impl Into<String>, color: u32) -> Self {
        PortTypeInfo {
            id: id.into(),
            title: title.into(),
            color,
        }
    }

    /// The wire color as `[r, g, b]` bytes.
    pub fn rgb(&self) -> [u8; 3] {
        let [_, r, g, b] = self.color.to_be_bytes();
        [r, g, b]
    }
}

/// One input or output of a node type.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PortSpec {
    /// The id wires and evaluation code name the port by.
    pub id: String,
    /// The label beside the port.
    pub title: String,
    /// A registered [`PortTypeInfo::id`].
    #[serde(rename = "type")]
    pub port_type: String,
    /// Inputs: the node evaluates without this input connected. Outputs: the node may leave this output unwritten (an
    /// unconnected pass-through).
    #[serde(default, skip_serializing_if = "is_false")]
    pub optional: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl PortSpec {
    /// A port called `id`, carrying values of `port_type`.
    pub fn new(id: impl Into<String>, title: impl Into<String>, port_type: impl Into<String>) -> Self {
        PortSpec {
            id: id.into(),
            title: title.into(),
            port_type: port_type.into(),
            optional: false,
        }
    }

    /// Let the node run without this input connected.
    pub fn optional(mut self) -> Self {
        self.optional = true;
        self
    }
}

/// Everything the graph core knows about a node type, plus `host`: what the host attaches for itself (its kernels and
/// evaluate function, say). The core never looks at `host`.
///
/// ```
/// use joy_node_graph::{NodeDefinition, PortSpec, param};
///
/// struct Kernel(&'static str);
///
/// let noise = NodeDefinition::new("terrain.noise", "Noise", "Generate", Kernel("noise.wgsl"))
///     .description("Fractal gradient noise.")
///     .keywords(["perlin", "fbm"])
///     .outputs([PortSpec::new("out", "Out", "height")])
///     .params([param::float("scale", 0.002, 4.0, 0.35).logarithmic(), param::seed()]);
/// assert_eq!(noise.host.0, "noise.wgsl");
/// ```
#[derive(Clone, Debug)]
pub struct NodeDefinition<T = ()> {
    /// Stable and namespaced, since documents store it: `"terrain.noise"`.
    pub id: String,
    /// The name interfaces show.
    pub title: String,
    /// Groups types in the library ("Generate", "Adjust").
    pub category: String,
    /// A sentence on what the node does.
    pub description: String,
    /// Input ports, from the top.
    pub inputs: Vec<PortSpec>,
    /// Output ports, from the top; the first one is previewed.
    pub outputs: Vec<PortSpec>,
    /// Parameters, in inspector order.
    pub params: Vec<ParamSpec>,
    /// Extra words the library search should match ("fbm", "perlin").
    pub keywords: Vec<String>,
    /// At most one node of this type per graph (an output, for example).
    pub unique: bool,
    /// What the host keeps for this type (programs, an evaluate function).
    pub host: T,
}

impl<T> NodeDefinition<T> {
    /// A node type with no ports or parameters; the methods below fill it in.
    pub fn new(id: impl Into<String>, title: impl Into<String>, category: impl Into<String>, host: T) -> Self {
        NodeDefinition {
            id: id.into(),
            title: title.into(),
            category: category.into(),
            description: String::new(),
            inputs: Vec::new(),
            outputs: Vec::new(),
            params: Vec::new(),
            keywords: Vec::new(),
            unique: false,
            host,
        }
    }

    /// Say what the node does.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    /// Set the input ports.
    pub fn inputs(mut self, inputs: impl IntoIterator<Item = PortSpec>) -> Self {
        self.inputs = inputs.into_iter().collect();
        self
    }

    /// Set the output ports.
    pub fn outputs(mut self, outputs: impl IntoIterator<Item = PortSpec>) -> Self {
        self.outputs = outputs.into_iter().collect();
        self
    }

    /// Set the parameters.
    pub fn params(mut self, params: impl IntoIterator<Item = ParamSpec>) -> Self {
        self.params = params.into_iter().collect();
        self
    }

    /// Add words the node library's search finds the type by.
    pub fn keywords<K: Into<String>>(mut self, keywords: impl IntoIterator<Item = K>) -> Self {
        self.keywords = keywords.into_iter().map(Into::into).collect();
        self
    }

    /// Allows at most one node of this type per graph.
    pub fn unique(mut self) -> Self {
        self.unique = true;
        self
    }

    /// The input port with this id.
    pub fn input(&self, id: &str) -> Option<&PortSpec> {
        self.inputs.iter().find(|port| port.id == id)
    }

    /// The output port with this id.
    pub fn output(&self, id: &str) -> Option<&PortSpec> {
        self.outputs.iter().find(|port| port.id == id)
    }

    /// The parameter with this id.
    pub fn param(&self, id: &str) -> Option<&ParamSpec> {
        self.params.iter().find(|spec| spec.id == id)
    }
}

/// Why a node type couldn't be registered. Each is a mistake in a node table, so hosts usually `expect` registration to
/// succeed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RegistryError {
    /// The node type is registered already; carries its id.
    #[error("Node type \"{0}\" is already registered.")]
    DuplicateNodeType(String),
    #[error("Node type \"{node_type}\" uses unknown port type \"{port_type}\".")]
    /// A port names a type that isn't registered.
    UnknownPortType {
        /// The node type with the port.
        node_type: String,
        /// The missing port type's id.
        port_type: String,
    },
    /// `what` is `input`, `output` or `parameter`.
    #[error("Node type \"{node_type}\" declares {what} \"{id}\" twice.")]
    /// Two ports or parameters of one node type share an id.
    DuplicateId {
        /// The node type.
        node_type: String,
        /// What is duplicated: an input, output, or parameter.
        what: &'static str,
        /// The id both have.
        id: String,
    },
}

/// Node types, port types and the conversions allowed between port types. One registry per host; it holds definitions
/// only, never graph state.
#[derive(Clone, Debug)]
pub struct NodeRegistry<T = ()> {
    definitions: IndexMap<String, NodeDefinition<T>>,
    port_types: IndexMap<String, PortTypeInfo>,
    /// From type → the types it may feed besides itself.
    conversions: HashMap<String, HashSet<String>>,
    categories: Vec<String>,
}

impl<T> Default for NodeRegistry<T> {
    fn default() -> Self {
        NodeRegistry {
            definitions: IndexMap::new(),
            port_types: IndexMap::new(),
            conversions: HashMap::new(),
            categories: Vec::new(),
        }
    }
}

impl<T> NodeRegistry<T> {
    /// A registry without port types or node types.
    pub fn new() -> Self {
        Self::default()
    }

    /// Declares a port type. Port types must be declared before node types use them.
    pub fn register_port_type(&mut self, info: PortTypeInfo) {
        self.port_types.insert(info.id.clone(), info);
    }

    /// Allows an output of type `from` to feed an input of type `to`. The host converts the value when it evaluates the
    /// connection.
    pub fn register_conversion(&mut self, from: &str, to: &str) {
        self.conversions.entry(from.to_owned()).or_default().insert(to.to_owned());
    }

    /// Adds a node type. Fails on a duplicate id, an unknown port type, or a port or parameter id declared twice.
    pub fn register(&mut self, definition: NodeDefinition<T>) -> Result<(), RegistryError> {
        if self.definitions.contains_key(&definition.id) {
            return Err(RegistryError::DuplicateNodeType(definition.id));
        }
        if let Some(port) = definition
            .inputs
            .iter()
            .chain(&definition.outputs)
            .find(|port| !self.port_types.contains_key(&port.port_type))
        {
            return Err(RegistryError::UnknownPortType {
                node_type: definition.id.clone(),
                port_type: port.port_type.clone(),
            });
        }
        unique_ids(&definition.id, "input", definition.inputs.iter().map(|port| &port.id))?;
        unique_ids(&definition.id, "output", definition.outputs.iter().map(|port| &port.id))?;
        unique_ids(&definition.id, "parameter", definition.params.iter().map(|spec| &spec.id))?;

        if !self.categories.contains(&definition.category) {
            self.categories.push(definition.category.clone());
        }
        self.definitions.insert(definition.id.clone(), definition);
        Ok(())
    }

    /// The node type with this id.
    pub fn get(&self, id: &str) -> Option<&NodeDefinition<T>> {
        self.definitions.get(id)
    }

    /// Whether the node type is registered.
    pub fn has(&self, id: &str) -> bool {
        self.definitions.contains_key(id)
    }

    /// Every node type, in registration order.
    pub fn all(&self) -> impl ExactSizeIterator<Item = &NodeDefinition<T>> {
        self.definitions.values()
    }

    /// Categories in the order their first node type was registered.
    pub fn categories(&self) -> &[String] {
        &self.categories
    }

    /// The port type with this id.
    pub fn port_type(&self, id: &str) -> Option<&PortTypeInfo> {
        self.port_types.get(id)
    }

    /// Whether an output of type `from` may feed an input of type `to`.
    pub fn can_connect(&self, from: &str, to: &str) -> bool {
        from == to || self.conversions.get(from).is_some_and(|targets| targets.contains(to))
    }

    /// Node types whose title, id, category or keywords contain every word of `query` (case-insensitive), in
    /// registration order. An empty query returns everything.
    pub fn search(&self, query: &str) -> Vec<&NodeDefinition<T>> {
        let query = query.to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        self.all()
            .filter(|definition| {
                let mut haystack =
                    vec![definition.title.as_str(), definition.id.as_str(), definition.category.as_str()];
                haystack.extend(definition.keywords.iter().map(String::as_str));
                let haystack = haystack.join(" ").to_lowercase();
                words.iter().all(|word| haystack.contains(word))
            })
            .collect()
    }
}

fn unique_ids<'a>(
    node_type: &str,
    what: &'static str,
    ids: impl Iterator<Item = &'a String>,
) -> Result<(), RegistryError> {
    let mut seen = HashSet::new();
    for id in ids {
        if !seen.insert(id) {
            return Err(RegistryError::DuplicateId {
                node_type: node_type.to_owned(),
                what,
                id: id.clone(),
            });
        }
    }
    Ok(())
}
