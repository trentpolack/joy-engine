// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! [`MaterialLab`]: the tool around one [`MaterialEditor`]. It is an [`App`] with a page, header, project bar, files, and
//! recovery when it runs in a window of its own, and an [`AuthoringTool`] for Joy Editor tabs, where the editor owns the
//! page, the files, and the toolbar.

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
use crate::workbench::editor::{
    DocumentFile,
    EXPORT_SHORTCUT,
    LabSession,
    MaterialEditor,
};
use crate::workbench::{
    NAME_FIELD,
    Notice,
};
use joy_engine::development::page::{
    self,
    Action,
    EditorPage,
    PageFields,
    PageUi,
    Tone,
};
use joy_engine::development::{
    AuthoringTool,
    FileFilter,
    MaximizeMode,
    OpenRequest,
    PaneLimits,
    PanelLayout,
    PanelLayoutOptions,
    SaveRequest,
    ToolDocument,
    ToolHosting,
    ToolPreviewState,
    editor_shell,
};
use joy_engine::egui::{
    self,
    KeyboardShortcut,
    Modifiers,
};
use joy_engine::game_ui::GamePage;
use joy_engine::node_graph::GraphIssue;
use joy_engine::node_graph::io::write_file;
use joy_engine::rendering::PostProcessSettings;
use joy_engine::runtime::theme;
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

/// The tool's part of the page's style sheet.
const STYLES: &str = include_str!("../assets/material-lab.css");

