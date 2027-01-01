// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use crate::graph::{
    Graph,
    GraphEdge,
    GraphNode,
    GraphPosition,
    PortRef,
};
use crate::json;
use crate::params::{
    ParamValue,
    ParamValues,
    resolve_params,
};
use crate::registry::NodeRegistry;
use serde::{
    Deserialize,
    Serialize,
};
use serde_json::{
    Map,
    Value,
};
use std::collections::{
    BTreeMap,
    HashSet,
};

/// A binary blob stored inside a document (an imported heightmap, say), as base64 (see [`crate::io::bytes_to_base64`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphAsset {
    /// The file name it was imported from.
    pub name: String,
    /// Its media type, such as `image/png`.
    pub mime: String,
    /// The bytes, as base64.
    pub data: String,
}

/// A host's document format: the name stored in `format`, the version this build writes, and how to upgrade older
/// documents.
///
/// ```
/// use joy_node_graph::GraphFormat;
///
/// const TERRAIN_FILE: GraphFormat = GraphFormat { name: "terrain-tool", version: 1, migrate: None };
/// ```
#[derive(Clone, Copy, Debug)]
pub struct GraphFormat {
    /// The `format` value documents carry.
    pub name: &'static str,
    /// The newest version this build reads, and the one it writes.
    pub version: u32,
    /// Upgrades a document of an older version before it is read.
    pub migrate: Option<Migrate>,
}

/// Upgrades an older document's raw JSON in place before it's read. Gets the version the document says it is (0 when it
/// doesn't).
pub type Migrate = fn(&mut Map<String, Value>, u32);

/// Host settings stored beside the graph (a terrain's world frame, a material's resolution), written with `Serialize`.
pub trait GraphSettings: Serialize + Sized {
    /// Valid settings from whatever a document stored: possibly missing (`Value::Null`), partial or out of range. Never
    /// fails.
    fn read(raw: &Value) -> Self;
}

/// Settings kept exactly as the document stored them.
impl GraphSettings for Value {
    fn read(raw: &Value) -> Self {
        raw.clone()
    }
}

/// The document wrapper: the host's format name and version, free-form metadata (`name`, `description`), host settings,
/// the graph and any embedded assets by id.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GraphFile<S> {
    /// The document format's name.
    pub format: String,
    /// The document format's version.
    pub version: u32,
    /// Free-form strings about the document (`name`, `description`).
    pub metadata: BTreeMap<String, String>,
    /// The tool's own settings.
    pub settings: S,
    /// The nodes and wires.
    pub graph: Graph,
    /// Embedded files, by id.
    pub assets: BTreeMap<String, GraphAsset>,
}

impl<S> GraphFile<S> {
    /// A document of `format` holding `graph`, with no metadata or assets.
    pub fn new(format: &GraphFormat, settings: S, graph: Graph) -> Self {
        GraphFile {
            format: format.name.to_owned(),
            version: format.version,
            metadata: BTreeMap::new(),
            settings,
            graph,
            assets: BTreeMap::new(),
        }
    }
}

/// Kinds of problems found while repairing a graph file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IssueKind {
    /// A node type this build doesn't know; the node is kept with its parameters as stored.
    UnknownType,
    /// A wire to a node or port that doesn't exist, dropped.
    DanglingEdge,
    /// A wire between incompatible port types, dropped.
    InvalidEdge,
    /// A second wire into one input, dropped.
    DuplicateInput,
    /// A wire that closes a loop, dropped.
    Cycle,
    /// A node with an id another node already has, dropped.
    DuplicateNode,
    /// A stored value outside its parameter's range or of the wrong type, replaced with a valid one.
    ParamCoerced,
    /// Not reported by the repair; hosts use it for their own checks (an output that isn't wired, say).
    MissingInput,
}

impl IssueKind {
    /// The kind's stable id (`"param-coerced"`).
    pub fn as_str(self) -> &'static str {
        match self {
            IssueKind::UnknownType => "unknown-type",
            IssueKind::DanglingEdge => "dangling-edge",
            IssueKind::InvalidEdge => "invalid-edge",
            IssueKind::DuplicateInput => "duplicate-input",
            IssueKind::Cycle => "cycle",
            IssueKind::DuplicateNode => "duplicate-node",
            IssueKind::ParamCoerced => "param-coerced",
            IssueKind::MissingInput => "missing-input",
        }
    }
}

