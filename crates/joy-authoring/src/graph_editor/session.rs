// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The open document and the editor state around it: selection, the pinned preview node, undo history, the clipboard
//! and the unsaved-changes flag. It also makes the edits the canvas and inspector ask for, so each is one undo step
//! with the same label in every tool.

use super::{
    FileRequest,
    PickedFile,
};
use indexmap::{
    IndexMap,
    IndexSet,
};
use joy_node_graph::io::bytes_to_base64;
use joy_node_graph::{
    ConnectError,
    Graph,
    GraphAsset,
    GraphEdge,
    GraphFile,
    GraphIssue,
    GraphNode,
    GraphPosition,
    History,
    NodeRegistry,
    ParamValue,
    ParamValues,
    PortRef,
    coerce_param,
    hash_string,
    js,
    json,
    resolve_params,
};
use serde::{
    Deserialize,
    Serialize,
};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Where duplicates land, relative to their originals.
const DUPLICATE_OFFSET: f64 = 32.0;

/// Marks the JSON [`EditorSession::copy_selection`] puts on the clipboard.
const CLIPBOARD_MARKER: &str = "joyGraphClipboard";

/// What a change touched, so listeners can do the least work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChangeKind {
    /// Nodes, wires or parameters: re-evaluate.
    Graph,
    /// Positions or labels only: redraw, don't re-evaluate.
    Layout,
    /// The document's settings: re-evaluate everything.
    Settings,
    /// The name and other metadata.
    Metadata,
}

/// What happened to the session since the host last asked ([`EditorSession::take_events`]).
#[derive(Clone, Debug, PartialEq)]
pub enum SessionEvent {
    /// The document changed in place (an edit, undo or redo).
    Changed {
        /// What the change touched.
        kind: ChangeKind,
        /// The undo step's name.
        label: String,
    },
    /// Another document was loaded; `issues` are what repairing it fixed.
    Loaded {
        /// What was repaired, for a notice.
        issues: Vec<GraphIssue>,
    },
    /// The selection changed.
    Selection,
    /// The node the preview should show may have changed.
    Preview,
}

/// What undo restores: everything but assets, which are content-addressed and only ever added, so snapshots stay small.
#[derive(Clone)]
struct Snapshot<S> {
    graph: Graph,
    settings: S,
    metadata: BTreeMap<String, String>,
}

/// Copied nodes and the wires between them.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Clipboard {
    nodes: Vec<GraphNode>,
    edges: Vec<GraphEdge>,
}

/// The content-addressed id an embedded file gets: `image-` and the hash of its base64 data, so the same image is
/// stored once and a replaced image gets a new id. The same ids the retired TypeScript version gave, so assets in old
/// documents keep theirs.
pub fn asset_id(data_base64: &str) -> String {
    format!("image-{}", hash_string(data_base64))
}

/// The open document and the editor state around it. Every edit goes through [`EditorSession::change`] (or one of the
/// edit methods built on it), which records undo, marks the document dirty and queues a [`SessionEvent`] for the host.
///
/// `S` is the document's settings type and `T` the host's data on each node type, as in [`NodeRegistry<T>`].
pub struct EditorSession<S, T = ()> {
    registry: Arc<NodeRegistry<T>>,
    document: GraphFile<S>,
    output_type: String,
    selection: IndexSet<String>,
    pinned: Option<String>,
    follow_selection: bool,
    dirty: bool,
    history: History<Snapshot<S>>,
    clipboard: Option<Clipboard>,
    events: Vec<SessionEvent>,
    generation: u64,
}

impl<S: Clone + PartialEq, T> EditorSession<S, T> {
    /// A session on `document`. `output_type` is the node type whose node the preview shows when nothing else is chosen
    /// (`"terrain.output"`).
    pub fn new(
        registry: impl Into<Arc<NodeRegistry<T>>>,
        document: GraphFile<S>,
        output_type: impl Into<String>,
    ) -> Self {
        EditorSession {
            registry: registry.into(),
            document,
            output_type: output_type.into(),
            selection: IndexSet::new(),
            pinned: None,
            follow_selection: true,
            dirty: false,
            history: History::new(),
            clipboard: None,
            events: Vec::new(),
            generation: 0,
        }
    }

