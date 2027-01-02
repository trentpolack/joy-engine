// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The workbench's page: the header, project bar, and the Script, Preview, and Inspector panes with their dialogs, built
//! from page controls every frame. The script editor and the preview draw in spaces the page leaves for them.

use joy_engine::development::page::{
    self,
    Action,
    DialogChoice,
    PageFields,
    PageUi,
    Tone,
    icons,
};
use joy_engine::development::{
    FileFilter,
    OpenRequest,
    SaveRequest,
    ToolHosting,
};
use joy_engine::egui;
use joy_engine::game_ui::Selected;

use super::{
    FilePurpose,
    FormEditor,
    MAXIMUM_MATERIALX_BYTES,
    VERSION,
};
use crate::artifact_dialog::ArtifactKind;
use crate::constants::ViewMode;
use crate::material_controls::MaterialAction;
use crate::materialx::export_materialx;
use crate::output_inspector::{
    attribute_panel,
    result_toolbar,
};
use crate::page_controls::pressed_backdrop;
use crate::parameter_controls::{
    ParameterAction,
    ParameterContext,
};
use crate::parameter_values::MAXIMUM_GLB_BYTES;
use crate::script_guide::{
    RECIPES,
    append_recipe,
};
use crate::session::{
    PreviewState,
    StatusState,
    group_thousands,
};
use crate::variant_controls::VariantAction;
use crate::workspace_layout::{
    InspectorTab,
    inspector_tabs,
    view_menu,
};

/// Product name shown in the standalone header.
const PRODUCT_NAME: &str = "FORM EDITOR";

/// What the script's text area is called.
const SCRIPT: &str = "form-script";
/// The space the page leaves for the preview.
const VIEWPORT_SLOT: &str = "form-viewport";

/// The replacement confirmation's name on the page.
const REPLACE_DIALOG: &str = "confirm-replace";

/// Below this preview width, the help line keeps only the two gestures an author needs first.
const COMPACT_PREVIEW_WIDTH: f32 = 540.0;

/// Point marker sizes and the slider's step.
const POINT_SIZES: std::ops::RangeInclusive<f32> = 1.0..=6.0;
const POINT_SIZE_STEP: f32 = 0.5;

/// What the statistics show before the first accepted build.
const NO_VALUE: &str = "—";

impl FormEditor {
    /// Build the standalone header: the product, the View menu, file actions, documentation, and the theme.
    pub(super) fn build_header(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, context: &egui::Context) {
        page::element(ui, "header", "form-header bar", "form-header", |ui| {
            ui.class("form-product").element("h1", |ui| ui.text(PRODUCT_NAME));
            ui.class("form-version").text(VERSION);
            view_menu(ui, fields, &mut self.layout);
            ui.class("spread").element("div", |_| {});

            let open = Action::new("open", "OPEN").tip("Open a .form script or .forminst instance (Ctrl/Command+O)");
            if open.clicked(ui) {
                self.choose_document();
            }
            let save = Action::new("save", "SAVE").tip("Save a FORM script or FORM instance (Ctrl/Command+S)");
            if save.clicked(ui) {
                self.artifact.open(ArtifactKind::Save, &self.document_stem());
            }
            self.build_shared_actions(ui);
            page::theme_menu(ui, "theme-menu", context, self.theme_storage.as_ref());
        });
    }

    /// Export and the documentation pages, which a host leaves to the tool.
    fn build_shared_actions(&mut self, ui: &mut PageUi<'_>) {
        if Action::new("export", "EXPORT").enabled(self.session.data().is_some()).clicked(ui) {
            self.artifact.open(ArtifactKind::Export, &self.document_stem());
        }
        ui.class("form-rule").id("actions-rule").element("div", |_| {});
        if Action::new("recipes", "RECIPES").tip("Append a recipe to the script").clicked(ui) {
            self.reference.open_recipes();
        }
        if Action::new("script-reference", "REFERENCE").tip("FORM SCRIPT language reference").clicked(ui) {
            self.reference.open();
        }
    }