/// Something that was wrong with a document and how it was fixed, in words an editor can show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphIssue {
    /// What kind of repair this was.
    pub kind: IssueKind,
    /// The repair in words.
    pub message: String,
    /// The node it concerns, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
}

impl GraphIssue {
    /// An issue, naming the node it concerns when there is one.
    pub fn new(kind: IssueKind, message: impl Into<String>, node: Option<&str>) -> Self {
        GraphIssue {
            kind,
            message: message.into(),
            node: node.map(str::to_owned),
        }
    }
}

/// What to tell the user about repairs made while opening a document (the first few), or `None` when there were none.
pub fn repair_notice(issues: &[GraphIssue]) -> Option<String> {
    let plural = match issues.len() {
        0 => return None,
        1 => "",
        _ => "s",
    };
    let shown: Vec<&str> = issues.iter().take(3).map(|issue| issue.message.as_str()).collect();
    Some(format!("Repaired {} problem{plural} while opening: {}", issues.len(), shown.join(" ")))
}

/// Why a document couldn't be read at all. Everything short of these is repaired and reported as a [`GraphIssue`].
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum FileError {
    /// The text isn't JSON; carries the parser's message.
    #[error("The file isn't valid JSON: {0}")]
    Json(String),
    /// The JSON isn't a graph document.
    #[error("Not a graph document.")]
    NotADocument,
    #[error("Expected a \"{expected}\" document, found \"{found}\".")]
    /// The document belongs to another tool.
    WrongFormat {
        /// The format this tool reads.
        expected: String,
        /// The format the document names.
        found: String,
    },
    #[error("This document is version {}; this build reads up to version {supported}.", json::format_number(*.version))]
    /// The document was saved by a newer build.
    TooNew {
        /// The document's version.
        version: f64,
        /// The newest version this build reads.
        supported: u32,
    },
}

/// Reads a document, repairing what can be repaired (see [`repair_graph`]) and reporting it. Fails only when the text
/// isn't JSON, names another format, or comes from a newer version than `format.version`.
pub fn parse_graph_file<S: GraphSettings, T>(
    text: &str,
    format: &GraphFormat,
    registry: &NodeRegistry<T>,
) -> Result<(GraphFile<S>, Vec<GraphIssue>), FileError> {
    let raw: Value = serde_json::from_str(text).map_err(|error| FileError::Json(error.to_string()))?;
    parse_graph_json(raw, format, registry)
}

/// [`parse_graph_file`] for a document that's already JSON.
pub fn parse_graph_json<S: GraphSettings, T>(
    raw: Value,
    format: &GraphFormat,
    registry: &NodeRegistry<T>,
) -> Result<(GraphFile<S>, Vec<GraphIssue>), FileError> {
    let Value::Object(mut record) = raw else { return Err(FileError::NotADocument) };
    if record.get("format").and_then(Value::as_str) != Some(format.name) {
        return Err(FileError::WrongFormat {
            expected: format.name.to_owned(),
            found: js_string(record.get("format")),
        });
    }
    let version = record.get("version").and_then(Value::as_f64).unwrap_or(0.0);
    if version > f64::from(format.version) {
        return Err(FileError::TooNew {
            version,
            supported: format.version,
        });
    }
    if version < f64::from(format.version)
        && let Some(migrate) = format.migrate
    {
        migrate(&mut record, version as u32);
    }

    let (graph, issues) = repair_graph(record.remove("graph").unwrap_or(Value::Null), registry);
    let file = GraphFile {
        format: format.name.to_owned(),
        version: format.version,
        metadata: entries(record.get("metadata"))
            .into_iter()
            .filter_map(|(key, value)| Some((key, value.as_str()?.to_owned())))
            .collect(),
        settings: S::read(record.get("settings").unwrap_or(&Value::Null)),
        graph,
        assets: read_assets(record.get("assets")),
    };
    Ok((file, issues))
}