/// Storage key of the pane widths. Stable, so saved layouts keep loading.
const PANEL_STORAGE_KEY: &str = "joy-editor-panels-material-v1";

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
    /// The panes' widths and visibility.
    layout: PanelLayout,
    /// The tool's own page (standalone only); a host builds its panels into the host's.
    page: Option<EditorPage>,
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
            layout: create_layout(storage.clone()),
            page: standalone.then(|| EditorPage::new(&[STYLES])),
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

    /// Keep the tool current and drawn: take in answers and keys, build the page if it is the tool's own, and fill the
    /// slots in it. `area` is the tool's part of the window, in logical points.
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
        let blocked = self.unsaved.is_some() || self.editor.is_dialog_open();
        if blocked {
            // A dialog has the keyboard: keys it leaves must not reach the graph under it.
            context.memory_mut(egui::Memory::stop_text_input);
        } else if standalone {
            self.file_shortcuts(context);
            self.take_dropped_files(context);
        }
        if let Some(mut page) = self.page.take() {
            page.build(|ui, fields| self.build_window(ui, fields, context));
            self.page = Some(page);
        }
        egui::Area::new(self.id).fixed_pos(area.min).order(egui::Order::Background).fade_in(false).show(
            context,
            |ui| {
                ui.set_clip_rect(area);
                if !blocked {
                    self.editor.shortcuts(ui);
                }
                self.editor.draw(ui);
            },
        );

        let changed = self.editor.take_changes();
        if let Some(recovery) = &mut self.recovery {
            if changed {
                recovery.document_changed();
            }
            recovery.update(|| serialize(self.editor.session.document()));
        }
    }

    /// Everything a window of the tool's own shows.
    fn build_window(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, context: &egui::Context) {
        self.editor.begin_page(ui, fields);
        self.build_header(ui, fields, context);
        self.build_project_bar(ui, fields);
        self.build_workbench(ui, fields, context);
        self.build_unsaved_dialog(ui);
    }

    /// The panes, the status bar, and the editor's dialogs, wherever the tool runs.
    fn build_workbench(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, context: &egui::Context) {
        ui.class("material-lab").id("material-lab").element("div", |ui| {
            self.layout.build(
                ui,
                fields,
                &mut self.editor,
                |ui, fields, editor| editor.build_nodes_pane(ui, fields),
                |ui, _, editor| editor.build_graph_pane(ui),
                |ui, fields, editor| editor.build_side_pane(ui, fields),
            );
            let warning = self.recovery.as_ref().and_then(Recovery::warning).map(str::to_owned);
            self.editor.build_status_bar(ui, warning.as_deref());
            self.editor.build_dialogs(ui, context);
        });
    }

    fn build_header(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, context: &egui::Context) {
        ui.class("bar material-header").id("material-header").element("header", |ui| {
            ui.class("material-title").element("h1", |ui| ui.text(TOOL_NAME));
            ui.class("material-version").text(VERSION);
            self.build_toolbar(ui, fields, context);
            ui.class("spread").id("space").element("i", |_| {});
            let keys = |shortcut: &KeyboardShortcut| context.format_shortcut(shortcut);
            if Action::new("new", "New").tip("One Basic surface into the output").clicked(ui) {
                self.request(Replacement::New);
            }
            let tip = format!("Open a .{MATERIAL_EXTENSION} file ({})", keys(&OPEN_SHORTCUT));
            if Action::new("open", "Open").tip(&tip).clicked(ui) {
                self.request(Replacement::Choose);
            }
            let tip = format!("Save ({}; {} to save as)", keys(&SAVE_SHORTCUT), keys(&SAVE_AS_SHORTCUT));
            if Action::new("save", "Save").tip(&tip).clicked(ui) {
                self.save();
            }
            page::theme_menu(ui, "theme", context, self.storage.as_ref());
        });
    }

    fn build_project_bar(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields) {
        ui.class("bar material-project").id("material-project").element("div", |ui| {
            ui.class("material-marker").id("marker").element("i", |_| {});
            self.editor.name_field(ui, fields, NAME_FIELD);
            if self.editor.session.is_dirty() {
                // An unsaved-edits dot, as editor tabs show it.
                let (dot, ()) = page::element(ui, "i", "material-unsaved", "unsaved-dot", |_| {});
                ui.tooltip(&dot, "Unsaved edits");
            }
            ui.class("code").text(format!("MATERIAL / .{}", MATERIAL_EXTENSION.to_uppercase()));
            ui.class("spread").id("space").element("i", |_| {});
            ui.class("caption").text("Examples");
            let names: Vec<String> = EXAMPLES.iter().map(Example::name).collect();
            let options = names.iter().map(|name| (name.as_str(), name.as_str()));
            let chosen = page::choice(ui, "examples", "Choose an example", options);
            if let Some(example) = chosen.and_then(|name| EXAMPLES.iter().find(|example| example.name() == name)) {
                self.request(Replacement::Example(example));
            }
        });
    }

    /// Ask before unsaved changes are replaced.
    fn build_unsaved_dialog(&mut self, ui: &mut PageUi<'_>) {
        let Some(replacement) = self.unsaved.clone() else { return };
        let mut open = true;
        let title = format!("Save changes to {}?", self.editor.name());
        let answer = page::dialog(ui, "unsaved", &title, &mut open, |ui| {
            ui.class("hint").text("Your changes will be lost if you don't save them.");
            let (_, answer) = ui.class("dialog-actions").id("answers").element("div", |ui| {
                let mut answer = None;
                for (name, label, tone, choice) in [
                    ("unsaved-discard", "Don't save", Tone::Danger, Answer::Discard),
                    ("unsaved-cancel", "Cancel", Tone::Normal, Answer::Cancel),
                    ("unsaved-save", "Save", Tone::Primary, Answer::Save),
                ] {
                    if Action::new(name, label).tone(tone).clicked(ui) {
                        answer = Some(choice);
                    }
                }
                answer
            });
            answer
        });
        match answer.flatten().or_else(|| (!open).then_some(Answer::Cancel)) {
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

    fn game_page(&mut self) -> Option<&mut GamePage> {
        self.page.as_mut().map(EditorPage::page)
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
            self.page = None;
        }
        self.hosting = hosting;
    }

    fn page_styles(&self) -> &'static str {
        STYLES
    }

    fn build_toolbar(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, context: &egui::Context) {
        let session = &mut self.editor.session;
        for (name, label, step, apply) in [
            ("undo", "Undo", session.undo_label().map(str::to_owned), LabSession::undo as fn(&mut LabSession) -> bool),
            ("redo", "Redo", session.redo_label().map(str::to_owned), LabSession::redo),
        ] {
            let tip = step.as_ref().map_or_else(|| format!("Nothing to {name}"), |step| format!("{label} {step}"));
            if Action::new(name, label).enabled(step.is_some()).tip(&tip).clicked(ui) {
                apply(session);
            }
        }
        let keys = context.format_shortcut(&EXPORT_SHORTCUT);
        let tip = format!("Engine material, FORM instance, PNG maps, and MaterialX ({keys})");
        if Action::new("export", "Export").tip(&tip).clicked(ui) {
            self.editor.open_export();
        }
        page::popover(ui, fields, Action::new("panes-menu", "Panes"), |ui, _| {
            self.layout.build_visibility(ui);
        });
        if Action::new("shortcuts", "Shortcuts").tip("Keys and gestures").clicked(ui) {
            self.editor.show_shortcuts = true;
        }
    }

    fn build_page(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, context: &egui::Context) {
        self.editor.begin_page(ui, fields);
        self.build_workbench(ui, fields, context);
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

/// The panes: the node library, the graph, and the preview over the inspector.
fn create_layout(storage: Option<Storage>) -> PanelLayout {
    PanelLayout::new(
        PanelLayoutOptions {
            storage_key: PANEL_STORAGE_KEY.to_owned(),
            left: PaneLimits {
                default_width: 200.0,
                minimum: 170.0,
                maximum: 320.0,
            },
            right: PaneLimits {
                default_width: 420.0,
                minimum: 320.0,
                maximum: 900.0,
            },
            center_collapsible: true,
            labels: ["Nodes", "Graph", "Preview and inspector"],
            maximize_mode: MaximizeMode::None,
            ..PanelLayoutOptions::default()
        },
        storage,
    )
}

#[cfg(test)]
#[path = "tool.test.rs"]
mod tests;
