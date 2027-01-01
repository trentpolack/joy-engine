// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! [`MaterialLab`]: the tool around one [`MaterialEditor`]. It is an [`App`] with a header, project bar, files, and
//! recovery when it runs in a window of its own, and an [`AuthoringTool`] for Joy Editor tabs, where the editor owns the
//! files and the toolbar.

use crate::constants::MATERIAL_EXTENSION;
use crate::document::{
    MATERIAL_GEN_TITLE,
    MaterialDocument,
    OpenedFrom,
    UNTITLED,
    create_starter_document,
    open_document,
    parse_material_document,
    prune_assets,
    serialize_material_document,
};
use crate::export::names::slug;
use crate::import::joymat::materialgen_file;
use crate::nodes::{
    LabRegistry,
    create_registry,
};
use crate::presets::{
    EXAMPLES,
    Example,
};
use crate::recovery::Recovery;
use crate::workbench::Notice;
use crate::workbench::editor::{
    DocumentFile,
    EXPORT_SHORTCUT,
    LabSession,
    MaterialEditor,
};
use joy_engine::development::graph_editor::undo_buttons;
use joy_engine::development::{
    AuthoringTool,
    FileFilter,
    OpenRequest,
    SaveRequest,
    ToolDocument,
    ToolHosting,
    ToolPreviewState,
    components,
    editor_shell,
};
use joy_engine::egui::{
    self,
    KeyboardShortcut,
    Margin,
    Modifiers,
    RichText,
    Ui,
    UiBuilder,
};
use joy_engine::node_graph::GraphIssue;
use joy_engine::node_graph::io::write_file;
use joy_engine::rendering::PostProcessSettings;
use joy_engine::runtime::theme::{
    self,
    colors,
    layout,
};
use joy_engine::runtime::{
    App,
    AppResult,
    Frame,
    RenderTarget,
    StartContext,
    Storage,
};
use std::path::{
    Path,
    PathBuf,
};
use std::sync::Arc;
use std::sync::atomic::{
    AtomicU64,
    Ordering,
};

/// The tool's name, in its header and on the host's tab.
const TOOL_NAME: &str = "MATERIAL LAB";

/// The tool's version, shown beside its name.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Storage folder for recovery, layout, and preview preferences.
const STORAGE_APPLICATION: &str = "material-lab";

/// Largest document opened, in bytes: a graph is small, but images are embedded in it.
const MAXIMUM_DOCUMENT_BYTES: usize = 64 * 1024 * 1024;

const SAVE_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, egui::Key::S);
const SAVE_AS_SHORTCUT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), egui::Key::S);
const OPEN_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, egui::Key::O);

/// Header and project bar heights, in points, as in the other tool editors.
const HEADER_HEIGHT: f32 = 58.0;
const PROJECT_BAR_HEIGHT: f32 = 46.0;

/// Tells tools apart, so each tab keeps its own widget state.
static NEXT_TOOL: AtomicU64 = AtomicU64::new(0);

/// Something that replaces the document, or closes it.
#[derive(Clone, Debug, PartialEq)]
enum Replacement {
    New,
    Example(&'static Example),
    /// Ask for a file, then open it.
    Choose,
    Open(PathBuf),
    Close,
}

/// The author's answer about unsaved changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Save,
    Discard,
    Cancel,
}

/// MATERIAL LAB: one material, its preview, and the workbench around them.
pub struct MaterialLab {
    editor: MaterialEditor,
    hosting: ToolHosting,
    id: egui::Id,
    storage: Option<Storage>,
    /// Unsaved work kept between sessions (standalone only).
    recovery: Option<Recovery>,
    /// Where Save writes, once the document has a file.
    file: Option<PathBuf>,
    /// What to do once the author has answered for unsaved changes.
    unsaved: Option<Replacement>,
    /// What to do once the save in progress is done.
    after_save: Option<Replacement>,
    /// The text a save dialog was given, so edits made while it was open stay unsaved.
    saving: Option<String>,
    /// The author is done: the window closes.
    exiting: bool,
    themed: bool,
}

