// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The contract between authoring tools (FORM EDITOR, JOYFX EDITOR, MATERIAL LAB) and Joy Editor.
//!
//! A tool is a [`App`]: run standalone it gets its own window or page through [`run`](joy_app::run) and owns
//! its file workflow (open, save, export). Hosted in Joy Editor it becomes a tab: the editor owns project files and
//! drives the active tab's frame phases, hands documents in with [`AuthoringTool::open_document`], asks for their
//! contents with [`AuthoringTool::save_document`], and keeps the tool's UI inside the tab area given by
//! [`ToolHosting::Hosted`].
//! Inactive tabs receive no phases, so their previews suspend; [`AuthoringTool::activated`] lets a tab re-apply its
//! renderer settings (post-processing, scene effects, image lighting) when it becomes active again, because every tab
//! shares the editor's one renderer.

use joy_app::{
    App,
    StartContext,
};
use joy_core::math::Rect;

use crate::page::{
    PageFields,
    PageUi,
};

/// A text document a tool opens or saves: a file name with its extension and the file's contents.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolDocument {
    /// File name with extension, such as `tower.forminst`; the extension selects the format.
    pub name: String,
    /// The file's text.
    pub contents: String,
    /// The document's path relative to the host's [`ToolFileReader`] root (for example `assets/form/tower.forminst`),
    /// used to resolve files it refers to; empty when the host has no project.
    pub path: String,
}

/// Reads a project file for a hosted tool by its path relative to the project root, such as the script a FORM
/// instance refers to or a module a script uses. Returns the file's text or a short reason it could not be read.
pub type ToolFileReader = std::sync::Arc<dyn Fn(&str) -> Result<String, String> + Send + Sync>;

/// Where a tool runs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ToolHosting {
    /// Its own window or page, with its own file chrome.
    #[default]
    Standalone,
    /// A Joy Editor tab. The tool draws only inside `area` (logical points), hides its own open and save chrome (the
    /// editor saves through [`AuthoringTool::save_document`]), and frames its preview inside `area`; the editor draws
    /// its chrome over the rest of the window.
    Hosted {
        /// The tab's content area in logical points.
        area: Rect,
    },
}

/// Where a tool's preview stands, for the host toolbar's `Preview:` label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolPreviewState {
    /// The preview shows the current document.
    Current,
    /// Edits wait to be applied or built.
    Pending,
    /// The latest build or apply failed; the preview keeps its last accepted result.
    Failed,
}

impl ToolPreviewState {
    /// The host toolbar's label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Current => "Preview: Current",
            Self::Pending => "Preview: Pending",
            Self::Failed => "Preview: Failed",
        }
    }
}

/// Implemented by authoring tools so the same tool runs standalone and as a Joy Editor tab.
pub trait AuthoringTool: App {
    /// Display name, for example `FORM EDITOR`.
    fn tool_name(&self) -> &'static str;

    /// File extensions the tool opens, without dots, for example `["form", "forminst"]`.
    fn document_extensions(&self) -> &'static [&'static str];

    /// Replace the working document. A document the tool cannot accept returns an error and leaves the current
    /// document in place; tools that offer a source-repair view may instead accept it and show that view.
    fn open_document(&mut self, document: ToolDocument) -> Result<(), String>;

    /// The contents to write for `name`; the extension picks the format (for example raw script for `.form` and the
    /// instance for `.forminst`). Fails when the current document cannot be saved, such as an invalid draft.
    fn save_document(&mut self, name: &str) -> Result<String, String>;

    /// Other project files the host should write with the next save, by path relative to the project root: for
    /// example the script a FORM instance refers to, after its source was edited in the instance's tab. Empty by
    /// default.
    fn save_dependencies(&self) -> Vec<ToolDocument> {
        Vec::new()
    }

    /// Give the tool read access to the host's project files (`None` removes it). Hosts call this before opening a
    /// document whose [`ToolDocument::path`] is set. Tools that never read other files ignore it.
    fn set_file_reader(&mut self, _reader: Option<ToolFileReader>) {}

    /// Whether the document changed since it was opened or last marked saved.
    fn has_unsaved_changes(&self) -> bool;

    /// Record that the host wrote the current document.
    fn mark_saved(&mut self);

    /// Switch between standalone and hosted presentation; hosts call this before each frame's phases when the tab
    /// area moves.
    fn set_hosting(&mut self, hosting: ToolHosting);

    /// The tab became active: re-apply renderer settings the tool owns. Called before the first frame after
    /// activation; [`App::start`] has already run once.
    fn activated(&mut self, _context: &mut StartContext<'_>) {}

    /// The style sheet of the tool's page, added to the shared editor styles. A host loads every tool's, so its class
    /// names start with the tool's name.
    fn page_styles(&self) -> &'static str {
        ""
    }

    /// Build the document actions a host shows in its toolbar beside the tool's name, such as Apply or Run and Live. A
    /// hosted tool leaves them out of [`build_page`](Self::build_page). Builds nothing by default.
    fn build_toolbar(&mut self, _ui: &mut PageUi<'_>, _fields: &mut PageFields) {}

    /// Build the tool's panels into its tab of the host's page, before [`App::ui`] in the same frame, with a
    /// [`ViewportInput`](crate::ViewportInput) where its preview shows, and act on the tool's own shortcuts
    /// ([`PageFields::take_shortcut`]). Builds nothing by default.
    fn build_page(&mut self, _ui: &mut PageUi<'_>, _fields: &mut PageFields) {}

    /// Where the tool's preview stands, for the host toolbar; `None` (the default) shows no preview state.
    fn preview_state(&self) -> Option<ToolPreviewState> {
        None
    }
}
