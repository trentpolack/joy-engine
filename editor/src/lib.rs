// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Joy Editor on the Rust engine: one workspace for a game project's levels, reusable objects, FORM meshes,
//! materials, and particle effects.
//!
//! Module responsibilities:
//! - [`workspace`] (`src/workspace/`): project selection, the Content Browser, document tabs, saves with revision
//!   checks and conflict resolution, session restore, repair views, and hosting FORM EDITOR, JOYFX EDITOR, and
//!   MATERIAL LAB tabs through `joy_engine::development::AuthoringTool`.
//! - [`level`] (`src/level/`): the level and object editor (viewport, outliner, schema-driven inspector).
//! - [`interaction`] (`src/interaction/`): camera responses to the kit's viewport gestures, inspector drafts, and
//!   shared widgets.
//! - [`server`] (`src/server/`): in-process project file access.
//! - [`desktop`] (`src/desktop/`): the native host.
//!
//! Document and model logic stays in modules without egui (`workspace::main`, `level::main`, `level::property_editor`,
//! `level::viewport`, `server`); egui code lives in the `ui` modules and `interaction::widgets`, so a later UI
//! technology change touches only them. [`JoyEditor`] ties them into a `joy_engine::App`.
//!
//! The browser build opens read-only bundled examples ([`server::BundledProjects`]): a static page has no project file
//! service.

pub mod desktop;
pub mod server;

pub mod editor;
pub mod interaction;
pub mod level;
pub mod workspace;

pub use editor::{
    EditorOptions,
    JoyEditor,
};

use joy_engine::rendering::RendererOptions;
use joy_engine::runtime::ShellOptions;

use crate::workspace::constants::STORAGE_APPLICATION;
use crate::workspace::tool_bridge::ToolRegistry;

/// The tools Joy Editor hosts as tabs.
///
/// FORM EDITOR opens `.form` scripts and `.forminst` instances, JOYFX EDITOR opens `.joyfx`, and MATERIAL LAB opens
/// `.materiallab` (native only, as materials are evaluated with blocking GPU readback); formats without a registered tool
/// open in a source view.
pub fn default_tools() -> ToolRegistry {
    let mut tools = ToolRegistry::new();
    tools.register(|| Box::new(form_editor::FormEditor::hosted()));
    tools.register(|| Box::new(joyfx_editor::JoyfxEditorTool::with_storage(None)));
    #[cfg(not(target_arch = "wasm32"))]
    tools.register(|| Box::new(material_lab::MaterialLab::hosted()));
    tools
}

/// Window and renderer settings for the editor.
pub fn shell_options() -> ShellOptions {
    ShellOptions {
        title: "Joy Editor".to_owned(),
        development: false,
        renderer: RendererOptions::default(),
        window_size: (1680, 1050),
        canvas_id: "joy-editor".to_owned(),
        ..Default::default()
    }
}

/// Browser entry: the read-only bundled examples with a session in `localStorage`.
pub fn start_browser() {
    let options = EditorOptions {
        store: Box::new(server::BundledProjects::new()),
        storage: Some(joy_engine::runtime::Storage::new(STORAGE_APPLICATION)),
        tools: default_tools(),
        project: None,
        startup_message: Some(
            "Browser build: bundled examples are read-only. Run the native Joy Editor to edit project files."
                .to_owned(),
        ),
    };
    if let Err(error) = joy_engine::run(shell_options(), JoyEditor::new(options)) {
        joy_engine::log::error!("{error}");
    }
}

joy_engine::web_main!(start_browser);