/// Pretty-printed JSON with object keys sorted (arrays keep their order) and a trailing newline, so documents diff
/// cleanly in version control. Byte for byte what the retired TypeScript version's `serializeGraphFile` wrote, so files
/// keep their bytes across a save.
///
/// # Panics
/// When `S`'s `Serialize` implementation fails, which plain settings structs never do.
pub fn serialize_graph_file<S: Serialize>(file: &GraphFile<S>) -> String {
    let value = serde_json::to_value(file).expect("graph files serialize to JSON");
    let mut text = json::stringify_sorted(&value);
    text.push('\n');
    text
}

/// Makes an untrusted graph valid: drops malformed and duplicate nodes, coerces parameters, drops wires that dangle,
/// mismatch types or double up on an input, and breaks cycles (the wire that closes a loop goes). Nodes of unknown
/// types are kept, with their stored parameters and their wires, so saving never loses them; hosts report them as
/// failing to evaluate.
pub fn repair_graph<T>(raw: Value, registry: &NodeRegistry<T>) -> (Graph, Vec<GraphIssue>) {
    let mut graph = Graph::new();
    let mut issues = Vec::new();
    let Value::Object(mut record) = raw else { return (graph, issues) };

    // Nodes.
    let mut ids = HashSet::new();
    let mut highest_id = 0.0_f64;
    if let Some(Value::Array(entries)) = record.remove("nodes") {
        for entry in entries {
            let Some(node) = read_node(entry, registry, &mut issues) else { continue };
            if !ids.insert(node.id.clone()) {
                let message = format!("Removed a second node with id \"{}\".", node.id);
                issues.push(GraphIssue::new(IssueKind::DuplicateNode, message, Some(&node.id)));
                continue;
            }
            if let Some(number) = node_number(&node.id) {
                highest_id = highest_id.max(number);
            }
            graph.nodes.push(node);
        }
    }
    let stored_next = record
        .get("next")
        .and_then(Value::as_f64)
        .filter(|next| next.is_finite() && next.fract() == 0.0)
        .unwrap_or(1.0);
    // Past 2^53 JavaScript can't count up any more either.
    graph.next = stored_next.max(highest_id + 1.0).min(9_007_199_254_740_992.0) as u64;

    // Edges, added one at a time so each is checked against the ones before it.
    if let Some(Value::Array(entries)) = record.get("edges") {
        for entry in entries {
            let Some(edge) = read_edge(entry) else {
                issues.push(GraphIssue::new(IssueKind::InvalidEdge, "Removed a malformed connection.", None));
                continue;
            };
            match edge_problem(&graph, registry, &edge) {
                Some(problem) => issues.push(problem),
                None => graph.edges.push(edge),
            }
        }
    }
    (graph, issues)
}

fn read_node<T>(entry: Value, registry: &NodeRegistry<T>, issues: &mut Vec<GraphIssue>) -> Option<GraphNode> {
    let Value::Object(mut record) = entry else { return None };
    let id = record.get("id").and_then(Value::as_str).filter(|id| !id.is_empty())?.to_owned();
    let node_type = record.get("type").and_then(Value::as_str)?.to_owned();

    let position = record.get("position");
    let coordinate = |key: &str| {
        position.and_then(|position| position.get(key)).and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(0.0)
    };
    let position = GraphPosition::new(coordinate("x"), coordinate("y"));
    let stored: ParamValues = match record.remove("params") {
        Some(Value::Object(map)) => map.into_iter().map(|(key, value)| (key, ParamValue::from(value))).collect(),
        _ => ParamValues::new(),
    };

    let params = match registry.get(&node_type) {
        Some(definition) => {
            let resolved = resolve_params(&definition.params, &stored);
            // Stored values read losslessly, so comparing values is comparing their JSON.
            let changed = stored.iter().any(|(key, value)| resolved.get(key).is_some_and(|resolved| resolved != value));
            if changed {
                let message = format!("Adjusted out-of-range settings on {}.", definition.title);
                issues.push(GraphIssue::new(IssueKind::ParamCoerced, message, Some(&id)));
            }
            resolved
        }
        None => {
            let message = format!("Unknown node type \"{node_type}\"; kept as is.");
            issues.push(GraphIssue::new(IssueKind::UnknownType, message, Some(&id)));
            stored
        }
    };

    let label = record.get("label").and_then(Value::as_str).filter(|label| !label.is_empty()).map(str::to_owned);
    Some(GraphNode {
        id,
        node_type,
        position,
        params,
        label,
    })
}

