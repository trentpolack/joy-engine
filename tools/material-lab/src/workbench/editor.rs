// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! [`MaterialEditor`]: one material and the workbench around it, wherever it is drawn: the node library on the left, the
//! graph in the middle, the preview over the inspector on the right, a status bar along the bottom, and the dialogs.
//! Each frame its panes and dialogs are built into the page, and then [`MaterialEditor::draw`] fills the slots they left.
//!
//! It owns the document, its evaluation on a device of its own, and the file dialogs its own controls open (images and
//! exports). Opening and saving the document belong to the tool: [`MaterialEditor::poll`] hands it those answers.

use crate::constants::{
    MATERIAL_EXTENSION,
    node_type,
};
use crate::document::{
    MATERIAL_GEN_TITLE,
    MaterialDocument,
    OpenedFrom,
    document_name,
};
use crate::gpu::lab_gpu::LabGpu;
use crate::nodes::{
    LabNode,
    LabRegistry,
};
use crate::settings::MaterialSettings;
use crate::workbench::Notice;
use crate::workbench::dialogs::ImportReport;
use crate::workbench::evaluation::{
    BuildRequest,
    Evaluator,
    Update,
};
use crate::workbench::export_dialog::{
    ExportAction,
    ExportDialog,
    ExportOutcome,
    ExportTarget,
    choose_instance,
};
use crate::workbench::host::LabHost;
use crate::workbench::preview_panel::{
    PreviewMode,
    PreviewPanel,
    StoredPreview,
};
use crate::workbench::splitter::Splitter;
use joy_engine::development::graph_editor::{
    ChangeKind,
    EditorSession,
    FileRequest,
    GraphCanvas,
    LibraryPanel,
    NodeInspector,
    SessionEvent,
    undo_shortcuts,
};
use joy_engine::development::page::{
    self,
    Action,
    PageFields,
    PageUi,
};
use joy_engine::development::{
    FileDialogError,
    FileDialogEvent,
    FileDialogs,
    OpenRequest,
    OpenedFile,
    SaveRequest,
};
use joy_engine::egui::{
    self,
    KeyboardShortcut,
    Modifiers,
    Rect,
    Ui,
};
use joy_engine::game_ui::{
    PageEvent,
    PageEventKind,
};
use joy_engine::node_graph::{
    GraphIssue,
    node_title,
    repair_notice,
};
use joy_engine::runtime::theme::colors;
use joy_engine::runtime::ui_layout::show_region;
use joy_engine::runtime::{
    RenderTarget,
    StartContext,
    Storage,
};
use serde::{
    Deserialize,
    Serialize,
};
use std::ops::RangeInclusive;
use std::sync::Arc;

/// Opens the Export dialog.
pub const EXPORT_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, egui::Key::E);

/// Storage key of how the preview is set up. Stable, so saved layouts keep loading.
const PREVIEW_STORAGE_KEY: &str = "joy.material-lab.preview.v1";

/// The preview's share of the side column's height, and how far it can be dragged.
const PREVIEW_SHARE: f32 = 0.5;
const PREVIEW_SHARE_RANGE: RangeInclusive<f32> = 0.2..=0.8;

/// The page's slot for the graph.
pub const GRAPH_SLOT: &str = "graph-slot";

/// The scrolling part of the inspector, which clips the script editor drawn under it.
const INSPECTOR_BODY: &str = "inspector-body";

/// Largest image an Image node takes, in bytes.
const MAXIMUM_IMAGE_BYTES: usize = 32 * 1024 * 1024;

/// A material's document, selection, and history.
pub type LabSession = EditorSession<MaterialSettings, LabNode>;

/// What the open file dialog is for.
#[derive(Clone, Debug, PartialEq)]
enum FilePurpose {
    /// An image for a node's asset parameter.
    Image(FileRequest),
    /// The exported ZIP.
    Archive,
    /// The FORM instance to add the material to.
    Instance,
    /// The document itself, for the tool.
    Document,
}

/// A dialog's answer about the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentFile {
    Opened(OpenedFile),
    /// Written to this place.
    Saved(String),
    Cancelled,
}

