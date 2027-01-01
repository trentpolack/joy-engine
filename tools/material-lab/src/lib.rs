// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! MATERIAL LAB: a node-graph editor for seamless PBR materials. Stack layers on surfaces or wire detailed gray and
//! color graphs, write FORM-flavored pixel scripts, and watch every node's thumbnail and a lit preview follow each
//! edit. Materials export as Joy Engine materials, FORM instance swatches, PNG maps, and MaterialX.
//!
//! [`MaterialLab`] runs in a window of its own ([`run`]) and as a Joy Editor tab (it implements `AuthoringTool`).
//! [`command_line`] does the same exports without a window.
//!
//! The model modules carry no UI: documents (`document`, `import`, `presets`), the node types (`nodes`), the script
//! language (`script`), evaluation on the GPU (`gpu`, `bake`), and exports (`export`). `preview` draws a baked material
//! through the engine's renderer, and `workbench` and `tool` are the UI.
//!
//! The tool is native only: materials are evaluated with blocking GPU readback on threads of their own, which browsers
//! don't have. Browser builds of this crate are empty.

#![cfg(not(target_arch = "wasm32"))]

// Model.
mod bake;
mod constants;
mod document;
mod export;
mod gpu;
mod import;
mod nodes;
mod presets;
mod script;
mod settings;
mod shaders;

// The 3D preview.
mod preview;

// UI.
mod recovery;
mod tool;
mod workbench;

// Exports without a window.
pub mod command_line;

pub use tool::{
    MaterialLab,
    starter_document_text,
};

use joy_engine::runtime::{
    ShellError,
    ShellOptions,
};
use std::path::Path;

/// The shell settings MATERIAL LAB runs with standalone: its title, a plain studio background (no sky), and the
/// development overlay off.
pub fn shell_options() -> ShellOptions {
    let mut options = ShellOptions {
        title: "MATERIAL LAB".into(),
        canvas_id: "material-lab".into(),
        development: false,
        window_size: (1600, 1000),
        ..ShellOptions::default()
    };
    options.renderer.atmosphere = false;
    options
}

/// Run MATERIAL LAB standalone until its window closes, showing `document` if there is one. Fails when the document
/// can't be opened or the window can't be made.
pub fn run(document: Option<&Path>) -> Result<(), RunError> {
    let mut tool = MaterialLab::new();
    if let Some(path) = document {
        tool.open_path(path).map_err(RunError::Document)?;
    }
    joy_engine::run(shell_options(), tool).map_err(RunError::Shell)
}

/// Why MATERIAL LAB couldn't run.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    /// The document to open couldn't be read; the message names it.
    #[error("{0}")]
    Document(String),
    /// The window or its GPU failed.
    #[error(transparent)]
    Shell(ShellError),
}
