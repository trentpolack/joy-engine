// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The `.materiallab` document: a graph file whose settings are the material's resolution, seed and tile size. Reads
//! and writes exactly the bytes the original TypeScript version did (tests/fixtures/documents.json keeps its output),
//! so files move between versions unchanged.

use crate::constants::{
    MATERIAL_FILE,
    node_type,
    port,
};
use crate::nodes::LabRegistry;
use crate::settings::MaterialSettings;
use joy_engine::node_graph::{
    FileError,
    GraphFile,
    GraphIssue,
    PortRef,
    parse_graph_file,
    serialize_graph_file,
};
use serde_json::Value;

/// A `.materiallab` document.
pub type MaterialDocument = GraphFile<MaterialSettings>;

/// Metadata keys.
pub mod metadata {
    pub const NAME: &str = "name";
    pub const DESCRIPTION: &str = "description";
}

/// The name a document without one shows.
pub const UNTITLED: &str = "Untitled material";

/// Read a `.materiallab` document, repairing what it can. Fails when the text isn't a Material Lab document or is from
/// a newer version.
pub fn parse_material_document(
    text: &str,
    registry: &LabRegistry,
) -> Result<(MaterialDocument, Vec<GraphIssue>), FileError> {
    parse_graph_file(text, &MATERIAL_FILE, registry)
}

/// Pretty, key-sorted JSON for saving.
pub fn serialize_material_document(document: &MaterialDocument) -> String {
    serialize_graph_file(document)
}

/// A new document: one Basic surface into the output.
pub fn create_starter_document(registry: &LabRegistry, name: &str) -> MaterialDocument {
    let mut document = GraphFile::new(&MATERIAL_FILE, MaterialSettings::default(), Default::default());
    let definition = |id: &str| registry.get(id).expect("Material Lab registers every node type");
    let surface = document.graph.add_node(definition(node_type::SURFACE_BASIC), (60.0, 80.0));
    let output = document.graph.add_node(definition(node_type::OUTPUT), (340.0, 80.0));
    document
        .graph
        .connect(registry, PortRef::new(surface, port::OUT), PortRef::new(output, port::MATERIAL))
        .expect("Basic feeds the output");
    document.metadata.insert(metadata::NAME.to_owned(), name.to_owned());
    document
}

/// The document's Material Output node id, if it has one.
pub fn output_node_id(document: &MaterialDocument) -> Option<&str> {
    document.graph.nodes.iter().find(|node| node.node_type == node_type::OUTPUT).map(|node| node.id.as_str())
}

/// The document's name, or "Untitled material".
pub fn document_name(document: &MaterialDocument) -> &str {
    document.metadata.get(metadata::NAME).map_or(UNTITLED, String::as_str)
}

/// Where an opened document came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenedFrom {
    MaterialLab,
    /// Converted from a Joy Material Gen `.joymat`.
    MaterialGen,
}

/// What the editor calls Joy Material Gen in import reports.
pub const MATERIAL_GEN_TITLE: &str = "Joy Material Gen";

/// Read a Material Lab document, or convert a Joy Material Gen one, with the repairs (or import differences) to report.
/// A document without a name takes `file_stem`.
pub fn open_document(
    text: &str,
    file_stem: Option<&str>,
    registry: &LabRegistry,
) -> Result<(MaterialDocument, Vec<GraphIssue>, OpenedFrom), String> {
    let materialgen = serde_json::from_str::<Value>(text).is_ok_and(|value| crate::import::joymat::is_joymat(&value));
    let (mut document, issues, from) = if materialgen {
        let (document, issues) = crate::import::joymat::import_joymat(text, registry)?;
        (document, issues, OpenedFrom::MaterialGen)
    } else {
        let (document, issues) = parse_material_document(text, registry).map_err(|error| error.to_string())?;
        (document, issues, OpenedFrom::MaterialLab)
    };
    if let Some(stem) = file_stem
        && document.metadata.get(metadata::NAME).is_none_or(String::is_empty)
    {
        document.metadata.insert(metadata::NAME.to_owned(), stem.to_owned());
    }
    Ok((document, issues, from))
}

/// A copy without assets no node refers to any more (what Save writes).
pub fn prune_assets(document: &MaterialDocument) -> MaterialDocument {
    let mut pruned = document.clone();
    let used: std::collections::HashSet<&str> = document
        .graph
        .nodes
        .iter()
        .flat_map(|node| node.params.values())
        .filter_map(|value| value.as_str())
        .filter(|value| document.assets.contains_key(*value))
        .collect();
    pruned.assets.retain(|id, _| used.contains(id.as_str()));
    pruned
}

#[cfg(test)]
#[path = "document.test.rs"]
mod tests;