impl MaterialLab {
    /// The tool in a window of its own, with recovery and layout preferences in the default storage.
    pub fn new() -> Self {
        Self::with_storage(ToolHosting::Standalone, Some(Storage::new(STORAGE_APPLICATION)))
    }

    /// The tool for Joy Editor: no recovery (the editor owns the files); layout preferences persist.
    pub fn hosted() -> Self {
        let hosting = ToolHosting::Hosted {
            area: egui::Rect::NOTHING,
        };
        Self::with_storage(hosting, Some(Storage::new(STORAGE_APPLICATION)))
    }

    /// The tool with explicit storage (`None` keeps nothing between sessions), for tests and hosts. Standalone it shows
    /// the unsaved work it recovered, or the first example.
    pub fn with_storage(hosting: ToolHosting, storage: Option<Storage>) -> Self {
        let registry = Arc::new(create_registry());
        let standalone = hosting == ToolHosting::Standalone;
        let recovery = storage.clone().filter(|_| standalone).map(Recovery::new);
        let recovered =
            recovery.as_ref().and_then(Recovery::read).and_then(|text| parse_material_document(&text, &registry).ok());
        let has_recovered = recovered.is_some();
        let (document, issues) = match recovered {
            Some(recovered) => recovered,
            None if standalone => (first_example(&registry), Vec::new()),
            None => (create_starter_document(&registry, UNTITLED), Vec::new()),
        };
        let id = egui::Id::new("material-lab").with(NEXT_TOOL.fetch_add(1, Ordering::Relaxed));
        let mut editor = MaterialEditor::new(id, registry, document, issues, storage.clone());
        if has_recovered {
            editor.session.mark_dirty();
            editor.notice = Some(Notice::info("Recovered unsaved work from the last session."));
        }
        MaterialLab {
            editor,
            hosting,
            id,
            storage,
            recovery,
            file: None,
            unsaved: None,
            after_save: None,
            saving: None,
            exiting: false,
            themed: false,
        }
    }