    /// The node and port types the document is made of.
    pub fn registry(&self) -> &NodeRegistry<T> {
        &self.registry
    }

    /// The registry, to share with an evaluation thread.
    pub fn registry_arc(&self) -> &Arc<NodeRegistry<T>> {
        &self.registry
    }

    /// The open document.
    pub fn document(&self) -> &GraphFile<S> {
        &self.document
    }

    /// The document's graph.
    pub fn graph(&self) -> &Graph {
        &self.document.graph
    }

    /// The document's settings.
    pub fn settings(&self) -> &S {
        &self.document.settings
    }

    /// The node type the preview falls back to.
    pub fn output_type(&self) -> &str {
        &self.output_type
    }

    /// The document's output node, if it has one.
    pub fn output_node(&self) -> Option<&str> {
        self.graph().nodes.iter().find(|node| node.node_type == self.output_type).map(|node| node.id.as_str())
    }

    /// Counts [`EditorSession::load`]s, so views can tell a new document from an edit (the canvas frames the graph when
    /// it changes).
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Replaces the document (open, new, restore, import). Clears history, selection, the pin and the dirty flag.
    pub fn load(&mut self, document: GraphFile<S>, issues: Vec<GraphIssue>) {
        self.document = document;
        self.history.clear();
        self.selection.clear();
        self.pinned = None;
        self.dirty = false;
        self.generation += 1;
        self.events.push(SessionEvent::Loaded {
            issues,
        });
        self.events.push(SessionEvent::Selection);
        self.events.push(SessionEvent::Preview);
    }

    /// Applies an edit with undo. Changes with the same `coalesce_key` in quick succession (a slider or node drag) undo
    /// as one step until [`EditorSession::end_gesture`]. `mutate` gets the document and the registry; returns what
    /// `mutate` returns.
    pub fn change<R>(
        &mut self,
        label: &str,
        kind: ChangeKind,
        coalesce_key: Option<&str>,
        mutate: impl FnOnce(&mut GraphFile<S>, &NodeRegistry<T>) -> R,
    ) -> R {
        self.history.record(&self.snapshot(), label, coalesce_key);
        let result = mutate(&mut self.document, &self.registry);
        self.dirty = true;
        self.prune_selection();
        self.events.push(SessionEvent::Changed {
            kind,
            label: label.to_owned(),
        });
        result
    }

    /// Ends coalescing (pointer up after a drag, a committed field).
    pub fn end_gesture(&mut self) {
        self.history.break_coalescing();
    }

    /// Takes back the last step. Returns whether there was one.
    pub fn undo(&mut self) -> bool {
        let snapshot = self.history.undo(&self.snapshot());
        self.restore(snapshot, "Undo")
    }

    /// Redoes the last undone step. Returns whether there was one.
    pub fn redo(&mut self) -> bool {
        let snapshot = self.history.redo(&self.snapshot());
        self.restore(snapshot, "Redo")
    }

    /// What Undo would undo ("Move nodes"), for menus and tooltips.
    pub fn undo_label(&self) -> Option<&str> {
        self.history.undo_label()
    }

    /// What Redo would redo.
    pub fn redo_label(&self) -> Option<&str> {
        self.history.redo_label()
    }

    /// Whether the document changed since it was loaded or saved.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Clears the unsaved-changes flag.
    pub fn mark_saved(&mut self) {
        self.dirty = false;
    }

