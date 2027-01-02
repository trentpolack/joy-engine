// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The workbench's small dialogs: what an import changed, and the keys and gestures.

use crate::workbench::editor::{
    EXPORT_SHORTCUT,
    MaterialEditor,
};
use joy_engine::development::graph_editor::pan_modifier_label;
use joy_engine::development::page::{
    self,
    Action,
    HistoryStep,
    PageUi,
    Shortcut,
};
use joy_engine::node_graph::GraphIssue;

/// What an import changed: where the document came from, and each place the result can differ.
pub struct ImportReport {
    pub source: &'static str,
    pub issues: Vec<GraphIssue>,
}

impl MaterialEditor {
    /// The import report, while there is one.
    pub(super) fn build_import_dialog(&mut self, ui: &mut PageUi<'_>) {
        let Some(report) = &self.import_report else { return };
        let title = format!("Imported from {}", report.source);
        let mut open = true;
        let closed = page::dialog(ui, "material-import", &title, &mut open, |ui| {
            ui.class("hint").text(format!(
                "Every node was converted to its closest Material Lab node. These are the places the result can differ \
                 from {}'s:",
                report.source
            ));
            ui.class("scroll material-issues").id("issues").element("ul", |ui| {
                for (index, issue) in report.issues.iter().enumerate() {
                    ui.id(index).element("li", |ui| ui.text(&issue.message));
                }
            });
            close_row(ui, "close-import")
        });
        if !open || (closed == Some(true)) {
            self.import_report = None;
        }
    }

    /// The keys and gestures, while asked for.
    pub(super) fn build_shortcuts_dialog(&mut self, ui: &mut PageUi<'_>) {
        if !self.show_shortcuts {
            return;
        }
        let pan = pan_modifier_label();
        let keys = |shortcuts: &[Shortcut]| shortcuts.iter().map(Shortcut::to_string).collect::<Vec<_>>().join(" · ");
        let clipboard = keys(&["d", "c", "v"].map(Shortcut::command));
        let history = keys(&[HistoryStep::Undo, HistoryStep::Redo].map(HistoryStep::shortcut));
        let files = keys(&[Shortcut::SAVE, Shortcut::OPEN, EXPORT_SHORTCUT]);
        let scripts = format!("{} applies now; edits apply after a pause when they compile", Shortcut::RUN);
        let pan_and_zoom = format!("Middle- or right-drag, Space-drag, or {pan}-drag · wheel or pinch");
        let rows: [(&str, &str); 13] = [
            ("Start quickly", "Pick an example, or add a Surface (Bricks, Planks, Metal…) and stack Layers on it"),
            ("Add a node", "Right-click, double-click, or Tab in the graph; or drag from the library"),
            ("Connect", "Drag from an output to an input (drop on empty space to add a node)"),
            ("Disconnect", "Drag a wire off an input"),
            ("Select", "Click, Shift-click, or drag a box"),
            ("Pan · zoom the graph", &pan_and_zoom),
            ("Preview a node", "Select it (Follow selection), or P to pin it"),
            ("Duplicate · copy · paste", &clipboard),
            ("Delete", "Delete or Backspace"),
            ("Undo · redo", &history),
            ("Save · open · export", &files),
            ("Preview", "Drag to orbit, Shift-drag to turn the lighting, scroll to zoom, double-click or 0 to reset"),
            ("Scripts", &scripts),
        ];
        let mut open = true;
        let closed = page::dialog(ui, "material-shortcuts", "Shortcuts", &mut open, |ui| {
            ui.class("material-shortcuts").id("keys").element("div", |ui| {
                for (action, keys) in rows {
                    ui.scope(action, |ui| {
                        ui.class("material-shortcut").text(action);
                        ui.class("hint").text(keys);
                    });
                }
            });
            close_row(ui, "close-shortcuts")
        });
        self.show_shortcuts = open && (closed != Some(true));
    }
}

/// A dialog's last row: a Close button called `name`; whether it was pressed.
pub(super) fn close_row(ui: &mut PageUi<'_>, name: &str) -> bool {
    let (_, closed) =
        ui.class("dialog-actions").id("close-row").element("div", |ui| Action::new(name, "Close").clicked(ui));
    closed
}