    /// Open a `.materiallab` file, or convert a Joy Material Gen `.joymat`, replacing the document.
    pub fn open_path(&mut self, path: &Path) -> Result<(), String> {
        let text =
            std::fs::read_to_string(path).map_err(|error| format!("Could not read {}: {error}", path.display()))?;
        self.open_text(&text, path)
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Files
    // -----------------------------------------------------------------------------------------------------------------

    fn open_text(&mut self, text: &str, path: &Path) -> Result<(), String> {
        let stem = path.file_stem().and_then(|stem| stem.to_str());
        let (document, issues, from) = open_document(text, stem, self.editor.session.registry())?;
        // Save never writes over the Material Gen file an import came from.
        let file = (from == OpenedFrom::MaterialLab).then(|| path.to_owned());
        self.replace_document(document, issues, from, file);
        Ok(())
    }

    fn replace_document(
        &mut self,
        document: MaterialDocument,
        issues: Vec<GraphIssue>,
        from: OpenedFrom,
        file: Option<PathBuf>,
    ) {
        self.file = file;
        self.editor.load(document, issues, from);
        if let Some(recovery) = &mut self.recovery {
            recovery.clear();
        }
    }

    /// Do `replacement` now, or after asking about unsaved changes.
    fn request(&mut self, replacement: Replacement) {
        if self.editor.session.is_dirty() {
            self.unsaved = Some(replacement);
        } else {
            self.replace(replacement);
        }
    }

    fn replace(&mut self, replacement: Replacement) {
        match replacement {
            Replacement::New => {
                let document = create_starter_document(self.editor.session.registry(), UNTITLED);
                self.replace_document(document, Vec::new(), OpenedFrom::MaterialLab, None);
            }
            Replacement::Example(example) => {
                match parse_material_document(example.text, self.editor.session.registry()) {
                    Ok((document, issues)) => {
                        self.replace_document(document, issues, OpenedFrom::MaterialLab, None);
                    }
                    Err(error) => self.editor.notice = Some(Notice::warning(error.to_string())),
                }
            }
            Replacement::Choose => {
                let imported = materialgen_file::EXTENSION.trim_start_matches('.');
                let filter = FileFilter::new("Material Lab or Joy Material Gen", &[MATERIAL_EXTENSION, imported]);
                let request = OpenRequest::text("Open a material", filter).maximum_bytes(MAXIMUM_DOCUMENT_BYTES);
                self.editor.choose_document(request);
            }
            Replacement::Open(path) => {
                if let Err(message) = self.open_path(&path) {
                    self.editor.notice = Some(Notice::warning(message));
                }
            }
            Replacement::Close => {
                if let Some(recovery) = &mut self.recovery {
                    recovery.clear();
                }
                self.exiting = true;
            }
        }
    }

    /// Save to the document's file, or ask for one.
    fn save(&mut self) {
        let Some(path) = self.file.clone() else {
            self.save_as();
            return;
        };
        match write_file(&path, serialize(self.editor.session.document()).as_bytes()) {
            Ok(()) => self.finish_save(),
            Err(message) => {
                self.after_save = None;
                self.editor.notice = Some(Notice::warning(message));
            }
        }
    }

    fn save_as(&mut self) {
        let text = serialize(self.editor.session.document());
        let name = format!("{}.{MATERIAL_EXTENSION}", slug(self.editor.name()));
        let filter = FileFilter::new("Material Lab", &[MATERIAL_EXTENSION]);
        self.saving = Some(text.clone());
        self.editor.save_document_as(SaveRequest::text("Save material", name, filter, text));
    }

    /// The document is on disk as it is now.
    fn finish_save(&mut self) {
        self.editor.session.mark_saved();
        self.editor.notice = Some(Notice::info(format!("Saved {}.", self.editor.name())));
        if let Some(recovery) = &mut self.recovery {
            recovery.clear();
        }
        if let Some(replacement) = self.after_save.take() {
            self.replace(replacement);
        }
    }

    fn take_file(&mut self, file: DocumentFile) {
        let saving = self.saving.take();
        match file {
            DocumentFile::Opened(file) => {
                let path = file.path.clone().unwrap_or_else(|| PathBuf::from(&file.name));
                let opened = match file.contents.text() {
                    Some(text) => self.open_text(text, &path),
                    None => Err(format!("{} is not a text file.", file.name)),
                };
                if let Err(message) = opened {
                    self.editor.notice = Some(Notice::warning(message));
                }
            }
            DocumentFile::Saved(location) => {
                self.file = Some(PathBuf::from(location));
                // Edits made while the dialog was open aren't in the file.
                if saving.is_some_and(|text| text == serialize(self.editor.session.document())) {
                    self.finish_save();
                } else {
                    self.after_save = None;
                }
            }
            DocumentFile::Cancelled => self.after_save = None,
        }
    }

    /// Dropping a document opens it; the graph takes dropped images itself.
    fn take_dropped_files(&mut self, context: &egui::Context) {
        let dropped = context.input(|input| {
            input.raw.dropped_files.iter().map(|file| file.path().to_path_buf()).find(|path| is_document(path))
        });
        if let Some(path) = dropped {
            self.request(Replacement::Open(path));
        }
    }

    fn file_shortcuts(&mut self, context: &egui::Context) {
        let consume = |shortcut: &KeyboardShortcut| context.input_mut(|input| input.consume_shortcut(shortcut));
        // Save As first: egui matches Save with an extra Shift too.
        if consume(&SAVE_AS_SHORTCUT) {
            self.save_as();
        } else if consume(&SAVE_SHORTCUT) {
            self.save();
        } else if consume(&OPEN_SHORTCUT) {
            self.request(Replacement::Choose);
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Drawing
    // -----------------------------------------------------------------------------------------------------------------

    /// Draw the whole tool inside `area` (logical points).
    fn draw(&mut self, context: &egui::Context, area: egui::Rect) {
        let standalone = self.hosting == ToolHosting::Standalone;
        if !self.themed {
            // A hosting editor owns the theme; standalone, the saved choice applies.
            if standalone {
                editor_shell::restore_theme(context, self.storage.as_ref());
            } else {
                theme::apply_editor(context);
            }
            self.themed = true;
        }
        if let Some(file) = self.editor.poll(context) {
            self.take_file(file);
        }
        let blocked = context.memory(|memory| memory.top_modal_layer().is_some());
        if standalone && !blocked {
            self.file_shortcuts(context);
            self.take_dropped_files(context);
        }
        egui::Area::new(self.id).fixed_pos(area.min).order(egui::Order::Background).fade_in(false).show(
            context,
            |ui| {
                ui.set_clip_rect(area);
                ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
                    if !blocked {
                        self.editor.shortcuts(ui);
                    }
                    if standalone {
                        self.header(ui);
                        self.project_bar(ui);
                    }
                    let warning = self.recovery.as_ref().and_then(Recovery::warning).map(str::to_owned);
                    self.editor.panes(ui, warning.as_deref());
                });
            },
        );
        self.editor.dialogs(context);
        self.unsaved_dialog(context);

        let changed = self.editor.take_changes();
        if let Some(recovery) = &mut self.recovery {
            if changed {
                recovery.document_changed();
            }
            recovery.update(|| serialize(self.editor.session.document()));
        }
    }

    fn header(&mut self, ui: &mut Ui) {
        let frame = egui::Frame::new().fill(colors::panel()).inner_margin(Margin::symmetric(16, 8));
        let shown = egui::Panel::top(self.id.with("header")).exact_size(HEADER_HEIGHT).frame(frame).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                components::app_title(ui, TOOL_NAME, VERSION);
                ui.add_space(layout::SPACE_LG);
                ui.menu_button("VIEW", |ui| {
                    ui.set_min_width(150.0);
                    self.editor.layout_mut().visibility_controls(ui);
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| self.header_actions(ui));
            });
        });
        components::header_rule(ui, shown.response.rect);
    }

    /// The header's actions, right to left.
    fn header_actions(&mut self, ui: &mut Ui) {
        editor_shell::theme_menu(ui, self.storage.as_ref());
        let keys = |ui: &Ui, shortcut: &KeyboardShortcut| ui.ctx().format_shortcut(shortcut);
        if ui.add(components::button("SHORTCUTS")).on_hover_text("Keys and gestures").clicked() {
            self.editor.show_shortcuts = true;
        }
        ui.add_space(layout::SPACE_LG);
        let help = format!("Joy Engine, FORM EDITOR, PNG maps, and MaterialX ({})", keys(ui, &EXPORT_SHORTCUT));
        if ui.add(components::button("EXPORT")).on_hover_text(help).clicked() {
            self.editor.open_export();
        }
        let help = format!("Save ({}; {} to save as)", keys(ui, &SAVE_SHORTCUT), keys(ui, &SAVE_AS_SHORTCUT));
        if ui.add(components::button("SAVE")).on_hover_text(help).clicked() {
            self.save();
        }
        let help = format!("Open a .{MATERIAL_EXTENSION} file ({})", keys(ui, &OPEN_SHORTCUT));
        if ui.add(components::button("OPEN")).on_hover_text(help).clicked() {
            self.request(Replacement::Choose);
        }
        if ui.add(components::button("NEW")).on_hover_text("One Basic surface into the output").clicked() {
            self.request(Replacement::New);
        }
        ui.add_space(layout::SPACE_LG);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            undo_buttons(ui, &mut self.editor.session);
        });
    }

    fn project_bar(&mut self, ui: &mut Ui) {
        let frame = egui::Frame::new().fill(colors::surface()).inner_margin(Margin::symmetric(16, 6));
        egui::Panel::top(self.id.with("project")).exact_size(PROJECT_BAR_HEIGHT).frame(frame).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                components::project_marker(ui);
                self.editor.name_field(ui, 260.0, "Material name");
                if self.editor.session.is_dirty() {
                    // An unsaved-edits dot, as editor tabs show it.
                    let (dot, response) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.0, colors::accent());
                    response.on_hover_text("Unsaved edits");
                }
                let kind = format!("MATERIAL / .{}", MATERIAL_EXTENSION.to_uppercase());
                ui.label(RichText::new(kind).color(colors::muted()).size(layout::TYPE_XS));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(example) = examples_menu(ui) {
                        self.request(Replacement::Example(example));
                    }
                });
            });
        });
    }

    /// Ask before unsaved changes are replaced.
    fn unsaved_dialog(&mut self, context: &egui::Context) {
        let Some(replacement) = self.unsaved.clone() else { return };
        let mut answer = None;
        let modal = egui::Modal::new(self.id.with("unsaved")).show(context, |ui| {
            ui.set_width(380.0);
            ui.heading(RichText::new(format!("Save changes to {}?", self.editor.name())).strong());
            components::guidance(ui, "Your changes will be lost if you don't save them.");
            ui.add_space(layout::SPACE_SM);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(components::primary_button("Save")).clicked() {
                    answer = Some(Answer::Save);
                }
                if ui.add(components::button("Cancel")).clicked() {
                    answer = Some(Answer::Cancel);
                }
                if ui.add(components::danger_button("Don't save")).clicked() {
                    answer = Some(Answer::Discard);
                }
            });
        });
        match answer.or_else(|| modal.should_close().then_some(Answer::Cancel)) {
            Some(Answer::Save) => {
                self.unsaved = None;
                self.after_save = Some(replacement);
                self.save();
            }
            Some(Answer::Discard) => {
                self.unsaved = None;
                self.replace(replacement);
            }
            Some(Answer::Cancel) => self.unsaved = None,
            None => {}
        }
    }
}