    /// Build the project bar, the three panes, and the dialogs over them.
    pub(super) fn build_workbench(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields) {
        if std::mem::take(&mut self.drafts_replaced) {
            fields.clear();
        }
        page::element(ui, "div", "form-editor", "form-editor", |ui| {
            self.build_project_bar(ui, fields);

            self.viewport_rect = None;
            // The panes change the rest of the tool while the layout holds them, so the layout works on its own copy.
            let mut layout = self.layout.clone();
            layout.build(
                ui,
                fields,
                self,
                |ui, fields, tool| tool.build_script_pane(ui, fields),
                |ui, _, tool| tool.build_preview_pane(ui),
                |ui, fields, tool| tool.build_inspector_pane(ui, fields),
            );
            self.layout = layout;
        });
        self.build_dialogs(ui, fields);
        self.drafts = fields.require_valid();
    }

    /// The open file, what kind of document it is, and the Examples. Hosted, it also holds what the header would.
    fn build_project_bar(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields) {
        let standalone = self.hosting == ToolHosting::Standalone;
        page::element(ui, "div", "form-project-bar bar", "form-project-bar", |ui| {
            if !standalone {
                view_menu(ui, fields, &mut self.layout);
                ui.class("form-rule").id("view-rule").element("div", |_| {});
            }
            // The display name lives in the script's `project` line; the file name is what the author opened.
            ui.class("form-marker").id("marker").element("i", |_| {});
            let file_name = self.document_file_name();
            let name = page::label(ui, "form-file-name", "form-file-name", &file_name);
            let path = self.session.document_path();
            let location = if path.is_empty() { file_name.as_str() } else { path };
            let has_edits = self.session.has_edits();
            ui.tooltip(&name, &if has_edits { format!("{location} · unsaved edits") } else { location.to_owned() });
            if has_edits {
                // An unsaved-edits dot, as editor tabs show it.
                ui.class("form-unsaved").id("unsaved").element("i", |_| {});
            }
            ui.class("form-document-kind").id("kind").text(super::document_kind(&file_name));
            if standalone && let Some((text, title)) = self.session.save_state() {
                let state = page::label(ui, "form-save-state", "form-save-state", text);
                if !title.is_empty() {
                    ui.tooltip(&state, title);
                }
            }
            ui.class("spread").id("space").element("div", |_| {});
            self.build_examples(ui);
            if !standalone {
                ui.class("form-rule").id("examples-rule").element("div", |_| {});
                self.build_shared_actions(ui);
            }
        });
    }

