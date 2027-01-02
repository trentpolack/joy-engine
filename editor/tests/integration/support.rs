// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Temporary hosting workspaces, project manifests, and a headless editor driver shared by the tests.

use std::path::{
    Path,
    PathBuf,
};
use std::sync::atomic::{
    AtomicU64,
    Ordering,
};

use joy_editor::server::project_files::ProjectFiles;
use joy_editor::workspace::tool_bridge::ToolRegistry;
use joy_editor::{
    EditorOptions,
    JoyEditor,
};
use joy_engine::runtime::Storage;
use joy_engine::{
    HeadlessOptions,
    HeadlessShell,
    PageDriver,
};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A temporary folder removed when dropped.
pub struct TempFolder {
    pub root: PathBuf,
}

impl TempFolder {
    /// A new empty folder named after `label`.
    pub fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "joy-editor-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("temporary folder");
        Self {
            root: std::fs::canonicalize(&root).expect("canonical temporary folder"),
        }
    }

    /// Write `text` at `relative`, creating folders.
    pub fn write(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    /// Read the text at `relative`.
    pub fn read(&self, relative: &str) -> String {
        std::fs::read_to_string(self.root.join(relative)).unwrap()
    }

    /// Whether `relative` exists.
    pub fn exists(&self, relative: &str) -> bool {
        self.root.join(relative).exists()
    }

    /// A project folder with a manifest named `name` and optional extra capability extensions.
    pub fn project(&self, id: &str, name: &str, extensions: &[&str]) -> PathBuf {
        self.write(&format!("projects/{id}/project.joyproject"), &manifest(name, extensions));
        std::fs::create_dir_all(self.root.join(format!("projects/{id}/assets"))).unwrap();
        self.root.join("projects").join(id)
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A valid manifest; `extensions` add a `notes` capability.
pub fn manifest(name: &str, extensions: &[&str]) -> String {
    let mut capabilities = vec![joy_engine::serde_json::json!({
        "id": "authored-levels", "label": "Authored levels", "extensions": [".joylevel"],
        "assetRoot": "assets", "renderer": "scene-primitives", "features": {"physics": true}
    })];
    if !extensions.is_empty() {
        capabilities.push(joy_engine::serde_json::json!({
            "id": "notes", "label": "Notes", "extensions": extensions, "assetRoot": "assets", "renderer": "text", "features": {}
        }));
    }
    joy_engine::serde_json::json!({
        "schemaVersion": 1, "name": name, "preview": {"root": "dist", "entry": "index.html"}, "capabilities": capabilities
    })
    .to_string()
}

/// A small valid level with one box.
pub fn level_text(name: &str) -> String {
    joy_engine::serde_json::to_string_pretty(&joy_engine::serde_json::json!({
        "version": 1, "name": name, "entities": [{
            "id": "box", "name": "Box", "type": "prop", "tags": [],
            "transform": {"position": [0, 0.5, 0], "rotation": [0, 0, 0], "scale": [1, 1, 1]},
            "components": {"render": {"shape": "box", "color": [0.9, 0.3, 0.1]}, "custom": {"nested": [1, {"label": "retain me"}]}}
        }]
    }))
    .unwrap()
        + "\n"
}

/// An editor over `workspace` with session storage in `storage` (or none).
pub fn editor(workspace: &Path, storage: Option<&Path>, tools: ToolRegistry, project: Option<&str>) -> JoyEditor {
    JoyEditor::new(EditorOptions {
        store: Box::new(ProjectFiles::new(workspace)),
        storage: storage.map(Storage::in_directory),
        tools,
        project: project.map(str::to_owned),
        startup_message: None,
    })
}

/// Logical width of the editor's window in UI tests: a common laptop size.
pub const WIDTH: u32 = 1440;
/// Height of that window.
pub const HEIGHT: u32 = 900;

/// A headless shell for UI tests, or `None` (with a note) without a GPU adapter.
pub fn ui_shell() -> Option<HeadlessShell> {
    HeadlessShell::new_or_skip(HeadlessOptions {
        width: WIDTH,
        height: HEIGHT,
        ..HeadlessOptions::default()
    })
}

/// The editor, driven through its page.
pub type Driver = PageDriver<JoyEditor>;

/// The workspace status line.
pub fn status(driver: &Driver) -> String {
    driver.app.workspace().status().to_owned()
}