impl Default for MaterialLab {
    fn default() -> Self {
        Self::new()
    }
}

impl App for MaterialLab {
    fn start(&mut self, context: &mut StartContext<'_>) -> AppResult {
        self.editor.start(context);
        Ok(())
    }

    fn render(&mut self, _frame: &mut Frame<'_>, target: &mut RenderTarget<'_>) -> AppResult {
        self.editor.render(target);
        Ok(())
    }

    fn ui(&mut self, context: &egui::Context, frame: &mut Frame<'_>) {
        let area = match self.hosting {
            ToolHosting::Hosted {
                area,
            } if area.is_positive() => area,
            _ => context.content_rect(),
        };
        self.draw(context, area);
        if self.exiting {
            frame.request_exit();
        }
    }

    fn close_requested(&mut self) -> bool {
        if !self.editor.session.is_dirty() {
            return true;
        }
        self.unsaved = Some(Replacement::Close);
        false
    }
}

impl AuthoringTool for MaterialLab {
    fn tool_name(&self) -> &'static str {
        TOOL_NAME
    }

    fn document_extensions(&self) -> &'static [&'static str] {
        &[MATERIAL_EXTENSION]
    }

    fn open_document(&mut self, document: ToolDocument) -> Result<(), String> {
        let stem = Path::new(&document.name).file_stem().and_then(|stem| stem.to_str());
        match open_document(&document.contents, stem, self.editor.session.registry())? {
            (document, issues, OpenedFrom::MaterialLab) => {
                self.editor.load(document, issues, OpenedFrom::MaterialLab);
                Ok(())
            }
            // The host would save the converted graph over the original.
            (_, _, OpenedFrom::MaterialGen) => Err(format!(
                "{} is a {MATERIAL_GEN_TITLE} file. Open it in {TOOL_NAME}'s own window and save it as \
                 .{MATERIAL_EXTENSION} first.",
                document.name
            )),
        }
    }

    fn save_document(&mut self, _name: &str) -> Result<String, String> {
        Ok(serialize(self.editor.session.document()))
    }

    fn has_unsaved_changes(&self) -> bool {
        self.editor.session.is_dirty()
    }

    fn mark_saved(&mut self) {
        self.editor.session.mark_saved();
    }

    fn set_hosting(&mut self, hosting: ToolHosting) {
        if matches!(hosting, ToolHosting::Hosted { .. }) {
            self.recovery = None;
        }
        self.hosting = hosting;
    }

    fn toolbar_actions(&mut self, ui: &mut Ui) {
        let session = &mut self.editor.session;
        for (label, step, apply) in [
            ("Undo", session.undo_label().map(str::to_owned), LabSession::undo as fn(&mut LabSession) -> bool),
            ("Redo", session.redo_label().map(str::to_owned), LabSession::redo),
        ] {
            let button = ui.add_enabled_ui(step.is_some(), |ui| editor_shell::quiet_button(ui, label)).inner;
            let help = step.map_or_else(|| label.to_owned(), |step| format!("{label} {step}"));
            if button.on_hover_text(help).clicked() {
                apply(session);
            }
        }
        let export = editor_shell::quiet_button(ui, "Export");
        if export.on_hover_text("Engine material, FORM instance, PNG maps, and MaterialX").clicked() {
            self.editor.open_export();
        }
        let view = editor_shell::quiet_menu_button(ui, "Panes").on_hover_text("Show and hide the tool's panes");
        egui::Popup::menu(&view).show(|ui| {
            ui.set_min_width(150.0);
            self.editor.layout_mut().visibility_controls(ui);
        });
        if editor_shell::quiet_button(ui, "Shortcuts").clicked() {
            self.editor.show_shortcuts = true;
        }
    }

    fn preview_state(&self) -> Option<ToolPreviewState> {
        Some(if self.editor.is_building() {
            ToolPreviewState::Pending
        } else if (self.editor.host.gallery.error_count() > 0) || self.editor.preview.error().is_some() {
            ToolPreviewState::Failed
        } else {
            ToolPreviewState::Current
        })
    }

    fn activated(&mut self, context: &mut StartContext<'_>) {
        // Whatever drew before may have left its own look on the shared renderer.
        context.renderer.set_atmosphere(false);
        context.renderer.set_post_process(PostProcessSettings::DEFAULT);
        let _ = context.renderer.set_scene_effects(None);
    }
}

