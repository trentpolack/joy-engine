// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The material's own settings, in the inspector while no single node is selected: name, resolutions, tile size, and
//! seed.

use crate::document::{
    UNTITLED,
    metadata,
};
use crate::export::engine_material::engine_material_name;
use crate::settings::{
    MaterialSettings,
    PREVIEW_RESOLUTIONS,
    RESOLUTIONS,
    TILE_SIZE_MAX,
    TILE_SIZE_MIN,
    format_tile_length,
};
use crate::workbench::editor::MaterialEditor;
use crate::workbench::title_menu;
use joy_engine::development::graph_editor::param_row;
use joy_engine::development::page::{
    PageFields,
    PageNumber,
    PageSeed,
    PageUi,
    TextField,
};
use joy_engine::node_graph::SEED_MAX;

/// How finely dragging the tile size moves it, in meters.
const TILE_SIZE_STEP: f64 = 0.05;

/// The names of the two fields for the material's name: in the project bar, and in the inspector.
pub const NAME_FIELD: &str = "material-name";
const INSPECTOR_NAME_FIELD: &str = "material-name-inspector";

impl MaterialEditor {
    /// A text field called `name` for the material's name, committed with Enter or by leaving it.
    pub fn name_field(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, name: &str) {
        ui.class("material-name");
        let typed = TextField::new(name, self.name()).label("Material name").show(ui, fields);
        if let Some(typed) = typed {
            self.rename(&typed);
        }
    }

    /// The settings, as blocks of the inspector.
    pub(super) fn build_settings(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields) {
        let selected = self.session.selection().len();
        let caption = if selected > 1 { format!("{selected} nodes selected") } else { "Material".to_owned() };
        ui.class("graph-block graph-header").id("material").element("header", |ui| {
            ui.class("material-eyebrow").text(caption);
            self.name_field(ui, fields, INSPECTOR_NAME_FIELD);
            ui.class("hint").text(format!(
                "Exports as the engine material \"{}\". Every node works on one seamless tile; sizes are fractions of \
                 it.",
                engine_material_name(self.name())
            ));
        });

        let settings = *self.session.settings();
        let mut next = settings;
        ui.class("graph-block graph-params").id("material-settings").element("div", |ui| {
            resolution_rows(ui, &mut next);
            tile_and_seed_rows(ui, fields, &mut next);
        });
        if next != settings {
            self.session.change_settings("Change material settings", |stored| *stored = next);
        }

        let texel = format_tile_length(1.0 / f64::from(settings.resolution), settings.tile_size);
        let count = self.session.graph().nodes.len();
        ui.class("graph-block graph-status").id("material-summary").element("footer", |ui| {
            ui.class("hint").text(format!("{texel} per texel at export resolution · {count} nodes"));
        });
    }

    fn rename(&mut self, name: &str) {
        let name = name.trim();
        let name = if name.is_empty() { UNTITLED } else { name };
        if name != self.name() {
            self.session.set_metadata("Rename material", metadata::NAME, Some(name.to_owned()));
        }
    }
}

/// Texels per side, when exporting and while editing.
fn resolution_rows(ui: &mut PageUi<'_>, settings: &mut MaterialSettings) {
    let title = |size: u32| format!("{size} × {size}");
    let help = "Texels per side of the exported maps. Joy Engine embeds each map up to 4 MB: 1024 suits the engine, and \
                2048 fits smoother materials.";
    let name = "export-resolution-setting";
    param_row(ui, name, "Export resolution", Some(help), |ui| {
        title_menu(ui, name, &mut settings.resolution, &RESOLUTIONS, title);
    });
    let help = "Texels per side while editing (never more than the export resolution).";
    let name = "preview-resolution-setting";
    param_row(ui, name, "Preview resolution", Some(help), |ui| {
        title_menu(ui, name, &mut settings.preview_resolution, &PREVIEW_RESOLUTIONS, title);
    });
}

fn tile_and_seed_rows(ui: &mut PageUi<'_>, fields: &mut PageFields, settings: &mut MaterialSettings) {
    let help = "How many meters one tile of this material covers. Shown beside sizes; the maps don't depend on it.";
    param_row(ui, "tile-size", "Tile size", Some(help), |ui| {
        ui.class("row material-tile-size").id("tile").element("div", |ui| {
            PageNumber::new("tile-size", &mut settings.tile_size)
                .range(TILE_SIZE_MIN, TILE_SIZE_MAX)
                .step(TILE_SIZE_STEP)
                .without_slider()
                .show(ui, fields);
            ui.class("hint").text("m");
        });
    });
    let help = "Mixed into every node's own seed: a new seed is a new variation of the whole material.";
    let mut seed = f64::from(settings.seed);
    param_row(ui, "material-seed", "Seed", Some(help), |ui| {
        PageSeed::new("material-seed", &mut seed, 0.0, f64::from(SEED_MAX)).show(ui, fields);
    });
    settings.seed = seed as u32;
}
