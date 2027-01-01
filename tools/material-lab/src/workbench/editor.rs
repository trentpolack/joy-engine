// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! [`MaterialEditor`]: one material and the workbench around it, wherever it is drawn: the node library on the left, the
//! graph in the middle, the preview over the inspector on the right, a status bar along the bottom, and the dialogs.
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
use joy_engine::development::{
    FileDialogError,
    FileDialogEvent,
    FileDialogs,
    MaximizeMode,
    NumericDrafts,
    OpenRequest,
    OpenedFile,
    PaneLimits,
    PanelLayout,
    PanelLayoutOptions,
    SaveRequest,
    components,
};
use joy_engine::egui::{
    self,
    KeyboardShortcut,
    Margin,
    Modifiers,
    Rect,
    RichText,
    Sense,
    Ui,
    pos2,
    vec2,
};
use joy_engine::node_graph::{
    GraphIssue,
    node_title,
    repair_notice,
};
use joy_engine::runtime::theme::{
    colors,
    layout,
};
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

/// Storage keys of the pane widths, and of how the preview is set up. Stable, so saved layouts keep loading.
const PANEL_STORAGE_KEY: &str = "joy-editor-panels-material-v1";
const PREVIEW_STORAGE_KEY: &str = "joy.material-lab.preview.v1";

/// The preview's share of the side column's height, and how far it can be dragged.
const PREVIEW_SHARE: f32 = 0.5;
const PREVIEW_SHARE_RANGE: RangeInclusive<f32> = 0.2..=0.8;

/// Height of a pane heading, of the status bar, and of the bar between preview and inspector, in points.
const HEADING_HEIGHT: f32 = 48.0;
const STATUS_HEIGHT: f32 = 25.0;
const SPLITTER_HEIGHT: f32 = 7.0;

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
    /// Tells editors apart, so each keeps its own widget state.
    pub(super) id: egui::Id,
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
    layout: PanelLayout,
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
    /// The material name being typed.
    pub(super) name_edit: Option<String>,
    /// Numbers typed into the settings but not acceptable yet.
    pub(super) drafts: NumericDrafts,
    preview_share: f32,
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
            id,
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
            layout: create_layout(storage.clone()),
            storage,
            preview_share: stored.share.clamp(*PREVIEW_SHARE_RANGE.start(), *PREVIEW_SHARE_RANGE.end()),
            stored,
            evaluator: None,
            gpu: None,
            dialogs: FileDialogs::new(),
            purpose: None,
            status: "Starting…".to_owned(),
            import_report: None,
            loading_from: None,
            name_edit: None,
            drafts: NumericDrafts::default(),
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

    /// The panes' widths and visibility, for a View menu.
    pub fn layout_mut(&mut self) -> &mut PanelLayout {
        &mut self.layout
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
        self.name_edit = None;
        self.drafts.clear();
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

    /// The panes and the status bar, filling what is left of `ui`. `warning` takes the status line's place (recovery
    /// failing).
    pub fn panes(&mut self, ui: &mut Ui, warning: Option<&str>) {
        egui::Panel::bottom(ui.id().with("status"))
            .exact_size(STATUS_HEIGHT)
            .frame(egui::Frame::new().fill(colors::header()).inner_margin(Margin::symmetric(12, 0)))
            .show(ui, |ui| self.status_bar(ui, warning));
        let area = ui.available_rect_before_wrap();
        let panes = self.layout.panes(area);
        if let Some(rect) = panes.left {
            show_region(ui, "nodes-pane", rect, |ui| self.nodes_pane(ui));
        }
        if let Some(rect) = panes.center {
            show_region(ui, "graph-pane", rect, |ui| self.graph_pane(ui));
        }
        match panes.right {
            Some(rect) => {
                show_region(ui, "side-pane", rect, |ui| self.side_pane(ui));
            }
            None => self.preview.hide(),
        }
        for rect in [panes.left, panes.center, panes.right].into_iter().flatten() {
            let stroke = egui::Stroke::new(layout::BORDER_THIN, colors::border());
            ui.painter().rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside);
        }
        self.layout.dividers(ui, &panes);
        self.request_image();
        self.keep_workbench(ui.ctx());
    }

    /// The dialogs that are open.
    pub fn dialogs(&mut self, context: &egui::Context) {
        match self.export.show(context, self.id) {
            Some(ExportAction::Archive) => self.start_export(ExportTarget::Archive),
            Some(ExportAction::ChooseInstance) => {
                let started = self.dialogs.open(choose_instance());
                if let Err(error) = self.start_file(FilePurpose::Instance, started) {
                    self.export.not_saved(&error.to_string());
                }
            }
            None => {}
        }
        self.host.script.reference(context);
        self.import_dialog(context);
        self.shortcuts_dialog(context);
    }

    fn nodes_pane(&mut self, ui: &mut Ui) {
        pane_heading(ui, "nodes-heading", |ui| components::panel_heading(ui, "Nodes"));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(colors::panel())).show(ui, |ui| {
            self.library.ui(ui, &mut self.session, &mut self.canvas, &self.host);
        });
    }

    fn graph_pane(&mut self, ui: &mut Ui) {
        pane_heading(ui, "graph-heading", |ui| {
            components::panel_heading(ui, "Graph");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let hint = RichText::new("RIGHT-CLICK TO ADD · DRAG PORTS TO WIRE");
                ui.add(egui::Label::new(hint.color(colors::muted()).size(layout::TYPE_XS).monospace()).truncate());
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(colors::canvas())).show(ui, |ui| {
            self.canvas.ui(ui, &mut self.session, &mut self.host);
        });
    }

    /// The preview over the inspector, with a bar to drag between them.
    fn side_pane(&mut self, ui: &mut Ui) {
        let (upper, lower) = splitter(ui, ui.max_rect(), &mut self.preview_share);
        show_region(ui, "preview-pane", upper, |ui| self.preview_pane(ui));
        show_region(ui, "inspector-pane", lower, |ui| self.inspector_pane(ui));
    }

    fn preview_pane(&mut self, ui: &mut Ui) {
        let follow = self.session.follow_selection();
        let caption = self.caption();
        let mut toggle_follow = false;
        pane_heading(ui, "preview-heading", |ui| {
            components::panel_heading(ui, "Preview");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                toggle_follow = self.preview.heading_tools(ui, follow);
            });
        });
        if toggle_follow {
            self.session.set_follow_selection(!follow);
        }
        egui::Panel::top("preview-toolbar").frame(components::toolbar_frame()).show(ui, |ui| self.preview.toolbar(ui));
        let margin = Margin::symmetric(10, 6);
        let strip = PreviewPanel::channel_strip_height(ui.available_width() - margin.sum().x) + margin.sum().y;
        egui::Panel::bottom("preview-channels")
            .exact_size(strip)
            .frame(egui::Frame::new().fill(colors::panel()).inner_margin(margin))
            .show(ui, |ui| self.preview.channel_strip(ui));
        // No fill: the engine draws the preview under this rectangle.
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            self.preview.view(ui, ui.max_rect(), &caption);
        });
    }

    fn inspector_pane(&mut self, ui: &mut Ui) {
        pane_heading(ui, "inspector-heading", |ui| components::panel_heading(ui, "Inspector"));
        let frame = egui::Frame::new().fill(colors::surface()).inner_margin(Margin::same(12));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                // One node selected: its parameters. Otherwise the material's settings.
                if !self.inspector.ui(ui, &mut self.session, &mut self.host) {
                    self.settings_panel(ui);
                }
            });
        });
    }

    /// What the work is doing on the left; the notice and the GPU on the right.
    fn status_bar(&mut self, ui: &mut Ui, warning: Option<&str>) {
        let text = |text: &str, color| RichText::new(text).color(color).size(layout::TYPE_SM);
        ui.horizontal_centered(|ui| {
            if self.evaluator.as_ref().is_some_and(Evaluator::is_busy) || self.export.is_busy() {
                ui.add(egui::Spinner::new().size(10.0).color(colors::accent()));
            }
            let (status, color) =
                warning.map_or((self.status.as_str(), colors::muted()), |text| (text, colors::danger()));
            ui.label(text(status, color));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let adapter = self.gpu.as_ref().map_or("NO GPU", |gpu| gpu.adapter_info());
                ui.add(egui::Label::new(text(adapter, colors::muted())).truncate());
                let Some(notice) = self.notice.clone() else { return };
                let dismiss = ui.add(egui::Button::new(text("Dismiss", colors::text())).small());
                if dismiss.clicked() {
                    self.notice = None;
                }
                let color = if notice.warning { colors::danger() } else { colors::success() };
                ui.add(egui::Label::new(text(&notice.text, color)).truncate()).on_hover_text(&notice.text);
            });
        });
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
    fn keep_workbench(&mut self, context: &egui::Context) {
        let current = StoredWorkbench {
            preview: self.preview.stored(),
            share: self.preview_share,
        };
        if (current == self.stored) || context.input(|input| input.pointer.any_down()) {
            return;
        }
        if let (Some(storage), Ok(text)) = (&self.storage, serde_json::to_string(&current)) {
            // A preference that cannot be stored still applies for this session.
            let _ = storage.save(PREVIEW_STORAGE_KEY, &text);
        }
        self.stored = current;
    }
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

