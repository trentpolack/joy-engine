// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The workbench's small dialogs: what an import changed, and the keys and gestures.

use crate::workbench::editor::MaterialEditor;
use joy_engine::development::components;
use joy_engine::development::graph_editor::pan_modifier_label;
use joy_engine::egui::{
    self,
    RichText,
    Ui,
};
use joy_engine::node_graph::GraphIssue;
use joy_engine::runtime::theme::{
    colors,
    layout,
};

const DIALOG_WIDTH: f32 = 560.0;

/// What an import changed: where the document came from, and each place the result can differ.
pub struct ImportReport {
    pub source: &'static str,
    pub issues: Vec<GraphIssue>,
}

impl MaterialEditor {
    /// The import report, while there is one.
    pub(super) fn import_dialog(&mut self, context: &egui::Context) {
        let Some(report) = &self.import_report else { return };
        let modal = egui::Modal::new(self.id.with("import-report")).show(context, |ui| {
            ui.set_width(DIALOG_WIDTH);
            ui.heading(RichText::new(format!("Imported from {}", report.source)).strong());
            components::guidance(
                ui,
                format!(
                    "Every node was converted to its closest Material Lab node. These are the places the result can \
                     differ from {}'s:",
                    report.source
                ),
            );
            ui.add_space(layout::SPACE_SM);
            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                for issue in &report.issues {
                    ui.horizontal_top(|ui| {
                        ui.label(RichText::new("•").color(colors::accent()));
                        ui.add(egui::Label::new(RichText::new(&issue.message).size(layout::TYPE_SM)).wrap());
                    });
                }
            });
            close_button(ui)
        });
        if modal.inner || modal.should_close() {
            self.import_report = None;
        }
    }

    /// The keys and gestures, while asked for.
    pub(super) fn shortcuts_dialog(&mut self, context: &egui::Context) {
        if !self.show_shortcuts {
            return;
        }
        let pan = pan_modifier_label(context.os());
        let pan_and_zoom = format!("Middle- or right-drag, Space-drag, or {pan}-drag · wheel or pinch");
        let rows: [(&str, &str); 13] = [
            ("Start quickly", "Pick an example, or add a Surface (Bricks, Planks, Metal…) and stack Layers on it"),
            ("Add a node", "Right-click, double-click, or Tab in the graph; or drag from the library"),
            ("Connect", "Drag from an output to an input (drop on empty space to add a node)"),
            ("Disconnect", "Drag a wire off an input"),
            ("Select", "Click, Shift-click, or drag a box"),
            ("Pan · zoom the graph", &pan_and_zoom),
            ("Preview a node", "Select it (Follow selection), or P to pin it"),
            ("Duplicate · copy · paste", "Ctrl/Cmd+D · Ctrl/Cmd+C · Ctrl/Cmd+V"),
            ("Delete", "Delete or Backspace"),
            ("Undo · redo", "Ctrl/Cmd+Z · Shift+Ctrl/Cmd+Z"),
            ("Save · open · export", "Ctrl/Cmd+S · Ctrl/Cmd+O · Ctrl/Cmd+E"),
            ("Preview", "Drag to orbit, Shift-drag to turn the lighting, scroll to zoom, double-click or 0 to reset"),
            ("Scripts", "Ctrl/Cmd+Enter applies now; edits apply after a pause when they compile"),
        ];
        let modal = egui::Modal::new(self.id.with("shortcuts")).show(context, |ui| {
            ui.set_width(DIALOG_WIDTH);
            ui.heading(RichText::new("Shortcuts").strong());
            ui.add_space(layout::SPACE_SM);
            egui::Grid::new("shortcuts").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                for (action, keys) in rows {
                    ui.label(RichText::new(action).color(colors::text()).size(layout::TYPE_SM));
                    components::guidance(ui, keys);
                    ui.end_row();
                }
            });
            close_button(ui)
        });
        if modal.inner || modal.should_close() {
            self.show_shortcuts = false;
        }
    }
}

/// A Close button at the dialog's bottom right; whether it was clicked.
fn close_button(ui: &mut Ui) -> bool {
    ui.add_space(layout::SPACE_SM);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.add(components::button("Close")).clicked())
        .inner
}