    /// Marks a document dirty that wasn't edited here (an autosave restored).
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// The events since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<SessionEvent> {
        std::mem::take(&mut self.events)
    }

    // Selection and preview.

    /// Selected node ids, in the order they were selected.
    pub fn selection(&self) -> &IndexSet<String> {
        &self.selection
    }

    /// Whether a node is selected.
    pub fn is_selected(&self, node: &str) -> bool {
        self.selection.contains(node)
    }

    /// Replaces the selection, or with `additive` toggles each id in or out of it (Shift- or ⌘-click).
    pub fn select<I: Into<String>>(&mut self, ids: impl IntoIterator<Item = I>, additive: bool) {
        let mut next = if additive { self.selection.clone() } else { IndexSet::new() };
        for id in ids {
            let id = id.into();
            if additive && next.contains(&id) {
                next.shift_remove(&id);
            } else {
                next.insert(id);
            }
        }
        self.selection = next;
        self.events.push(SessionEvent::Selection);
        if self.follow_selection && self.pinned.is_none() {
            self.events.push(SessionEvent::Preview);
        }
    }

    /// Selects every node.
    pub fn select_all(&mut self) {
        let ids: Vec<String> = self.graph().nodes.iter().map(|node| node.id.clone()).collect();
        self.select(ids, false);
    }

    /// The selected node when exactly one is selected.
    pub fn selected_node(&self) -> Option<&GraphNode> {
        match self.selection.len() {
            1 => self.graph().node(&self.selection[0]),
            _ => None,
        }
    }

    /// The node pinned to the preview, if any.
    pub fn pinned(&self) -> Option<&str> {
        self.pinned.as_deref()
    }

    /// Pins a node to the preview, or unpins with `None` (or the pinned node).
    pub fn toggle_pin(&mut self, node: Option<&str>) {
        self.pinned = match node {
            Some(node) if self.pinned.as_deref() != Some(node) => Some(node.to_owned()),
            _ => None,
        };
        self.events.push(SessionEvent::Preview);
    }

    /// Whether the preview shows the selected node when nothing is pinned.
    pub fn follow_selection(&self) -> bool {
        self.follow_selection
    }

    /// Turns following the selection on or off.
    pub fn set_follow_selection(&mut self, follow: bool) {
        self.follow_selection = follow;
        self.events.push(SessionEvent::Preview);
    }

    /// The node the preview shows: the pinned node, else the single selected node with outputs (when following the
    /// selection), else the output node.
    pub fn preview_node(&self) -> Option<&str> {
        if let Some(pinned) = self.pinned.as_deref()
            && self.graph().node(pinned).is_some()
        {
            return Some(pinned);
        }
        if self.follow_selection
            && let Some(node) = self.selected_node()
            && self.registry.get(&node.node_type).is_some_and(|definition| !definition.outputs.is_empty())
        {
            return Some(&node.id);
        }
        self.output_node()
    }

    /// Whether a node of this type may be added: a known type, and unique types only once.
    pub fn can_add(&self, node_type: &str) -> bool {
        match self.registry.get(node_type) {
            Some(definition) => {
                !definition.unique || !self.graph().nodes.iter().any(|node| node.node_type == node_type)
            }
            None => false,
        }
    }

    // Edits.

    /// Adds a node with default parameters overridden by `params`, at `position` rounded to whole units, and selects
    /// it. With `connect_from`, wires that output into the new node's first input that takes it. `None` when the type
    /// is unknown or unique and present.
    pub fn add_node(
        &mut self,
        node_type: &str,
        position: GraphPosition,
        params: &ParamValues,
        connect_from: Option<&PortRef>,
    ) -> Option<String> {
        if !self.can_add(node_type) {
            return None;
        }
        let title = self.registry.get(node_type)?.title.clone();
        let id = self.change(&format!("Add {title}"), ChangeKind::Graph, None, |document, registry| {
            let definition = registry.get(node_type).expect("checked by can_add");
            let rounded = GraphPosition::new(js::round(position.x), js::round(position.y));
            let id = document.graph.add_node_with(definition, rounded, params);
            if let Some(from) = connect_from {
                for port in &definition.inputs {
                    if document.graph.connect(registry, from.clone(), PortRef::new(&id, &port.id)).is_ok() {
                        break;
                    }
                }
            }
            id
        });
        self.select([id.clone()], false);
        Some(id)
    }

    /// Connects an output to an input (replacing what fed it). Refused connections change nothing and record no undo
    /// step.
    pub fn connect(&mut self, from: PortRef, to: PortRef) -> Result<(), ConnectError> {
        self.graph().check_connection(&self.registry, &from, &to)?;
        self.change("Connect", ChangeKind::Graph, None, |document, registry| document.graph.connect(registry, from, to))
    }

    /// Removes the wire into a node's input. Returns whether there was one.
    pub fn disconnect(&mut self, node: &str, port: &str) -> bool {
        if self.graph().input_edge(node, port).is_none() {
            return false;
        }
        self.change("Disconnect", ChangeKind::Graph, None, |document, _| document.graph.disconnect(node, port))
    }

    /// Moves nodes to their `origins` plus `delta`, rounded to whole units. Every call with the same set of nodes
    /// coalesces into one undo step until [`EditorSession::end_gesture`], so a drag undoes in one go.
    pub fn move_nodes(&mut self, origins: &IndexMap<String, GraphPosition>, delta: GraphPosition) {
        let ids: Vec<&str> = origins.keys().map(String::as_str).collect();
        let key = format!("move:{}", ids.join(","));
        self.change("Move nodes", ChangeKind::Layout, Some(&key), |document, _| {
            for node in &mut document.graph.nodes {
                if let Some(origin) = origins.get(&node.id) {
                    node.position = GraphPosition::new(js::round(origin.x + delta.x), js::round(origin.y + delta.y));
                }
            }
        });
    }

    /// Stores a parameter value (coerced against its spec). Edits of the same parameter coalesce until one is
    /// `finished` (a slider let go, a field committed). Returns whether the stored value changed.
    pub fn set_param(&mut self, node: &str, param: &str, value: ParamValue, finished: bool) -> bool {
        let Some(stored) = self.graph().node(node) else { return false };
        let Some(definition) = self.registry.get(&stored.node_type) else { return false };
        let Some(spec) = definition.param(param) else { return false };
        let coerced = coerce_param(spec, Some(&value));
        let changed = stored.params.get(param) != Some(&coerced);
        if changed {
            let title = stored.label.clone().unwrap_or_else(|| definition.title.clone());
            let key = format!("param:{node}:{param}");
            self.change(&format!("Change {title}"), ChangeKind::Graph, Some(&key), |document, registry| {
                document.graph.set_node_param(registry, node, param, coerced)
            });
        }
        if finished {
            self.end_gesture();
        }
        changed
    }

    /// Sets a node's label (trimmed); an empty label shows the type's title again.
    pub fn rename_node(&mut self, node: &str, label: &str) {
        let label = Some(label.trim()).filter(|label| !label.is_empty()).map(str::to_owned);
        if self.graph().node(node).is_none_or(|stored| stored.label == label) {
            return;
        }
        self.change("Rename node", ChangeKind::Layout, None, |document, _| {
            if let Some(stored) = document.graph.node_mut(node) {
                stored.label = label;
            }
        });
    }

    /// Deletes the selected nodes and their wires.
    pub fn delete_selection(&mut self) -> bool {
        let ids: Vec<String> = self.selection.iter().cloned().collect();
        if ids.is_empty() {
            return false;
        }
        let label = if ids.len() == 1 { "Delete node" } else { "Delete nodes" };
        self.change(label, ChangeKind::Graph, None, |document, _| document.graph.remove_nodes(&ids));
        true
    }

    /// Duplicates the selected nodes (but not unique ones), still plugged into their sources, and selects the copies.
    pub fn duplicate_selection(&mut self) -> bool {
        let ids: Vec<String> = self
            .selection
            .iter()
            .filter(|id| self.graph().node(id).is_some_and(|node| self.can_add(&node.node_type)))
            .cloned()
            .collect();
        if ids.is_empty() {
            return false;
        }
        let offset = GraphPosition::new(DUPLICATE_OFFSET, DUPLICATE_OFFSET);
        let mapping = self.change("Duplicate", ChangeKind::Graph, None, |document, _| {
            document.graph.duplicate_nodes(&ids, offset, true)
        });
        self.select(mapping.into_values(), false);
        true
    }

    /// Copies the selected nodes and the wires between them. Returns them as JSON for the system clipboard (see
    /// [`EditorSession::paste_text`]), or `None` when nothing is selected.
    pub fn copy_selection(&mut self) -> Option<String> {
        if self.selection.is_empty() {
            return None;
        }
        let graph = self.graph();
        let clipboard = Clipboard {
            nodes: graph.nodes.iter().filter(|node| self.selection.contains(&node.id)).cloned().collect(),
            edges: graph
                .edges
                .iter()
                .filter(|edge| self.selection.contains(&edge.from.node) && self.selection.contains(&edge.to.node))
                .cloned()
                .collect(),
        };
        let mut value = serde_json::to_value(&clipboard).expect("graphs serialize to JSON");
        value.as_object_mut().expect("the clipboard is an object").insert(CLIPBOARD_MARKER.into(), 1.into());
        self.clipboard = Some(clipboard);
        Some(json::stringify(&value))
    }

    /// Pastes the last copied nodes with their top-left corner at `at`, and selects them.
    pub fn paste(&mut self, at: GraphPosition) -> bool {
        match self.clipboard.clone() {
            Some(clipboard) => self.paste_clipboard(clipboard, at),
            None => false,
        }
    }

    /// Pastes nodes copied with [`EditorSession::copy_selection`], possibly in another window, from the system
    /// clipboard's text. Returns false for text that isn't copied nodes.
    pub fn paste_text(&mut self, text: &str, at: GraphPosition) -> bool {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else { return false };
        if value.get(CLIPBOARD_MARKER).is_none() {
            return false;
        }
        let Ok(clipboard) = serde_json::from_value::<Clipboard>(value) else { return false };
        self.clipboard = Some(clipboard.clone());
        self.paste_clipboard(clipboard, at)
    }

    fn paste_clipboard(&mut self, clipboard: Clipboard, at: GraphPosition) -> bool {
        let nodes: Vec<GraphNode> = clipboard.nodes.into_iter().filter(|node| self.can_add(&node.node_type)).collect();
        if nodes.is_empty() {
            return false;
        }
        let left = nodes.iter().map(|node| node.position.x).fold(f64::INFINITY, f64::min);
        let top = nodes.iter().map(|node| node.position.y).fold(f64::INFINITY, f64::min);
        let ids = self.change("Paste", ChangeKind::Graph, None, |document, registry| {
            let mut ids = IndexMap::new();
            for node in nodes {
                let id = format!("n{}", document.graph.next);
                document.graph.next += 1;
                let position = GraphPosition::new(
                    js::round(node.position.x - left + at.x),
                    js::round(node.position.y - top + at.y),
                );
                // Text from the clipboard may come from another version: coerce.
                let params = match registry.get(&node.node_type) {
                    Some(definition) => resolve_params(&definition.params, &node.params),
                    None => node.params,
                };
                ids.insert(node.id, id.clone());
                document.graph.nodes.push(GraphNode {
                    id,
                    position,
                    params,
                    ..node
                });
            }
            for edge in clipboard.edges {
                if let (Some(from), Some(to)) = (ids.get(&edge.from.node), ids.get(&edge.to.node)) {
                    let _ = document.graph.connect(
                        registry,
                        PortRef::new(from, edge.from.port),
                        PortRef::new(to, edge.to.port),
                    );
                }
            }
            ids
        });
        self.select(ids.into_values(), false);
        true
    }

    /// Changes the document's settings (ChangeKind::Settings).
    pub fn change_settings(&mut self, label: &str, mutate: impl FnOnce(&mut S)) {
        self.change(label, ChangeKind::Settings, None, |document, _| mutate(&mut document.settings));
    }

    /// Sets (or with `None` removes) a metadata entry, such as the name.
    pub fn set_metadata(&mut self, label: &str, key: &str, value: Option<String>) {
        if self.document.metadata.get(key) == value.as_ref() {
            return;
        }
        self.change(label, ChangeKind::Metadata, None, |document, _| match value {
            Some(value) => document.metadata.insert(key.to_owned(), value),
            None => document.metadata.remove(key),
        });
    }

    /// Embeds a file in the document under its content hash (see [`asset_id`]) and returns the id. This isn't an undo
    /// step of its own: the parameter edit that uses the id is.
    pub fn add_asset(&mut self, asset: GraphAsset) -> String {
        let id = asset_id(&asset.data);
        self.document.assets.entry(id.clone()).or_insert(asset);
        id
    }

    /// Embeds the file the host picked for an asset parameter and points the parameter at it, as one undo step. Returns
    /// whether the parameter changed (not when the node has gone since the request, or the same file was picked).
    pub fn embed_file(&mut self, request: &FileRequest, file: PickedFile) -> bool {
        if self.graph().node(&request.node).is_none() {
            return false;
        }
        let id = self.add_asset(file.into_asset());
        self.set_param(&request.node, &request.param, ParamValue::String(id), true)
    }

    /// Embeds an image file and adds a `node_type` node reading it through `param`, labeled with the file's name, and
    /// selects it (what a dropped image does).
    pub fn import_image(
        &mut self,
        node_type: &str,
        param: &str,
        file_name: &str,
        mime: &str,
        bytes: &[u8],
        position: GraphPosition,
    ) -> Option<String> {
        self.registry.get(node_type)?;
        let data = bytes_to_base64(bytes);
        let id = asset_id(&data);
        let mime = if mime.is_empty() { "image/png" } else { mime };
        let asset = GraphAsset {
            name: file_name.to_owned(),
            mime: mime.to_owned(),
            data,
        };
        let label = match file_name.rfind('.') {
            Some(dot) => &file_name[..dot],
            None => file_name,
        };
        let node = self.change(&format!("Import {file_name}"), ChangeKind::Graph, None, |document, registry| {
            document.assets.entry(id.clone()).or_insert(asset);
            let definition = registry.get(node_type).expect("checked above");
            let mut params = ParamValues::new();
            params.insert(param.to_owned(), ParamValue::String(id));
            let rounded = GraphPosition::new(js::round(position.x), js::round(position.y));
            let node = document.graph.add_node_with(definition, rounded, &params);
            if let Some(created) = document.graph.node_mut(&node) {
                created.label = Some(label.to_owned()).filter(|label| !label.is_empty());
            }
            node
        });
        self.select([node.clone()], false);
        Some(node)
    }

    fn snapshot(&self) -> Snapshot<S> {
        Snapshot {
            graph: self.document.graph.clone(),
            settings: self.document.settings.clone(),
            metadata: self.document.metadata.clone(),
        }
    }

    fn restore(&mut self, snapshot: Option<Snapshot<S>>, label: &str) -> bool {
        let Some(snapshot) = snapshot else { return false };
        let settings_changed = snapshot.settings != self.document.settings;
        self.document.graph = snapshot.graph;
        self.document.settings = snapshot.settings;
        self.document.metadata = snapshot.metadata;
        self.dirty = true;
        self.prune_selection();
        let kind = if settings_changed { ChangeKind::Settings } else { ChangeKind::Graph };
        self.events.push(SessionEvent::Changed {
            kind,
            label: label.to_owned(),
        });
        self.events.push(SessionEvent::Selection);
        self.events.push(SessionEvent::Preview);
        true
    }

    fn prune_selection(&mut self) {
        let graph = &self.document.graph;
        self.selection.retain(|id| graph.node(id).is_some());
        if self.pinned.as_deref().is_some_and(|pinned| graph.node(pinned).is_none()) {
            self.pinned = None;
        }
    }
}