    /// The Examples drop-down, grouped by folder.
    fn build_examples(&mut self, ui: &mut PageUi<'_>) {
        ui.class("form-examples-label").id("examples-label").text("EXAMPLES");
        let mut chosen = None;
        page::element(ui, "div", "joy-select form-examples", "examples", |ui| {
            ui.combo_with("##examples", "Choose an example", |ui| {
                let mut folder = "";
                for asset in &self.assets {
                    if asset.folder != folder {
                        folder = &asset.folder;
                        ui.class("caption").id(("folder", folder)).text(folder);
                    }
                    let option = ui.id(&asset.path).option(&asset.filename, Selected::No);
                    page::name_element(ui, &option, &format!("example:{}", asset.path));
                    ui.tooltip(&option, &asset.path);
                    if option.clicked() {
                        chosen = Some(asset.path.clone());
                    }
                }
            });
        });
        if let Some(path) = chosen
            && let Err(error) = self.open_example(&path)
        {
            self.session.set_status(error, StatusState::Error);
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Script
    // -----------------------------------------------------------------------------------------------------------------

    fn build_script_pane(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields) {
        page::panel_heading(ui, Some("01"), "Script", |ui| {
            // A hosting editor shows Run and Live in its toolbar.
            if self.hosting == ToolHosting::Standalone {
                self.build_run_controls(ui);
            }
        });
        let response = self.editor.show(ui, fields, SCRIPT, &mut self.session.source);
        if response.changed {
            self.session.source_changed();
        }
        if response.run_requested {
            self.session.compile();
        }

        // The build status (with Go to error when a diagnostic has a location) and the cursor's position.
        let status = self.session.status().clone();
        let tone = match status.state {
            StatusState::Ready => "form-status bar good",
            StatusState::Busy => "form-status bar pending",
            StatusState::Error => "form-status bar problem",
        };
        page::element(ui, "footer", tone, "form-status", |ui| {
            let message = page::label(ui, "form-status-message", "form-status-message", &status.message);
            ui.tooltip(&message, &status.message);
            if let Some((line, _column)) = self.session.error_location() {
                let tip = format!("Move the cursor to line {line}");
                if Action::new("go-to-error", "Go to error").tone(Tone::Danger).tip(&tip).clicked(ui) {
                    self.editor.go_to_line(line);
                }
            }
            let cursor = format!("Ln {}, Col {}", response.line, response.column);
            page::label(ui, "form-mono", "form-cursor", &cursor);
        });
    }

    /// Run and Live: in the script's heading standalone, and in the host's toolbar otherwise.
    pub(super) fn build_run_controls(&mut self, ui: &mut PageUi<'_>) {
        let mut live = self.session.live();
        let (control, changed) =
            ui.id("live-control").element("div", |ui| page::checkbox(ui, "live", "Live", &mut live));
        ui.tooltip(&control, "Rebuild as you type");
        if changed {
            self.session.set_live(live);
        }
        if Action::new("run", "Run").icon(icons::PLAY).tip("Build now (Ctrl/Command+Enter)").clicked(ui) {
            self.session.compile();
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Preview
    // -----------------------------------------------------------------------------------------------------------------

    fn build_preview_pane(&mut self, ui: &mut PageUi<'_>) {
        self.build_preview_heading(ui);
        if let Some(error) = result_toolbar(ui, &mut self.inspection, &mut self.viewport) {
            self.gpu_error = Some(error);
        }
        ui.class("form-viewport-area").id("viewport-area").element("div", |ui| {
            self.viewport_rect = page::slot(ui, VIEWPORT_SLOT);
            self.build_viewport_overlays(ui);
        });
        self.build_display_options(ui);
        attribute_panel(ui, &mut self.inspection, &mut self.viewport, &mut self.attributes_open);
        self.build_statistics(ui);
    }

    fn build_preview_heading(&mut self, ui: &mut PageUi<'_>) {
        page::element(ui, "header", "panel-heading form-preview-heading", "preview-heading", |ui| {
            ui.class("form-preview-title").element("div", |ui| {
                ui.class("panel-title").element("h2", |ui| {
                    ui.class("panel-number").text("02");
                    ui.text("Preview");
                });
                let tone = match self.session.preview_state() {
                    PreviewState::Accepted => "form-preview-state good",
                    PreviewState::Pending => "form-preview-state",
                    PreviewState::Failed => "form-preview-state problem",
                };
                let state = page::label(ui, tone, "form-preview-state", self.session.preview_text());
                ui.tooltip(&state, self.session.preview_text());
            });
            ui.class("panel-actions").element("div", |ui| {
                for (name, label, mode) in
                    [("shaded", "Shaded", ViewMode::Shaded), ("points", "Points", ViewMode::Points)]
                {
                    ui.class("form-mode");
                    if page::toggle(ui, name, label, self.viewport.mode == mode) {
                        self.viewport.set_mode(mode);
                    }
                }
                if Action::new("frame", "Frame").shortcut("F").tip("Frame all geometry").clicked(ui) {
                    self.viewport.frame();
                }
                if Action::new("reset-camera", "Reset").shortcut("0").tip("Reset camera").clicked(ui) {
                    self.viewport.reset_camera();
                }
            });
        });
    }

    /// The study's title, the axes, the gestures, and the preview error, drawn over the preview.
    fn build_viewport_overlays(&mut self, ui: &mut PageUi<'_>) {
        if self.project_info {
            let project = self.session.project();
            let text = |key: &str| project.and_then(|project| project.get(key)).and_then(|value| value.as_str());
            let title =
                text("title").map_or_else(|| self.session.name.to_uppercase(), |title| title.replace('\n', " "));
            let info = text("info").unwrap_or("PROCEDURAL STUDY").to_owned();
            page::element(ui, "div", "form-title-card bar", "form-title-card", |ui| {
                let classes = if self.title_open { "form-title open" } else { "form-title" };
                let (heading, ()) = page::element(ui, "button", classes, "form-title", |ui| {
                    ui.class("form-triangle").element("i", |_| {});
                    ui.text(&title);
                });
                page::set_attribute(
                    ui,
                    heading.node(),
                    "aria-expanded",
                    Some(if self.title_open { "true" } else { "false" }),
                );
                if heading.clicked() {
                    self.title_open = !self.title_open;
                }
                if self.title_open {
                    page::label(ui, "form-title-info", "form-title-info", &info);
                }
            });
        }
        ui.class("form-axes").id("axes").element("div", |ui| {
            ui.class("form-axis-y").text("Y ↑");
            ui.class("form-axis-z").text("Z ↙");
            ui.class("form-axis-x").text("X →");
        });
        let compact = self.viewport_rect.is_some_and(|rect| rect.width() < COMPACT_PREVIEW_WIDTH);
        let help = if compact {
            "DRAG TO ORBIT · SCROLL TO ZOOM"
        } else {
            "DRAG TO ORBIT  ·  SHIFT + DRAG TO PAN  ·  SCROLL TO ZOOM  ·  CLICK TO INSPECT"
        };
        ui.class("form-viewport-help").id("help").element("div", |ui| ui.element("span", |ui| ui.text(help)));
        if let Some(error) = &self.gpu_error {
            page::label(ui, "form-viewport-error", "form-viewport-error", error);
        }
    }

    /// What the preview shows besides the geometry, and the backend that draws it.
    fn build_display_options(&mut self, ui: &mut PageUi<'_>) {
        page::element(ui, "div", "form-toolbar form-display bar", "form-display", |ui| {
            page::checkbox(ui, "project-info", "Project info", &mut self.project_info);
            let (grid, _) = ui.id("grid").element("div", |ui| {
                page::checkbox(ui, "line-grid", "Line grid", &mut self.viewport.show_grid);
            });
            ui.tooltip(
                &grid,
                "Editor-only line grid; minor spacing follows 1/2/5 world units, major lines mark five divisions",
            );
            ui.class("field-label").id("point-size-label").text("Point Size");
            let (size, _) = page::element(ui, "div", "form-point-size", "point-size", |ui| {
                let mut size = self.viewport.point_size;
                let slider = ui.class("lab-range").id("slider").slider("Point size", &mut size, POINT_SIZES);
                if slider.changed() {
                    // An arrow key moves less than a step, so it takes the next one in its direction.
                    let steps = (size - self.viewport.point_size) / POINT_SIZE_STEP;
                    let steps = if steps.abs() < 1.0 && !slider.held() { steps.signum() } else { steps.round() };
                    let size = self.viewport.point_size + (steps * POINT_SIZE_STEP);
                    self.viewport.point_size = size.clamp(*POINT_SIZES.start(), *POINT_SIZES.end());
                }
            });
            ui.tooltip(&size, "Point size");
            page::label(ui, "form-backend", "form-backend", &self.backend);
        });
    }

    /// What the last accepted build made.
    fn build_statistics(&mut self, ui: &mut PageUi<'_>) {
        let statistics = self.session.statistics();
        let has_data = self.session.data().is_some();
        let points_tip = if self.viewport.mode == ViewMode::Points {
            "Point preview samples at most 40,000 markers. Exports contain every point."
        } else {
            "Total points in the accepted build."
        };
        let payload_tip = "Numeric geometry payload, excluding array overhead, preview buffers, and exports";
        let values = [
            ("Generation Time", format!("{:.1} ms", statistics.milliseconds), None),
            ("Data Size", format!("{:.1} KiB", statistics.data_bytes as f64 / 1024.0), Some(payload_tip)),
            ("Vertices", group_thousands(statistics.vertices), None),
            ("Polygons", group_thousands(statistics.triangles), None),
            ("Points", group_thousands(statistics.points), Some(points_tip)),
        ];
        page::element(ui, "footer", "form-statistics bar", "form-statistics", |ui| {
            for (label, value, tip) in values {
                let (statistic, ()) = ui.class("form-statistic").id(label).element("span", |ui| {
                    ui.text(format!("{label}:"));
                    ui.class("form-statistic-value").text(if has_data { value.as_str() } else { NO_VALUE });
                });
                if let Some(tip) = tip {
                    ui.tooltip(&statistic, tip);
                }
            }
        });
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Inspector
    // -----------------------------------------------------------------------------------------------------------------

    fn build_inspector_pane(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields) {
        page::panel_heading(ui, Some("03"), "Inspector", |ui| {
            if self.tab != InspectorTab::Parameters {
                return;
            }
            let reset = Action::new("reset-params", "Reset params")
                .tone(Tone::Accent)
                .tip("Restore all parameter defaults; materials and preview lighting are unchanged");
            if reset.clicked(ui) {
                fields.clear();
                self.session.reset_parameters();
            }
        });
        inspector_tabs(ui, fields, &mut self.tab);
        // Each tab keeps its own scroll position.
        let tab = self.tab;
        ui.class("form-inspector scroll").id(tab.label()).element("div", |ui| match tab {
            InspectorTab::Parameters => self.build_parameters_tab(ui, fields),
            InspectorTab::Variants => self.build_variants_tab(ui, fields),
            InspectorTab::Materials => self.build_materials_tab(ui, fields),
            InspectorTab::Lighting => {
                let current = self.viewport.lighting();
                if let Some(next) = self.lighting.build(ui, fields, current)
                    && let Err(error) = self.viewport.set_lighting(next)
                {
                    self.lighting.message = error;
                }
            }
        });
    }

    fn build_parameters_tab(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields) {
        let context = ParameterContext {
            signature: self.session.parameter_signature(),
            overridden: self.session.overrides().keys().cloned().collect(),
            can_undo: self.session.can_undo_properties(),
            can_redo: self.session.can_redo_properties(),
            guidance: self.override_guidance(),
        };
        let actions = self.parameters.build(ui, fields, self.session.parameters_mut(), context);
        for action in actions {
            match action {
                ParameterAction::Set {
                    name,
                    value,
                    commit,
                } => {
                    self.session.set_override(&name, Some(value));
                    if commit {
                        self.session.commit_properties();
                    }
                }
                ParameterAction::SetMesh {
                    name,
                    value,
                } => {
                    self.parameters.messages.remove(&name);
                    self.session.set_override(&name, Some(value));
                }
                ParameterAction::Reset(name) => {
                    self.parameters.messages.remove(&name);
                    self.session.reset_parameter(&name);
                }
                ParameterAction::ImportMesh(name) => {
                    let request = OpenRequest::binary("Import GLB geometry", FileFilter::new("GLB", &["glb"]))
                        .maximum_bytes(MAXIMUM_GLB_BYTES);
                    let started = self.dialogs.open(request);
                    self.parameters.messages.insert(name.clone(), "Reading geometry…".into());
                    self.start_file(FilePurpose::ImportMesh(name), started);
                }
                ParameterAction::Undo => {
                    fields.clear();
                    self.session.undo_properties();
                }
                ParameterAction::Redo => {
                    fields.clear();
                    self.session.redo_properties();
                }
            }
        }
    }

    /// What saving keeps of inspector overrides in this hosting mode.
    fn override_guidance(&self) -> &'static str {
        match (self.hosting, self.raw_form) {
            (ToolHosting::Standalone, _) => {
                "Save a .form script, or choose .forminst to keep overrides, materials, and variants. Browser recovery \
                 stays in this browser."
            }
            (_, true) => {
                "Parameter overrides are temporary. Save writes script source only; exports use the accepted preview."
            }
            (_, false) => {
                "Parameter overrides and materials are saved in this FORM instance. Exports use the accepted preview."
            }
        }
    }

    fn build_variants_tab(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields) {
        let Some(action) = self.variants.build(ui, self.session.variants()) else {
            return;
        };
        let result = match action {
            VariantAction::Save(name) => self.session.save_variant(&name).map(|index| {
                self.variants.selected = index;
                "Variant saved. Changes to current controls will not alter it.".to_owned()
            }),
            VariantAction::Apply(index) => {
                let ready = fields.require_valid();
                ready.and_then(|()| self.session.apply_variant(index)).map(|name| {
                    fields.clear();
                    format!("Applied {name}. Parameters removed from the script are ignored.")
                })
            }
            VariantAction::Rename(index, name) => {
                self.session.rename_variant(index, &name).map(|()| "Variant renamed.".to_owned())
            }
            VariantAction::Delete(index) => self.session.delete_variant(index).map(|()| {
                self.variants.selected = 0;
                "Variant deleted. Current parameters are unchanged.".to_owned()
            }),
        };
        self.variants.status = match result {
            Ok(message) | Err(message) => message,
        };
    }

    fn build_materials_tab(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields) {
        let materials = self.session.materials().to_vec();
        for action in self.materials.build(ui, fields, &materials) {
            match action {
                MaterialAction::SetMaterials(materials) => self.session.set_materials(materials),
                MaterialAction::ChooseTexture {
                    material,
                    field,
                } => {
                    let request = OpenRequest::binary(
                        "Choose texture",
                        FileFilter::new("Images", &["png", "jpg", "jpeg", "webp"]),
                    )
                    .maximum_bytes(joy_engine::form::DOCUMENT_TEXTURE_BYTES);
                    let started = self.dialogs.open(request);
                    self.start_file(
                        FilePurpose::ChooseTexture {
                            material,
                            field,
                        },
                        started,
                    );
                }
                MaterialAction::ImportMaterialX => {
                    let request =
                        OpenRequest::binary("Import MaterialX", FileFilter::new("MaterialX", &["mtlx", "xml"]))
                            .maximum_bytes(MAXIMUM_MATERIALX_BYTES);
                    let started = self.dialogs.open(request);
                    self.start_file(FilePurpose::ImportMaterialX, started);
                }
                MaterialAction::ExportMaterialX => match export_materialx(self.session.materials()) {
                    Ok(text) => {
                        let request = SaveRequest::text(
                            "Export MaterialX",
                            "form-editor-materials.mtlx",
                            FileFilter::new("MaterialX", &["mtlx"]),
                            text,
                        );
                        let started = self.dialogs.save(request);
                        self.start_file(FilePurpose::ExportMaterialX, started);
                    }
                    Err(error) => self.materials.message = error.0,
                },
            }
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Dialogs
    // -----------------------------------------------------------------------------------------------------------------

    /// Whether a dialog covers the workbench.
    pub(super) fn has_dialog(&self) -> bool {
        self.artifact.is_open() || self.reference.is_open() || self.replacement.is_some()
    }

    fn build_dialogs(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields) {
        if let Some(request) = self.artifact.build(ui, fields, self.session.export_note()) {
            self.write_artifact(request);
        }
        if let Some(index) = self.reference.build(ui, fields) {
            let appended = append_recipe(&self.session.source, &RECIPES[index]);
            self.session.source = appended.source;
            self.session.source_changed();
            self.editor.request_focus();
        }
        let prompt = self.replacement.as_ref().map(|replacement| replacement.prompt);
        let mut open = prompt.is_some();
        let choice = page::dialog(ui, REPLACE_DIALOG, "Replace this study?", &mut open, |ui| {
            ui.class("form-prompt").element("p", |ui| ui.text(prompt.unwrap_or_default()));
            page::dialog_actions(ui, REPLACE_DIALOG, "Replace", Tone::Primary)
        });
        if prompt.is_none() {
            return;
        }
        match choice.flatten() {
            Some(DialogChoice::Confirmed) => self.confirm_replacement(true),
            Some(DialogChoice::Cancelled) => self.confirm_replacement(false),
            None if !open || pressed_backdrop(ui, fields, REPLACE_DIALOG) => self.confirm_replacement(false),
            None => {}
        }
    }
}
