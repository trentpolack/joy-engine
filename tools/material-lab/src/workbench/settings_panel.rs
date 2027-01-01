// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The material's own settings, in the inspector while no single node is selected: name, resolutions, tile size, and
//! seed.

use crate::constants::category;
use crate::document::{
    UNTITLED,
    metadata,
};
use crate::export::engine_material::engine_material_name;
use crate::settings::{
    PREVIEW_RESOLUTIONS,
    RESOLUTIONS,
    TILE_SIZE_MAX,
    TILE_SIZE_MIN,
    format_tile_length,
};
use crate::workbench::editor::MaterialEditor;
use crate::workbench::host::category_color;
use joy_engine::development::graph_editor::controls::control_row;
use joy_engine::development::{
    NumberField,
    components,
    seed_control,
};
use joy_engine::egui::{
    self,
    RichText,
    Ui,
};
use joy_engine::node_graph::SEED_MAX;
use joy_engine::runtime::theme::{
    colors,
    layout,
    text_styles,
};

/// How finely dragging the tile size moves it, in meters.
const TILE_SIZE_STEP: f64 = 0.05;

impl MaterialEditor {
    /// A text field for the material's name, committed when it loses focus. `label` names it for screen readers.
    pub fn name_field(&mut self, ui: &mut Ui, width: f32, label: &str) {
        let mut text = self.name_edit.clone().unwrap_or_else(|| self.name().to_owned());
        let font = egui::FontId::new(layout::TYPE_MD, text_styles::strong_family());
        let field =
            ui.add(egui::TextEdit::singleline(&mut text).id(ui.id().with(label)).font(font).desired_width(width));
        field.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, label));
        if field.has_focus() {
            self.name_edit = Some(text);
        } else if field.lost_focus() {
            self.name_edit = None;
            self.rename(&text);
        }
    }

    pub(super) fn settings_panel(&mut self, ui: &mut Ui) {
        let selected = self.session.selection().len();
        let caption = if selected > 1 { format!("{selected} nodes selected") } else { "Material".to_owned() };
        components::caption(ui, &caption, category_color(category::SURFACE));
        ui.add_space(layout::SPACE_XS);
        self.name_field(ui, ui.available_width(), "Material name (inspector)");
        let guidance = format!(
            "Exports as the engine material \"{}\". Every node works on one seamless tile; sizes are fractions of it.",
            engine_material_name(self.name())
        );
        components::guidance(ui, guidance);
        ui.separator();

        let settings = *self.session.settings();
        let mut next = settings;
        let help = "Texels per side of the exported maps. Joy Engine embeds each map up to 4 MB: 1024 suits the \
                    engine, and 2048 fits smoother materials.";
        control_row(ui, "Export resolution", Some(help), |ui| {
            resolution_menu(ui, "export-resolution-setting", &mut next.resolution, &RESOLUTIONS);
        });
        let help = "Texels per side while editing (never more than the export resolution).";
        control_row(ui, "Preview resolution", Some(help), |ui| {
            resolution_menu(ui, "preview-resolution-setting", &mut next.preview_resolution, &PREVIEW_RESOLUTIONS);
        });
        let help = "How many meters one tile of this material covers. Shown beside sizes; the maps don't depend on it.";
        control_row(ui, "Tile size", Some(help), |ui| {
            ui.horizontal(|ui| {
                NumberField::new("tile-size", &mut next.tile_size)
                    .range(TILE_SIZE_MIN, TILE_SIZE_MAX)
                    .step(TILE_SIZE_STEP)
                    .label("Tile size")
                    .show(ui, &mut self.drafts);
                components::field_title(ui, "m");
            });
        });
        let help = "Mixed into every node's own seed: a new seed is a new variation of the whole material.";
        let mut seed = f64::from(settings.seed);
        control_row(ui, "Seed", Some(help), |ui| {
            seed_control(ui, "material-seed", &mut seed, 0.0, f64::from(SEED_MAX), &mut self.drafts);
        });
        next.seed = seed as u32;
        if next != settings {
            self.session.change_settings("Change material settings", |stored| *stored = next);
        }

        let texel = format_tile_length(1.0 / f64::from(settings.resolution), settings.tile_size);
        let count = self.session.graph().nodes.len();
        let summary = format!("{texel} per texel at export resolution · {count} nodes");
        ui.label(RichText::new(summary).color(colors::muted()).size(layout::TYPE_SM));
    }

    fn rename(&mut self, name: &str) {
        let name = name.trim();
        let name = if name.is_empty() { UNTITLED } else { name };
        if name != self.name() {
            self.session.set_metadata("Rename material", metadata::NAME, Some(name.to_owned()));
        }
    }
}

fn resolution_menu(ui: &mut Ui, id: &str, current: &mut u32, options: &[u32]) {
    let title = |size: u32| format!("{size} × {size}");
    egui::ComboBox::from_id_salt(id).selected_text(title(*current)).width(ui.available_width()).show_ui(ui, |ui| {
        for size in options {
            ui.selectable_value(current, *size, title(*size));
        }
    });
}