/// What the workbench remembers of the preview between sessions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct StoredWorkbench {
    preview: StoredPreview,
    share: f32,
}

/// One material and the workbench around it.
pub struct MaterialEditor {
    pub session: LabSession,
    pub host: LabHost,
    pub canvas: GraphCanvas,
    pub preview: PreviewPanel,
    pub export: ExportDialog,
    /// A message that stays until it is dismissed (repairs and saves).
    pub notice: Option<Notice>,
    pub show_shortcuts: bool,
    /// Never build above this many texels per side (tests keep software GPUs quick).
    pub evaluation_limit: Option<u32>,
    library: LibraryPanel,
    inspector: NodeInspector,
    storage: Option<Storage>,
    /// What the storage holds, so it is written only when something changed.
    stored: StoredWorkbench,
    evaluator: Option<Evaluator>,
    gpu: Option<Arc<LabGpu>>,
    dialogs: FileDialogs,
    purpose: Option<FilePurpose>,
    /// What the evaluation is doing, as the status bar says it.
    pub status: String,
    /// What the import being shown changed.
    pub import_report: Option<ImportReport>,
    /// Where the document being loaded comes from, for that report.
    loading_from: Option<OpenedFrom>,
    splitter: Splitter,
    /// Where the page has the graph and the inspector's contents; nothing while their pane is hidden.
    graph_slot: Option<Rect>,
    inspector_body: Option<Rect>,
    /// The document was replaced: what was being typed belongs to the old one.
    discard_drafts: bool,
    /// Draw every thumbnail on the next build (a new document).
    all_thumbnails: bool,
}

impl MaterialEditor {
    /// An editor for `document`, keeping its layout in `storage`. It builds nothing until [`start`](Self::start) gives
    /// it a GPU.
    pub fn new(
        id: egui::Id,
        registry: Arc<LabRegistry>,
        document: MaterialDocument,
        issues: Vec<GraphIssue>,
        storage: Option<Storage>,
    ) -> Self {
        let mut session = EditorSession::new(registry, document.clone(), node_type::OUTPUT);
        session.load(document, issues);
        let mut canvas = GraphCanvas::new();
        // Every wheel zooms the graph; middle- or right-drag, Space-drag, or a modifier drag pans.
        canvas.wheel_zooms = true;
        let mut preview = PreviewPanel::default();
        let stored = read_stored(storage.as_ref()).unwrap_or_else(|| StoredWorkbench {
            preview: preview.stored(),
            share: PREVIEW_SHARE,
        });
        preview.restore(&stored.preview);
        MaterialEditor {
            session,
            host: LabHost::new(id),
            canvas,
            preview,
            export: ExportDialog::default(),
            notice: None,
            show_shortcuts: false,
            evaluation_limit: None,
            library: LibraryPanel::new(),
            inspector: NodeInspector::new(),
            storage,
            splitter: Splitter::new(stored.share, PREVIEW_SHARE, PREVIEW_SHARE_RANGE),
            stored,
            evaluator: None,
            gpu: None,
            dialogs: FileDialogs::new(),
            purpose: None,
            status: "Starting…".to_owned(),
            import_report: None,
            loading_from: None,
            graph_slot: None,
            inspector_body: None,
            discard_drafts: false,
            all_thumbnails: true,
        }
    }

    /// Start evaluating on the GPU the engine draws with. The next frame takes in the document and builds it.
    pub fn start(&mut self, context: &mut StartContext<'_>) {
        // Evaluation and exports work on a device of their own on the engine's adapter, never on the window's: wgpu
        // won't reconfigure the window's surface (a resize) while another thread submits to its device, and a long
        // build shouldn't hold up the window's frames.
        match LabGpu::on_adapter(context.renderer.gpu().adapter()) {
            Ok(gpu) => {
                let registry = Arc::clone(self.session.registry_arc());
                self.evaluator = Some(Evaluator::start(Arc::clone(&gpu), registry));
                self.gpu = Some(gpu);
            }
            Err(error) => {
                joy_engine::log::error!("{error}");
                self.status = format!("No GPU for materials: {error}");
            }
        }
    }

