// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The node graph editor authoring tools build on: the egui side of `joy-node-graph` documents, in the editor theme.
//!
//! - [`EditorSession`]: the document, selection, the pinned preview node, undo with coalescing, the clipboard, dirty
//!   tracking, and every edit as one labeled undo step.
//! - [`GraphCanvas`]: the node graph: pan, zoom, nodes with thumbnails and ports, wiring, marquee, the quick-add popup,
//!   and keyboard shortcuts.
//! - [`LibraryPanel`]: every node type by category, searchable; click to add, drag onto the canvas.
//! - [`controls`]: an inspector control for each kind of parameter, built on the kit's lab controls.
//! - [`NodeInspector`]: the selected node's header, parameters, and status.
//! - [`NodeGallery`]: node statuses and thumbnails from the latest build, for the host to answer with.
//! - [`EditorHost`]: what each tool supplies: category colors, thumbnails and statuses, unit hints, ramp presets, and
//!   file picking.
//!
//! The session owns the document; the widgets borrow it each frame, along with the host:
//!
//! ```ignore
//! library.ui(ui, &mut session, &mut canvas, &host);
//! if !inspector.ui(ui, &mut session, &mut host) { /* the document's settings */ }
//! canvas.ui(ui, &mut session, &mut host);
//! for event in session.take_events() { /* re-evaluate on Graph and Settings changes */ }
//! ```

mod canvas;
pub mod controls;
mod gallery;
mod inspector;
mod library;
mod quick_add;
mod session;
mod style;

pub use canvas::{
    GraphCanvas,
    LibraryDrag,
    PortSide,
    pan_modifier,
    pan_modifier_label,
};
pub use gallery::NodeGallery;
pub use inspector::NodeInspector;
pub use library::LibraryPanel;
pub use session::{
    ChangeKind,
    EditorSession,
    SessionEvent,
    asset_id,
};

use std::path::Path;

use egui::{
    Color32,
    TextureId,
    Ui,
};

use joy_node_graph::io::bytes_to_base64;
use joy_node_graph::{
    GraphAsset,
    GraphNode,
    ParamValue,
    ParamValues,
    RampStop,
};
use joy_ui::theme::colors;

use crate::components;
use crate::file_dialogs::{
    FileFilter,
    OpenedFile,
};

/// The file type an unrecognized image is taken for.
const DEFAULT_IMAGE_MIME: &str = "image/png";

/// Image types asset parameters accept, with the file extensions that name them.
const IMAGE_TYPES: &[(&str, &[&str])] = &[
    (DEFAULT_IMAGE_MIME, &["png"]),
    ("image/jpeg", &["jpg", "jpeg"]),
    ("image/webp", &["webp"]),
    ("image/gif", &["gif"]),
];

/// A node's latest evaluation, as the host reports it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NodeStatus {
    /// The node's output as a small image, drawn in the node.
    pub thumbnail: Option<TextureId>,
    /// Why the node failed; shown on the node and in the inspector.
    pub error: Option<String>,
    /// How long the node took to build.
    pub milliseconds: Option<f64>,
    /// More about the result for the inspector's status line, after the build time (a height range, say).
    pub detail: Option<String>,
}

/// A named starting point for color ramps, offered by the ramp control. Const-friendly:
/// `RampPreset { name: "Alpine", stops: &[RampStop::new(0.0, [0.16, 0.2, 0.12]), …] }`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RampPreset {
    /// The name in the preset menu.
    pub name: &'static str,
    /// The ramp it sets.
    pub stops: &'static [RampStop],
}

/// An asset parameter waiting for a file. The author pressed its button; the host opens a dialog (see
/// [`FileDialogs`](crate::FileDialogs), which answers on a later frame) and passes what was picked to
/// [`EditorSession::embed_file`] with this request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRequest {
    /// The node the parameter belongs to.
    pub node: String,
    /// The parameter's id.
    pub param: String,
    /// The types it takes, as a MIME list (`image/png,image/jpeg`).
    pub accept: String,
}

impl FileRequest {
    /// The dialog filter for the accepted types: every image type when none of them is recognized.
    pub fn filter(&self) -> FileFilter {
        let accepted = |mime: &str| self.accept.split(',').any(|candidate| candidate.trim() == mime);
        let recognized = IMAGE_TYPES.iter().any(|(mime, _)| accepted(mime));
        let extensions: Vec<&str> = IMAGE_TYPES
            .iter()
            .filter(|(mime, _)| !recognized || accepted(mime))
            .flat_map(|(_, extensions)| extensions.iter().copied())
            .collect();
        FileFilter::new("Images", &extensions)
    }
}

/// A file the author picked for an asset parameter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickedFile {
    /// The file's name, shown under the control.
    pub name: String,
    /// The file's type (`image/png`).
    pub mime: String,
    /// The file's contents.
    pub bytes: Vec<u8>,
}

impl PickedFile {
    /// The file as a document embeds it.
    fn into_asset(self) -> GraphAsset {
        let data = bytes_to_base64(&self.bytes);
        GraphAsset {
            name: self.name,
            mime: self.mime,
            data,
        }
    }
}