/// A new material's `.materiallab` text: one Basic surface into the output. Joy Editor starts new files from it.
pub fn starter_document_text(name: &str) -> String {
    serialize_material_document(&create_starter_document(&create_registry(), name))
}

/// What a `.materiallab` file holds: the document without unused assets.
fn serialize(document: &MaterialDocument) -> String {
    serialize_material_document(&prune_assets(document))
}

/// What a first session shows.
fn first_example(registry: &LabRegistry) -> MaterialDocument {
    parse_material_document(EXAMPLES[0].text, registry)
        .map_or_else(|_| create_starter_document(registry, UNTITLED), |(document, _)| document)
}

/// Whether a dropped file is a document the tool opens: its own, or a Joy Material Gen one to convert.
fn is_document(path: &Path) -> bool {
    let imported = materialgen_file::EXTENSION.trim_start_matches('.');
    path.extension()
        .is_some_and(|found| found.eq_ignore_ascii_case(MATERIAL_EXTENSION) || found.eq_ignore_ascii_case(imported))
}

/// The Examples menu; the example chosen this frame.
fn examples_menu(ui: &mut Ui) -> Option<&'static Example> {
    let mut chosen = None;
    let menu = egui::ComboBox::from_id_salt("material-lab-examples").selected_text("Choose an example").width(210.0);
    menu.show_ui(ui, |ui| {
        for example in &EXAMPLES {
            if ui.selectable_label(false, example.name()).clicked() {
                chosen = Some(example);
            }
        }
    });
    ui.label(RichText::new("EXAMPLES").color(colors::text()).size(layout::TYPE_SM));
    chosen
}

#[cfg(test)]
#[path = "tool.test.rs"]
mod tests;