    /// Replace the document. An imported one gets a report of what differs.
    pub fn load(&mut self, document: MaterialDocument, issues: Vec<GraphIssue>, from: OpenedFrom) {
        self.notice = None;
        self.import_report = None;
        self.loading_from = Some(from);
        self.session.load(document, issues);
    }

    pub fn name(&self) -> &str {
        document_name(self.session.document())
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Evaluation
    // -----------------------------------------------------------------------------------------------------------------

    /// Whether the nodes or the preview are behind the document, including for want of a GPU.
    pub fn is_building(&self) -> bool {
        self.evaluator.as_ref().is_none_or(Evaluator::is_busy)
    }

    /// Take in everything the background work and the file dialogs have to say. Returns what the tool asked about the
    /// document's own file.
    pub fn poll(&mut self, context: &egui::Context) -> Option<DocumentFile> {
        if let Some(evaluator) = &mut self.evaluator {
            for update in evaluator.poll() {
                self.take_update(context, update);
            }
        }
        match self.export.poll() {
            Some(ExportOutcome::Finished(notice)) => self.notice = Some(notice),
            Some(ExportOutcome::Save(request)) => {
                let started = self.dialogs.save(request);
                if let Err(error) = self.start_file(FilePurpose::Archive, started) {
                    self.export.not_saved(&error.to_string());
                }
            }
            None => {}
        }
        let event = self.dialogs.poll()?;
        self.take_file(event)
    }

    /// Start the builds this frame's edits need, after everything that can edit has been drawn. Returns whether the
    /// document changed.
    pub fn take_changes(&mut self) -> bool {
        let mut changed = false;
        let mut evaluate = false;
        let mut preview = false;
        for event in self.session.take_events() {
            match event {
                SessionEvent::Changed {
                    kind,
                    ..
                } => {
                    changed = true;
                    evaluate |= matches!(kind, ChangeKind::Graph | ChangeKind::Settings);
                }
                SessionEvent::Loaded {
                    issues,
                } => {
                    evaluate = true;
                    self.take_loaded(issues);
                }
                SessionEvent::Preview => preview = true,
                SessionEvent::Selection => {}
            }
        }
        if evaluate || preview {
            self.build(evaluate);
        }
        changed
    }

    fn build(&mut self, evaluate: bool) {
        let settings = self.session.settings();
        let resolution = settings.preview_resolution.min(settings.resolution);
        let resolution = self.evaluation_limit.map_or(resolution, |limit| resolution.min(limit));
        let Some(evaluator) = &mut self.evaluator else { return };
        evaluator.build(BuildRequest {
            graph: self.session.graph().clone(),
            settings: *self.session.settings(),
            assets: Arc::new(self.session.document().assets.clone()),
            resolution,
            preview: self.session.preview_node().map(str::to_owned),
            evaluate,
            all_thumbnails: std::mem::take(&mut self.all_thumbnails),
        });
        self.preview.busy = true;
    }

    fn take_update(&mut self, context: &egui::Context, update: Update) {
        match update {
            Update::Progress(message) => self.status = message,
            Update::Built(built) => {
                self.host.gallery.update(context, &built.nodes);
                self.status = built.summary();
            }
            Update::Preview(result) => self.preview.show(context, *result),
            Update::Failed(message) => {
                self.preview.busy = false;
                self.notice = Some(Notice::warning(message));
            }
        }
    }

    fn take_loaded(&mut self, issues: Vec<GraphIssue>) {
        self.host.gallery.clear();
        self.all_thumbnails = true;
        self.discard_drafts = true;
        if self.loading_from.take() == Some(OpenedFrom::MaterialGen) {
            self.report_import(issues);
        } else if let Some(notice) = repair_notice(&issues) {
            self.notice = Some(Notice::warning(notice));
        }
    }

    /// Say what an import changed: the converted graph is close, not identical, and each approximation is listed so the
    /// artist knows where to look.
    fn report_import(&mut self, issues: Vec<GraphIssue>) {
        let notes = match issues.len() {
            0 => String::new(),
            1 => " with 1 note".to_owned(),
            count => format!(" with {count} notes"),
        };
        self.notice = Some(Notice::info(format!(
            "Imported {} from {MATERIAL_GEN_TITLE}{notes}. Save writes a new .{MATERIAL_EXTENSION} file.",
            self.name()
        )));
        if !issues.is_empty() {
            self.import_report = Some(ImportReport {
                source: MATERIAL_GEN_TITLE,
                issues,
            });
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Files
    // -----------------------------------------------------------------------------------------------------------------

    /// Ask for a document to open; the answer comes from [`poll`](Self::poll).
    pub fn choose_document(&mut self, request: OpenRequest) {
        let started = self.dialogs.open(request);
        // A refused request has said so in the status bar.
        let _ = self.start_file(FilePurpose::Document, started);
    }

    /// Ask where to save the document, and write it there; the answer comes from [`poll`](Self::poll).
    pub fn save_document_as(&mut self, request: SaveRequest) {
        let started = self.dialogs.save(request);
        let _ = self.start_file(FilePurpose::Document, started);
    }

    /// Show the Export dialog.
    pub fn open_export(&mut self) {
        self.export.open(self.session.document());
    }

    /// Remember what a dialog is for, or say why it didn't open.
    fn start_file(
        &mut self,
        purpose: FilePurpose,
        started: Result<(), FileDialogError>,
    ) -> Result<(), FileDialogError> {
        match &started {
            Ok(()) => self.purpose = Some(purpose),
            Err(error) => self.notice = Some(Notice::warning(error.to_string())),
        }
        started
    }

    fn take_file(&mut self, event: FileDialogEvent) -> Option<DocumentFile> {
        let purpose = self.purpose.take()?;
        if let FileDialogEvent::Failed(message) = event {
            if purpose == FilePurpose::Archive || purpose == FilePurpose::Instance {
                self.export.not_saved(&message);
            }
            self.notice = Some(Notice::warning(message));
            return (purpose == FilePurpose::Document).then_some(DocumentFile::Cancelled);
        }
        match (purpose, event) {
            (FilePurpose::Document, FileDialogEvent::Opened(file)) => return Some(DocumentFile::Opened(file)),
            (
                FilePurpose::Document,
                FileDialogEvent::Saved {
                    location,
                    ..
                },
            ) => {
                return Some(DocumentFile::Saved(location));
            }
            (FilePurpose::Document, _) => return Some(DocumentFile::Cancelled),
            (FilePurpose::Image(request), FileDialogEvent::Opened(file)) => {
                self.session.embed_file(&request, file.into());
            }
            (
                FilePurpose::Archive,
                FileDialogEvent::Saved {
                    name,
                    ..
                },
            ) => self.notice = Some(self.export.saved(&name)),
            (FilePurpose::Archive, _) => self.export.not_saved("Not saved."),
            (FilePurpose::Instance, FileDialogEvent::Opened(file)) => match file.path {
                Some(path) => self.start_export(ExportTarget::Instance(path)),
                None => self.export.not_saved("The FORM instance has no location to write back to."),
            },
            (FilePurpose::Image(_) | FilePurpose::Instance, _) => {}
        }
        None
    }

    /// Build the document as it is now, and deliver it to `target`.
    pub fn start_export(&mut self, target: ExportTarget) {
        let Some(gpu) = self.gpu.clone() else {
            self.export.not_saved("Exporting needs a GPU.");
            return;
        };
        let registry = Arc::clone(self.session.registry_arc());
        self.export.start(target, self.session.document().clone(), gpu, registry);
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Drawing
    // -----------------------------------------------------------------------------------------------------------------

    /// Draw the 3D preview under the UI, in the render phase.
    pub fn render(&mut self, target: &mut RenderTarget<'_>) {
        self.preview.render(target);
    }

    /// The keys that work wherever the editor is drawn: Export, and undo and redo unless a text field has focus.
    pub fn shortcuts(&mut self, ui: &Ui) {
        if ui.input_mut(|input| input.consume_shortcut(&EXPORT_SHORTCUT)) {
            self.open_export();
        }
        undo_shortcuts(ui, &mut self.session);
    }

    /// Whether one of the editor's dialogs covers the page, so its own keys should wait.
    pub fn is_dialog_open(&self) -> bool {
        self.export.is_open()
            || self.show_shortcuts
            || self.import_report.is_some()
            || self.host.script.is_reference_open()
    }

    /// Start building a page: forget where everything was, as panes may be hidden.
    pub fn begin_page(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields) {
        self.graph_slot = None;
        self.inspector_body = None;
        self.preview.hide();
        self.host.script.hide();
        if std::mem::take(&mut self.discard_drafts) {
            fields.clear();
        }
        // The graph's menu closes at a press anywhere else, and egui never hears of those on the page.
        let root = ui.document().tree().root();
        let pressed = |event: &PageEvent| matches!(event.kind, PageEventKind::Press { .. });
        if fields.events_on(ui, root).iter().any(pressed) {
            self.canvas.close_quick_add();
        }
    }

    /// The dialogs that are open.
    pub fn build_dialogs(&mut self, ui: &mut PageUi<'_>, context: &egui::Context) {
        match self.export.build(ui) {
            Some(ExportAction::Archive) => self.start_export(ExportTarget::Archive),
            Some(ExportAction::ChooseInstance) => {
                let started = self.dialogs.open(choose_instance());
                if let Err(error) = self.start_file(FilePurpose::Instance, started) {
                    self.export.not_saved(&error.to_string());
                }
            }
            None => {}
        }
        self.host.script.build_reference(ui);
        self.build_import_dialog(ui);
        self.build_shortcuts_dialog(ui, context.os());
    }

    /// The node library.
    pub fn build_nodes_pane(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields) {
        page::panel_heading(ui, Some("01"), "Nodes", |_| {});
        self.library.build(ui, fields, &mut self.session, &mut self.canvas, &self.host);
    }

    /// The graph's heading, over its slot.
    pub fn build_graph_pane(&mut self, ui: &mut PageUi<'_>) {
        ui.class("bar material-heading").id("graph-heading").element("div", |ui| {
            page::panel_heading(ui, Some("02"), "Graph", |ui| {
                ui.class("material-gestures").text("Right-click to add · Drag ports to wire");
            });
        });
        self.graph_slot = page::slot(ui, GRAPH_SLOT);
    }

    /// The preview over the inspector, with a bar to drag between them.
    pub fn build_side_pane(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields) {
        let (side, ()) = ui.class("material-side").id("material-side").element("div", |ui| {
            let share = format!("flex: {} 1 0", self.splitter.share());
            ui.class("material-preview").id("preview").style(&share).element("section", |ui| self.build_preview(ui));
            self.splitter.build(ui, fields, "preview-splitter");
            let share = format!("flex: {} 1 0", 1.0 - self.splitter.share());
            ui.class("material-inspector").id("inspector").style(&share).element("section", |ui| {
                self.build_inspector(ui, fields);
            });
        });
        self.splitter.set_area(page::drawn_rect(ui, side.node()));
    }

    fn build_preview(&mut self, ui: &mut PageUi<'_>) {
        let follow = self.session.follow_selection();
        let caption = self.caption();
        let (_, toggled) = ui.class("bar material-heading").id("preview-heading").element("div", |ui| {
            page::panel_heading(ui, Some("03"), "Preview", |ui| self.preview.build_tools(ui, follow))
        });
        if toggled {
            self.session.set_follow_selection(!follow);
        }
        self.preview.build_toolbar(ui);
        self.preview.build_stage(ui, &caption);
        self.preview.build_channels(ui);
    }

    fn build_inspector(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields) {
        ui.class("bar material-heading").id("inspector-heading").element("div", |ui| {
            page::panel_heading(ui, Some("04"), "Inspector", |_| {});
        });
        let (body, ()) = page::element(ui, "div", "scroll material-inspector-body", INSPECTOR_BODY, |ui| {
            // One node selected: its parameters. Otherwise the material's settings.
            if !self.inspector.build(ui, fields, &mut self.session, &mut self.host) {
                self.build_settings(ui, fields);
            }
        });
        let spare_scroll = self.host.script.take_spare_scroll();
        if spare_scroll != 0.0 {
            ui.document().scroll_by(body.node(), (0.0, spare_scroll));
        }
        self.inspector_body = page::drawn_rect(ui, body.node());
    }

    /// What the work is doing on the left; the notice and the GPU on the right. `warning` takes the status line's place
    /// (recovery failing).
    pub fn build_status_bar(&mut self, ui: &mut PageUi<'_>, warning: Option<&str>) {
        ui.class("bar material-status").id("material-status").element("footer", |ui| {
            if self.evaluator.as_ref().is_some_and(Evaluator::is_busy) || self.export.is_busy() {
                page::element(ui, "i", "joy-busy", "material-busy", |_| {});
            }
            let classes = if warning.is_some() { "material-state problem" } else { "material-state" };
            page::label(ui, classes, "material-state", warning.unwrap_or(&self.status));
            ui.class("spread").id("space").element("i", |_| {});
            if let Some(notice) = self.notice.clone() {
                let classes = if notice.warning { "material-notice problem" } else { "material-notice" };
                let shown = page::label(ui, classes, "notice", &notice.text);
                ui.tooltip(&shown, &notice.text);
                if Action::new("dismiss-notice", "Dismiss").clicked(ui) {
                    self.notice = None;
                }
            }
            let adapter = self.gpu.as_ref().map_or("NO GPU", |gpu| gpu.adapter_info());
            page::label(ui, "material-adapter", "gpu-adapter", adapter);
        });
    }

    /// Draw what the page left room for: the graph, the script's source, and the preview's picture and input.
    pub fn draw(&mut self, ui: &mut Ui) {
        if let Some(rect) = self.graph_slot.filter(Rect::is_positive) {
            show_region(ui, GRAPH_SLOT, rect, |ui| self.canvas.ui(ui, &mut self.session, &mut self.host));
        }
        if let (Some(body), Some(source)) = (self.inspector_body, self.host.script.slot()) {
            // The page leaves the inspector's background to egui while the editor shows through it.
            ui.painter().rect_filled(body, 0.0, colors::panel());
            if let Some(edited) = self.host.script.draw(ui, body.intersect(source)) {
                self.session.set_param(&edited.node, &edited.param, edited.edit.value, edited.edit.finished);
            }
        }
        self.preview.draw(ui);
        self.request_image();
        self.keep_workbench();
    }

    /// What the preview shows.
    fn caption(&self) -> String {
        let Some(node) = self.session.preview_node().and_then(|id| self.session.graph().node(id)) else {
            return "Nothing to show".to_owned();
        };
        let title = node_title(node, self.session.registry());
        let pinned = if self.session.pinned() == Some(node.id.as_str()) { " · pinned" } else { "" };
        let channel = match self.preview.mode() {
            PreviewMode::Flat => format!(" · {}", self.preview.channel().title()),
            PreviewMode::Shaded => String::new(),
        };
        format!("{title}{pinned}{channel}")
    }

    /// Open a dialog for the asset parameter whose button was pressed this frame.
    fn request_image(&mut self) {
        let Some(request) = self.host.requested.take() else { return };
        let filter = request.filter();
        let started =
            self.dialogs.open(OpenRequest::binary("Choose an image", filter).maximum_bytes(MAXIMUM_IMAGE_BYTES));
        // A refused request has said so in the status bar.
        let _ = self.start_file(FilePurpose::Image(request), started);
    }

    /// Store how the preview is set up, once a change is over.
    fn keep_workbench(&mut self) {
        let current = StoredWorkbench {
            preview: self.preview.stored(),
            share: self.splitter.share(),
        };
        if (current == self.stored) || self.splitter.is_dragging() {
            return;
        }
        if let (Some(storage), Ok(text)) = (&self.storage, serde_json::to_string(&current)) {
            // A preference that cannot be stored still applies for this session.
            let _ = storage.save(PREVIEW_STORAGE_KEY, &text);
        }
        self.stored = current;
    }
}

fn read_stored(storage: Option<&Storage>) -> Option<StoredWorkbench> {
    let text = storage?.load(PREVIEW_STORAGE_KEY).ok()??;
    serde_json::from_str(&text).ok()
}