impl From<OpenedFile> for PickedFile {
    /// An image read by a dialog. An extension that says nothing reads as PNG.
    fn from(file: OpenedFile) -> Self {
        let mime = image_mime(Path::new(&file.name)).unwrap_or(DEFAULT_IMAGE_MIME).to_owned();
        PickedFile {
            name: file.name,
            mime,
            bytes: file.contents.as_bytes().to_vec(),
        }
    }
}

/// An image file's type from its extension; `None` for any other file.
pub fn image_mime(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    IMAGE_TYPES.iter().find(|(_, extensions)| extensions.contains(&extension.as_str())).map(|(mime, _)| *mime)
}

/// The node type an image dropped on the canvas becomes, and the asset parameter that reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageNode {
    /// The node type's id.
    pub node_type: String,
    /// The asset parameter's id.
    pub param: String,
}

/// What a control did to its parameter this frame.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamEdit {
    /// The parameter's new value.
    pub value: ParamValue,
    /// The end of a gesture (a slider let go, a field committed), so undo stops coalescing.
    pub finished: bool,
}

impl ParamEdit {
    /// An edit to `value`.
    pub fn new(value: impl Into<ParamValue>, finished: bool) -> Self {
        ParamEdit {
            value: value.into(),
            finished,
        }
    }
}

/// What differs between the tools that use the editor. Every method has a default, and `()` is a host with all of them.
/// `S` is the document's settings type, which unit hints read (a tile's size in the world, say).
///
/// The host is borrowed alongside the session, so it can't own the session: keep thumbnails and statuses in a struct of
/// their own.
pub trait EditorHost<S> {
    /// The accent for a node category: the stripe on a node's header and the category's heading in the library.
    fn category_color(&self, _category: &str) -> Color32 {
        colors::muted()
    }

    /// The node's latest evaluation: thumbnail, error, build time.
    fn node_status(&self, _node: &str) -> Option<&NodeStatus> {
        None
    }

    /// What a float control shows under its value for the parameter's `unit` (`"≈ 1.25 km"`). By default `°` and `%`
    /// show as they are and other units show nothing.
    fn unit_hint(&self, unit: &str, _value: f64, _settings: &S) -> String {
        match unit {
            "°" | "%" => unit.to_owned(),
            _ => String::new(),
        }
    }

    /// Ramps the ramp control offers under "Presets…".
    fn ramp_presets(&self) -> &[RampPreset] {
        &[]
    }

    /// The author asked for a file for an asset parameter. Answer on a later frame with
    /// [`EditorSession::embed_file`]; ignored by default.
    fn request_file(&mut self, _request: FileRequest) {}

    /// The node an image dropped on the canvas becomes; `None` ignores drops.
    fn image_node(&self) -> Option<ImageNode> {
        None
    }

    /// What the preview is called in pin tooltips ("viewport", "preview").
    fn preview_name(&self) -> &str {
        "preview"
    }

    /// Parameters the inspector leaves out because the host edits them another way (a script source with an editor of
    /// its own).
    fn hides_param(&self, _node_type: &str, _param: &str) -> bool {
        false
    }

    /// Host UI the inspector draws above a node's parameters, returning edits as `(parameter id, edit)`.
    fn inspector_extras(&mut self, _ui: &mut Ui, _node: &GraphNode, _values: &ParamValues) -> Vec<(String, ParamEdit)> {
        Vec::new()
    }
}

impl<S> EditorHost<S> for () {}

/// Handles Ctrl/⌘-Z (undo) and Shift-Ctrl/⌘-Z or Ctrl-Y (redo) for the session, unless a text field has focus (it has
/// its own undo). Call it once per frame. egui matches shortcuts ignoring an extra Shift, so redo has to be checked
/// first, which this does.
pub fn undo_shortcuts<S: Clone + PartialEq, T>(ui: &Ui, session: &mut EditorSession<S, T>) {
    if ui.ctx().text_edit_focused() {
        return;
    }
    let (redo, undo) = ui.input_mut(|input| {
        let redo = input.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z)
            || input.consume_key(egui::Modifiers::CTRL, egui::Key::Y);
        (redo, !redo && input.consume_key(egui::Modifiers::COMMAND, egui::Key::Z))
    });
    if redo {
        session.redo();
    } else if undo {
        session.undo();
    }
}

/// Undo and Redo buttons; hovering names the step each would take.
pub fn undo_buttons<S: Clone + PartialEq, T>(ui: &mut Ui, session: &mut EditorSession<S, T>) {
    let button = |ui: &mut Ui, verb: &str, step: Option<&str>| {
        let help = step.map_or_else(|| format!("Nothing to {}", verb.to_lowercase()), |step| format!("{verb} {step}"));
        let response = ui.add_enabled(step.is_some(), components::button(verb));
        response.on_hover_text(help.as_str()).on_disabled_hover_text(help).clicked()
    };
    if button(ui, "Undo", session.undo_label()) {
        session.undo();
    }
    if button(ui, "Redo", session.redo_label()) {
        session.redo();
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