fn read_edge(entry: &Value) -> Option<GraphEdge> {
    let end = |key: &str| -> Option<PortRef> {
        let end = entry.get(key)?;
        Some(PortRef::new(end.get("node")?.as_str()?, end.get("port")?.as_str()?))
    };
    Some(GraphEdge {
        from: end("from")?,
        to: end("to")?,
    })
}

fn edge_problem<T>(graph: &Graph, registry: &NodeRegistry<T>, edge: &GraphEdge) -> Option<GraphIssue> {
    let from_node = graph.node(&edge.from.node);
    let to_node = graph.node(&edge.to.node);
    let (Some(from_node), Some(to_node)) = (from_node, to_node) else {
        return Some(GraphIssue::new(IssueKind::DanglingEdge, "Removed a connection to a missing node.", None));
    };
    if std::ptr::eq(from_node, to_node) {
        return Some(GraphIssue::new(IssueKind::DanglingEdge, "Removed a connection to a missing node.", None));
    }
    let to_id = Some(to_node.id.as_str());

    // Ports can only be checked when both node types are known.
    let from_type = registry.get(&from_node.node_type);
    let to_type = registry.get(&to_node.node_type);
    let output = from_type.and_then(|definition| definition.output(&edge.from.port));
    let input = to_type.and_then(|definition| definition.input(&edge.to.port));
    if from_type.is_some() && to_type.is_some() && (output.is_none() || input.is_none()) {
        let message = format!("Removed a connection to a missing port on {}.", to_node.id);
        return Some(GraphIssue::new(IssueKind::DanglingEdge, message, to_id));
    }
    if let (Some(output), Some(input)) = (output, input)
        && !registry.can_connect(&output.port_type, &input.port_type)
    {
        let message = format!("Removed a {} → {} connection into {}.", output.port_type, input.port_type, to_node.id);
        return Some(GraphIssue::new(IssueKind::InvalidEdge, message, to_id));
    }
    if graph.input_edge(&edge.to.node, &edge.to.port).is_some() {
        let message = format!("Removed a second connection into {}.{}.", to_node.id, edge.to.port);
        return Some(GraphIssue::new(IssueKind::DuplicateInput, message, to_id));
    }
    if graph.depends_on(&from_node.id, &to_node.id) {
        let message = format!("Removed a connection that made a loop through {}.", to_node.id);
        return Some(GraphIssue::new(IssueKind::Cycle, message, to_id));
    }
    None
}

/// The number in a generated id (`n12` → 12).
fn node_number(id: &str) -> Option<f64> {
    let digits = id.strip_prefix('n')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// `Object.entries(raw)` for an object or an array (whose keys are its indices); nothing for anything else.
fn entries(raw: Option<&Value>) -> Vec<(String, &Value)> {
    match raw {
        Some(Value::Object(map)) => map.iter().map(|(key, value)| (key.clone(), value)).collect(),
        Some(Value::Array(items)) => items.iter().enumerate().map(|(i, value)| (i.to_string(), value)).collect(),
        _ => Vec::new(),
    }
}

fn read_assets(raw: Option<&Value>) -> BTreeMap<String, GraphAsset> {
    entries(raw)
        .into_iter()
        .filter_map(|(id, value)| {
            let data = value.get("data")?.as_str()?.to_owned();
            let mime = value.get("mime")?.as_str()?.to_owned();
            let name = value.get("name").and_then(Value::as_str).map_or_else(|| id.clone(), str::to_owned);
            Some((
                id,
                GraphAsset {
                    name,
                    mime,
                    data,
                },
            ))
        })
        .collect()
}

/// JavaScript's `String(value)`, for error messages.
fn js_string(value: Option<&Value>) -> String {
    match value {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => json::format_number(n.as_f64().unwrap_or(f64::NAN)),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| if item.is_null() { String::new() } else { js_string(Some(item)) })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".into(),
    }
}