fn read_stored(storage: Option<&Storage>) -> Option<StoredWorkbench> {
    let text = storage?.load(PREVIEW_STORAGE_KEY).ok()??;
    serde_json::from_str(&text).ok()
}

/// A pane's heading bar.
fn pane_heading(ui: &mut Ui, id: &'static str, contents: impl FnOnce(&mut Ui)) {
    egui::Panel::top(id)
        .exact_size(HEADING_HEIGHT)
        .frame(components::panel_frame().fill(colors::surface()).inner_margin(Margin::symmetric(12, 8)))
        .show(ui, |ui| ui.horizontal_centered(contents));
}

/// Split `rect` at `share` of its height, with a bar between the halves to drag (a double click centers it).
fn splitter(ui: &mut Ui, rect: Rect, share: &mut f32) -> (Rect, Rect) {
    let top = rect.top() + ((rect.height() - SPLITTER_HEIGHT) * *share).round();
    let bar = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), SPLITTER_HEIGHT));
    let response = ui.interact(bar, ui.id().with("splitter"), Sense::click_and_drag());
    let active = response.hovered() || response.dragged();
    if active {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    if response.double_clicked() {
        *share = PREVIEW_SHARE;
    } else if response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let dragged = (pointer.y - rect.top()) / rect.height().max(1.0);
        *share = dragged.clamp(*PREVIEW_SHARE_RANGE.start(), *PREVIEW_SHARE_RANGE.end());
    }
    let color = if active { colors::accent() } else { colors::border() };
    ui.painter().rect_filled(bar, 0.0, colors::panel());
    ui.painter().hline(bar.x_range(), bar.center().y, egui::Stroke::new(layout::BORDER_THIN, color));
    (Rect::from_min_max(rect.min, bar.right_top()), Rect::from_min_max(bar.left_bottom(), rect.max))
}
