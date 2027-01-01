// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! FORM EDITOR's composition root and workbench (UI module).
//!
//! [`FormEditor`] owns the session (document, compile lifecycle, history, recovery), the engine preview, the Output
//! inspector, and the workbench: header, project bar, and the Script, Preview, and Inspector panes, which `page` builds
//! from page controls. egui draws only the script editor and reads the preview's pointer input. It is a [`App`]
//! for standalone runs and an [`AuthoringTool`] for Joy Editor tabs, with the same implementation and formats in both.

mod page;

use joy_engine::development::page::{
    EditorPage,
    PageFields,
    PageUi,
};
use joy_engine::development::{
    AuthoringTool,
    FileDialogEvent,
    FileDialogs,
    FileFilter,
    OpenRequest,
    PanelLayout,
    SaveRequest,
    ScriptDiagnostic,
    ScriptEditor,
    ToolDocument,
    ToolFileReader,
    ToolHosting,
    ToolPreviewState,
    ViewportActions,
    ViewportGesture,
    ViewportShortcut,
    editor_shell,
    viewport_input,
};
use joy_engine::egui::{
    self,
    UiBuilder,
};
use joy_engine::game_ui::GamePage;
use joy_engine::math::Vec2;
use joy_engine::rendering::{
    GpuBackend,
    PostProcessSettings,
};
use joy_engine::runtime::theme::colors;
use joy_engine::runtime::{
    App,
    AppResult,
    Frame,
    RenderTarget,
    StartContext,
    Storage,
};

use crate::artifact_dialog::{
    ArtifactDialog,
    ArtifactKind,
    ArtifactRequest,
};
use crate::document::{
    FormDocument,
    file_stem,
    serialize_document,
};
use crate::editor::create_editor;
use crate::form_assets::{
    DEFAULT_FORM_ASSET_PATH,
    create_initial_form_document,
    form_assets,
};
use crate::form_library::{
    FormLibraryAsset,
    library_reader,
    open_form_library_asset,
};
use crate::material_controls::{
    MaterialControls,
    image_data_url,
    merge_materialx,
    with_texture,
};
use crate::materialx::import_materialx;
use crate::output_inspection::OutputInspection;
use crate::parameter_controls::{
    ParameterControls,
    parameter_targets,
};
use crate::parameter_values::import_glb_mesh;
use crate::preview_lighting_controls::PreviewLightingControls;
use crate::reference_dialog::ReferenceDialog;
use crate::rendering::viewport::{
    PaneRect,
    Viewport,
};
use crate::session::{
    ExportFormat,
    PreviewState,
    SaveFormat,
    Session,
    SessionEvent,
    StatusState,
};
use crate::variant_controls::VariantControls;
use crate::workspace_layout::{
    InspectorTab,
    create_panel_layout,
};

/// The tool's version, shown beside its name.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The tool's style sheet, which adds its panels to the shared editor look.
const STYLES: &str = include_str!("../assets/form-editor.css");

/// Storage folder (natively) for recovery and layout preferences; keeps the FORM LAB spelling so existing recovery
/// drafts and saved layouts keep loading after the FORM EDITOR rename.
pub const STORAGE_APPLICATION: &str = "form-lab";

/// Largest MaterialX file imported, in bytes.
const MAXIMUM_MATERIALX_BYTES: usize = 1_000_000;

/// What the pending file dialog is for.
#[derive(Clone, Debug, PartialEq)]
enum FilePurpose {
    OpenDocument,
    ImportMesh(String),
    ChooseTexture { material: String, field: &'static str },
    ImportMaterialX,
    ExportMaterialX,
    Artifact { kind: ArtifactKind, format: &'static str, contents: String },
}

/// A replacement waiting for the author's confirmation because the current study has edits.
#[derive(Clone)]
struct PendingReplacement {
    prompt: &'static str,
    source: DocumentSource,
}

/// A document to load and where it came from: the project reader its references and modules load through, and its
/// path relative to that reader's root.
#[derive(Clone)]
struct DocumentSource {
    document: FormDocument,
    // The file's name with its extension (`wave-study.form`), shown in the project bar.
    file_name: String,
    files: Option<ToolFileReader>,
    path: String,
    // The native folder the reader's root stands for, so edited referenced scripts can be written back.
    disk_root: Option<std::path::PathBuf>,
}

/// FORM EDITOR: one study, its preview, and the workbench around them.
pub struct FormEditor {
    // The session and what displays it.
    session: Session,
    viewport: Viewport,
    inspection: OutputInspection,
    assets: Vec<FormLibraryAsset>,

    // Workbench UI state. A standalone tool owns its page; hosted, it builds into a tab of the host's.
    page: Option<EditorPage>,
    editor: ScriptEditor,
    layout: PanelLayout,
    // Whether the page's number fields hold only valid text, as of the last frame.
    drafts: Result<(), String>,
    // The document was replaced, so what was typed into its fields goes with the next frame.
    drafts_replaced: bool,
    // Where the page left room for the script editor and the preview.
    script_rect: Option<egui::Rect>,
    viewport_rect: Option<egui::Rect>,
    tab: InspectorTab,
    parameters: ParameterControls,
    materials: MaterialControls,
    lighting: PreviewLightingControls,
    variants: VariantControls,
    artifact: ArtifactDialog,
    reference: ReferenceDialog,
    dialogs: FileDialogs,
    file_purpose: Option<FilePurpose>,
    replacement: Option<PendingReplacement>,
    // The open document's file name (`wave-study.form`); `None` until a file is opened or saved.
    file_name: Option<String>,
    // The file name a pending Save will write, recorded when the platform confirms it.
    pending_save_name: Option<String>,
    cursor: (usize, usize),
    project_info: bool,
    title_open: bool,
    attributes_open: bool,
    gpu_error: Option<String>,
    backend: String,
    hosting: ToolHosting,
    raw_form: bool,
    // The host's project reader (Joy Editor), handed to documents it opens.
    host_files: Option<ToolFileReader>,
    // The native folder the current document's reader reads from, when it was opened from disk.
    disk_root: Option<std::path::PathBuf>,
    themed: bool,
    // Where the standalone theme choice persists (also used when hosted, where the host owns the theme).
    theme_storage: Option<Storage>,
}

impl FormEditor {
    /// A standalone FORM EDITOR with browser recovery and layout preferences in the default storage.
    pub fn new() -> Self {
        Self::with_storage(ToolHosting::Standalone, Some(Storage::new(STORAGE_APPLICATION)))
    }

    /// A FORM EDITOR for Joy Editor: no browser recovery (the editor owns files); layout preferences persist.
    pub fn hosted() -> Self {
        Self::with_storage(
            ToolHosting::Hosted {
                area: egui::Rect::NOTHING,
            },
            Some(Storage::new(STORAGE_APPLICATION)),
        )
    }

    /// A FORM EDITOR with explicit storage (`None` keeps nothing between sessions), for tests and hosts.
    pub fn with_storage(hosting: ToolHosting, storage: Option<Storage>) -> Self {
        let assets = form_assets();
        let recovery = if hosting == ToolHosting::Standalone { storage.clone() } else { None };
        let mut session = Session::new(create_initial_form_document(&assets), recovery);
        // The first study comes from the library unless recovery restored the author's own work.
        if !session.has_edits() {
            session.set_files(Some(library_reader(&assets)), DEFAULT_FORM_ASSET_PATH);
        }
        // Recovered work is the author's own unsaved study, not the library example it may have started from.
        let file_name = (!session.has_edits()).then(|| file_name_of(DEFAULT_FORM_ASSET_PATH));
        Self {
            session,
            page: (hosting == ToolHosting::Standalone).then(|| EditorPage::new(&[STYLES])),
            viewport: Viewport::new(),
            inspection: OutputInspection::new(),
            assets,
            editor: create_editor(),
            layout: create_panel_layout(storage.clone()),
            drafts: Ok(()),
            drafts_replaced: false,
            script_rect: None,
            viewport_rect: None,
            tab: InspectorTab::Parameters,
            parameters: ParameterControls::default(),
            materials: MaterialControls::new(),
            lighting: PreviewLightingControls::default(),
            variants: VariantControls::default(),
            artifact: ArtifactDialog::default(),
            reference: ReferenceDialog::default(),
            dialogs: FileDialogs::new(),
            file_purpose: None,
            replacement: None,
            file_name,
            pending_save_name: None,
            cursor: (1, 1),
            project_info: true,
            title_open: false,
            attributes_open: false,
            gpu_error: None,
            backend: "STARTING JOY ENGINE".into(),
            hosting,
            raw_form: false,
            host_files: None,
            disk_root: None,
            themed: false,
            theme_storage: storage,
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // State for hosts, tests, and captures
    // -----------------------------------------------------------------------------------------------------------------

    /// The session.
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// The session, mutably (tests drive edits directly).
    pub fn session_mut(&mut self) -> &mut Session {
        &mut self.session
    }

    /// The preview.
    pub fn viewport(&self) -> &Viewport {
        &self.viewport
    }

    /// The preview, mutably.
    pub fn viewport_mut(&mut self) -> &mut Viewport {
        &mut self.viewport
    }

    /// The Output inspector state.
    pub fn inspection(&self) -> &OutputInspection {
        &self.inspection
    }

    /// The pane layout.
    pub fn layout(&self) -> &PanelLayout {
        &self.layout
    }

    /// The pane layout, mutably.
    pub fn layout_mut(&mut self) -> &mut PanelLayout {
        &mut self.layout
    }

    /// The open inspector tab.
    pub fn tab(&self) -> InspectorTab {
        self.tab
    }

    /// Open an inspector tab.
    pub fn set_tab(&mut self, tab: InspectorTab) {
        self.tab = tab;
    }

    /// The Save/Export dialog.
    pub fn artifact_dialog(&mut self) -> &mut ArtifactDialog {
        &mut self.artifact
    }

    /// The tool's file dialogs, so hosts and tests can deliver files.
    pub fn file_dialogs(&mut self) -> &mut FileDialogs {
        &mut self.dialogs
    }

    /// The Script Reference dialog.
    pub fn reference_dialog(&self) -> &ReferenceDialog {
        &self.reference
    }

    /// The preview error, when the preview could not draw or rejected a build.
    pub fn gpu_error(&self) -> Option<&str> {
        self.gpu_error.as_deref()
    }

    /// The standalone tool's page; `None` when hosted, where the host owns it.
    pub fn page(&mut self) -> Option<&mut EditorPage> {
        self.page.as_mut()
    }

    /// Where a named control was last drawn on the standalone page (`run`, `save`, `export`, `view`, `shaded`, …).
    pub fn control_rect(&self, name: &str) -> Option<egui::Rect> {
        self.page.as_ref()?.rect(name)
    }

    /// Where a parameter's main control (or the Parameters tab's `search`, `undo`, and `redo`) was last drawn.
    pub fn parameter_rect(&self, name: &str) -> Option<egui::Rect> {
        parameter_targets(name).iter().find_map(|target| self.control_rect(target))
    }

    /// Open a file the author chose, as the Open dialog does (hosts that read files themselves, and tests).
    pub fn open_file(&mut self, name: &str, text: &str) {
        self.handle_opened(FilePurpose::OpenDocument, name, text.as_bytes(), None);
    }

    /// The Examples library.
    pub fn assets(&self) -> &[FormLibraryAsset] {
        &self.assets
    }

    /// Whether a replacement is waiting for confirmation.
    pub fn confirmation_pending(&self) -> bool {
        self.replacement.is_some()
    }

    /// Answer the pending replacement confirmation.
    pub fn confirm_replacement(&mut self, replace: bool) {
        if let Some(replacement) = self.replacement.take()
            && replace
        {
            self.load(replacement.source);
        }
    }

    /// Open an Examples asset by path (asking first when the study has edits).
    pub fn open_example(&mut self, path: &str) -> Result<(), String> {
        let asset =
            self.assets.iter().find(|asset| asset.path == path).ok_or_else(|| format!("{path} is not an example."))?;
        let document =
            open_form_library_asset(asset, &self.assets).map_err(|error| format!("Could not open {path}: {error}"))?;
        let source = DocumentSource {
            document,
            file_name: asset.filename.clone(),
            files: Some(library_reader(&self.assets)),
            path: asset.path.clone(),
            disk_root: None,
        };
        self.replace_with(source, "Replace this study with an example? Save first if you want to keep your edits.");
        Ok(())
    }

    /// Replace the study, or ask first when it has edits.
    fn replace_with(&mut self, source: DocumentSource, prompt: &'static str) {
        if self.session.has_edits() {
            self.replacement = Some(PendingReplacement {
                prompt,
                source,
            });
        } else {
            self.load(source);
        }
    }

    /// Load a document into every view.
    fn load(&mut self, source: DocumentSource) {
        let DocumentSource {
            document,
            file_name,
            files,
            path,
            disk_root,
        } = source;
        self.disk_root = disk_root;
        self.session.set_files(files, &path);
        self.drafts = Ok(());
        self.drafts_replaced = true;
        self.parameters.clear();
        self.materials.reset();
        self.variants.reset();
        self.inspection.reset(&mut self.viewport);
        self.editor.set_diagnostics(Vec::new());
        self.editor.reset_history();
        self.session.load(document);
        self.file_name = Some(file_name);
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Frame work
    // -----------------------------------------------------------------------------------------------------------------

    /// Advance the compile lifecycle and file dialogs; called every frame before drawing.
    pub fn update(&mut self) {
        while let Some(event) = self.session.update() {
            self.handle_session_event(event);
        }
        if let Some(event) = self.dialogs.poll() {
            self.handle_file_event(event);
        }
    }

    /// Wait for the outstanding build and show it, as frames would (tests and captures).
    pub fn finish_build(&mut self) {
        if let Some(event) = self.session.finish_build() {
            self.handle_session_event(event);
        }
    }

    fn handle_session_event(&mut self, event: SessionEvent) {
        match event {
            SessionEvent::BuildReady {
                data,
                milliseconds,
                frame,
            } => {
                let accepted = (*data).clone();
                match self.inspection.update(*data, frame, &mut self.viewport) {
                    Ok(()) => {
                        self.session.accept_build(accepted, milliseconds);
                        self.editor.set_diagnostics(Vec::new());
                        self.gpu_error = None;
                    }
                    Err(error) => {
                        self.session.reject_preview("");
                        self.gpu_error = Some(error);
                    }
                }
            }
            SessionEvent::BuildRejected(diagnostic) => {
                self.editor.set_diagnostics(vec![ScriptDiagnostic::from(&diagnostic)]);
            }
        }
    }

    fn start_file(&mut self, purpose: FilePurpose, request: Result<(), joy_engine::development::FileDialogError>) {
        match request {
            Ok(()) => self.file_purpose = Some(purpose),
            Err(error) => self.session.set_status(error.to_string(), StatusState::Error),
        }
    }

    fn handle_file_event(&mut self, event: FileDialogEvent) {
        let Some(purpose) = self.file_purpose.take() else {
            return;
        };
        match (purpose, event) {
            (
                FilePurpose::Artifact {
                    kind,
                    format,
                    contents,
                },
                FileDialogEvent::Saved {
                    ..
                },
            ) => {
                if kind == ArtifactKind::Save {
                    let format = if format == "form" { SaveFormat::Form } else { SaveFormat::Instance };
                    self.session.save_completed(format, &contents, !cfg!(target_arch = "wasm32"));
                    if let Some(name) = self.pending_save_name.take() {
                        self.file_name = Some(name);
                    }
                }
                self.artifact.completed();
            }
            (
                FilePurpose::Artifact {
                    ..
                },
                FileDialogEvent::Cancelled,
            ) => {
                self.pending_save_name = None;
                self.artifact.cancelled();
            }
            (
                FilePurpose::Artifact {
                    ..
                },
                FileDialogEvent::Failed(message),
            ) => {
                self.pending_save_name = None;
                self.artifact.failed(message);
            }
            (purpose, FileDialogEvent::Opened(file)) => {
                self.handle_opened(purpose, &file.name, file.contents.as_bytes(), file.path.as_deref())
            }
            (FilePurpose::ImportMesh(name), FileDialogEvent::Failed(message)) => {
                self.parameters.messages.insert(name, message);
            }
            (
                FilePurpose::ExportMaterialX
                | FilePurpose::ImportMaterialX
                | FilePurpose::ChooseTexture {
                    ..
                },
                FileDialogEvent::Failed(message),
            ) => {
                self.materials.message = message;
            }
            (_, FileDialogEvent::Failed(message)) => self.session.set_status(message, StatusState::Error),
            (
                FilePurpose::ExportMaterialX,
                FileDialogEvent::Saved {
                    ..
                },
            ) => {
                self.materials.message = "MaterialX saved.".into();
            }
            _ => {}
        }
    }

    fn handle_opened(&mut self, purpose: FilePurpose, name: &str, bytes: &[u8], location: Option<&std::path::Path>) {
        match purpose {
            FilePurpose::OpenDocument => {
                let text = String::from_utf8_lossy(bytes);
                // A file opened from disk reads its script and modules from beside it.
                let (files, path, disk_root) = match location.and_then(disk_reader) {
                    Some((files, path, root)) => (Some(files), path, Some(root)),
                    None => (None, String::new(), None),
                };
                match Session::read_project_file(name, &text, &path, files.as_ref()) {
                    Ok(document) => {
                        self.raw_form = false;
                        let source = DocumentSource {
                            document,
                            file_name: name.to_owned(),
                            files,
                            path,
                            disk_root,
                        };
                        self.replace_with(
                            source,
                            "Replace this study with the opened file? Save first to keep your edits.",
                        );
                    }
                    Err(error) => self.session.set_status(error.to_string(), StatusState::Error),
                }
            }
            FilePurpose::ImportMesh(parameter) => match import_glb_mesh(bytes, name) {
                Ok(mesh) => {
                    self.session.set_override(&parameter, Some(mesh));
                    self.parameters.messages.insert(parameter, "Geometry loaded.".into());
                }
                Err(error) => {
                    self.parameters.messages.insert(parameter, error);
                }
            },
            FilePurpose::ChooseTexture {
                material,
                field,
            } => {
                let result = image_data_url(bytes)
                    .and_then(|source| with_texture(self.session.materials(), &material, field, Some(source)));
                match result {
                    Ok(materials) => {
                        self.materials.message.clear();
                        self.session.set_materials(materials);
                    }
                    Err(error) => self.materials.message = error,
                }
            }
            FilePurpose::ImportMaterialX => {
                let result = String::from_utf8(bytes.to_vec())
                    .map_err(|_| "MaterialX source must be text.".to_owned())
                    .and_then(|text| import_materialx(&text).map_err(|error| error.0))
                    .and_then(|imported| {
                        let count = imported.len();
                        merge_materialx(self.session.materials(), imported).map(|merged| (merged, count))
                    });
                match result {
                    Ok((merged, count)) => {
                        self.session.set_materials(merged);
                        self.materials.message = format!(
                            "Imported {count} materials. Matching names were updated; existing textures were preserved."
                        );
                    }
                    Err(error) => self.materials.message = error,
                }
            }
            FilePurpose::ExportMaterialX
            | FilePurpose::Artifact {
                ..
            } => {}
        }
    }

    /// The text a standalone save writes. A referencing instance whose script was edited writes that script back
    /// beside it on disk first; where it cannot (browsers, the read-only library), the instance is saved packed so the
    /// edits are kept.
    fn instance_contents(&mut self, format: SaveFormat) -> Result<String, String> {
        if format == SaveFormat::Form {
            return self.session.save_contents(format);
        }
        let Some((path, source)) = self.session.script_dependency() else {
            return self.session.save_contents(format);
        };
        match &self.disk_root {
            Some(root) => {
                std::fs::write(root.join(&path), &source)
                    .map_err(|error| format!("Cannot write the instance's script {path}: {error}"))?;
                self.session.mark_script_saved();
                self.session.save_contents(format)
            }
            None => {
                self.session.set_status(
                    format!("{path} can't be written here, so this instance was saved with its script packed."),
                    StatusState::Ready,
                );
                serialize_document(&self.session.document().packed()).map_err(|error| error.to_string())
            }
        }
    }

    /// Produce and write a confirmed Save or Export.
    fn write_artifact(&mut self, request: ArtifactRequest) {
        let filter = FileFilter::new(request.format.label, &[request.format.id]);
        let produced = match request.kind {
            ArtifactKind::Save => {
                let format = if request.format.id == "form" { SaveFormat::Form } else { SaveFormat::Instance };
                let ready = if format == SaveFormat::Instance { self.drafts.clone() } else { Ok(()) };
                ready.and_then(|()| self.instance_contents(format)).map(|text| (text.clone().into_bytes(), Some(text)))
            }
            ArtifactKind::Export => {
                let format = match request.format.id {
                    "glb" => ExportFormat::Glb,
                    "obj" => ExportFormat::Obj,
                    "ply" => ExportFormat::Ply,
                    _ => ExportFormat::Json,
                };
                self.session.export(format).map(|bytes| (bytes, None))
            }
        };
        match produced {
            Ok((bytes, text)) => {
                let title = request.kind.title();
                let save = match &text {
                    Some(text) => SaveRequest::text(title, &request.name, filter, text.clone()),
                    None if request.format.id == "glb" => SaveRequest::binary(title, &request.name, filter, bytes),
                    None => {
                        SaveRequest::text(title, &request.name, filter, String::from_utf8_lossy(&bytes).into_owned())
                    }
                };
                if request.kind == ArtifactKind::Save {
                    self.pending_save_name = Some(request.name.clone());
                }
                let started = self.dialogs.save(save);
                match started {
                    Ok(()) => {
                        self.file_purpose = Some(FilePurpose::Artifact {
                            kind: request.kind,
                            format: request.format.id,
                            contents: text.unwrap_or_default(),
                        })
                    }
                    Err(error) => self.artifact.failed(error.to_string()),
                }
            }
            Err(error) => self.artifact.failed(error),
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Interface
    // -----------------------------------------------------------------------------------------------------------------

    /// Draw what the page leaves to egui and the renderer: the script editor and the preview's pointer input.
    fn draw_surfaces(&mut self, context: &egui::Context) {
        if self.has_dialog()
            && let Some(focused) = context.memory(|memory| memory.focused())
        {
            // The keyboard belongs to the dialog, so that Escape closes it even when the author was writing script.
            context.memory_mut(|memory| memory.surrender_focus(focused));
        }
        if let Some(rect) = self.script_rect {
            let response = surface(context, "form-editor-script-area", rect, |ui| {
                ui.painter().rect_filled(rect, 0.0, colors::script());
                self.editor.show(ui, &mut self.session.source)
            });
            self.cursor = (response.line, response.column);
            if response.changed {
                self.session.source_changed();
            }
            if response.run_requested {
                self.session.compile();
            }
        }
        let window = context.content_rect().size();
        let pane = self.viewport_rect.map(|rect| PaneRect {
            min: Vec2::new(rect.min.x, rect.min.y),
            size: Vec2::new(rect.width(), rect.height()),
        });
        self.viewport.set_pane(pane, Vec2::new(window.x, window.y));
        if let Some(rect) = self.viewport_rect {
            let actions = surface(context, "form-editor-viewport-area", rect, |ui| {
                viewport_input(ui, rect, egui::Id::new("form-editor-viewport"))
            });
            self.apply_viewport_actions(actions);
        }
    }

    /// Move the camera and select elements as the author's gestures ask.
    fn apply_viewport_actions(&mut self, actions: ViewportActions) {
        match actions.drag {
            Some((ViewportGesture::Orbit, delta)) => self.viewport.orbit(Vec2::new(delta.x, delta.y)),
            Some((ViewportGesture::Pan, delta)) => self.viewport.pan(Vec2::new(delta.x, delta.y)),
            None => {}
        }
        if actions.zoom != 0.0 {
            self.viewport.zoom(actions.zoom);
        }
        for shortcut in actions.shortcuts {
            self.viewport.shortcut(match shortcut {
                ViewportShortcut::Frame => "f",
                ViewportShortcut::Reset => "0",
                ViewportShortcut::Left => "arrowleft",
                ViewportShortcut::Right => "arrowright",
                ViewportShortcut::Up => "arrowup",
                ViewportShortcut::Down => "arrowdown",
            });
        }
        if let Some(point) = actions.click {
            let picked = self.viewport.pick(Vec2::new(point.x, point.y));
            // A pick opens the attribute table on the element it selected.
            self.attributes_open |= picked.is_some();
            self.inspection.pick(picked, &mut self.viewport);
        }
    }

    /// Save and Open's keyboard shortcuts, which a host keeps for its own.
    fn handle_shortcuts(&mut self, context: &egui::Context) {
        if self.replacement.is_some() {
            return;
        }
        let pressed = |key| context.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, key));
        if pressed(egui::Key::S) {
            self.artifact.open(ArtifactKind::Save, &self.document_stem());
        }
        if pressed(egui::Key::O) {
            self.choose_document();
        }
    }

    /// The open document's file name, or an untitled `.form` name from the study's display name.
    fn document_file_name(&self) -> String {
        self.file_name.clone().unwrap_or_else(|| format!("{}.form", file_stem(&self.session.name)))
    }

    /// The open document's file name without its extension, as Save and Export suggest it.
    fn document_stem(&self) -> String {
        let file_name = self.document_file_name();
        match file_name.rsplit_once('.') {
            Some((stem, _)) if !stem.is_empty() => stem.to_owned(),
            _ => file_name,
        }
    }

    /// Ask for a `.form` script or `.forminst` instance (or an older `.formlab` document) to open.
    fn choose_document(&mut self) {
        let request = OpenRequest::text(
            "Open",
            FileFilter::new("FORM documents", &["forminst", "form", "formlab", "txt", "json"]),
        )
        .maximum_bytes(joy_engine::form::DOCUMENT_FILE_BYTES);
        let started = self.dialogs.open(request);
        self.start_file(FilePurpose::OpenDocument, started);
    }
}

impl Default for FormEditor {
    fn default() -> Self {
        Self::new()
    }
}

/// The file name at the end of a project or library path.
fn file_name_of(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_owned()
}

/// What kind of document a file name holds, as the project bar labels it.
fn document_kind(file_name: &str) -> &'static str {
    let lower = file_name.to_ascii_lowercase();
    if lower.ends_with(".forminst") || lower.ends_with(".formlab") {
        "FORM INSTANCE"
    } else if lower.ends_with(".form") {
        "FORM SCRIPT"
    } else {
        "FORM DOCUMENT"
    }
}

/// The backend label beside the preview (`JOY ENGINE / WEBGPU`).
fn backend_label(backend: GpuBackend) -> String {
    format!("JOY ENGINE / {}", backend.label().to_uppercase())
}

impl App for FormEditor {
    fn start(&mut self, context: &mut StartContext<'_>) -> AppResult {
        self.backend = backend_label(context.capabilities.backend);
        if let Err(error) = self.viewport.prepare(context.renderer) {
            self.gpu_error = Some(error);
        }
        self.session.compile();
        Ok(())
    }

    fn simulation(&mut self, _frame: &mut Frame<'_>) -> AppResult {
        self.update();
        Ok(())
    }

    fn render(&mut self, _frame: &mut Frame<'_>, target: &mut RenderTarget<'_>) -> AppResult {
        if let Err(error) = self.viewport.render(target) {
            self.gpu_error = Some(error);
        }
        Ok(())
    }

    fn game_page(&mut self) -> Option<&mut GamePage> {
        self.page.as_mut().map(EditorPage::page)
    }

    fn ui(&mut self, context: &egui::Context, _frame: &mut Frame<'_>) {
        if !self.themed {
            // A hosting editor owns the theme; standalone, the saved choice applies.
            if self.hosting == ToolHosting::Standalone {
                editor_shell::restore_theme(context, self.theme_storage.as_ref());
            } else {
                joy_engine::runtime::theme::apply_editor(context);
            }
            self.themed = true;
        }
        if let Some(mut page) = self.page.take() {
            self.handle_shortcuts(context);
            page.build(|ui, fields| {
                self.build_header(ui, fields, context);
                self.build_workbench(ui, fields);
            });
            self.page = Some(page);
        }
        self.draw_surfaces(context);
    }
}

impl AuthoringTool for FormEditor {
    fn tool_name(&self) -> &'static str {
        "FORM EDITOR"
    }

    fn document_extensions(&self) -> &'static [&'static str] {
        &["form", "forminst"]
    }

    fn open_document(&mut self, document: ToolDocument) -> Result<(), String> {
        let file_name = document.name.rsplit(['/', '\\']).next().unwrap_or(&document.name).to_owned();
        let raw = file_name.to_ascii_lowercase().ends_with(".form");
        let opened = if raw {
            if document.contents.chars().count() > crate::document::MAXIMUM_SOURCE_LENGTH {
                return Err("Script size limit is 200,000 characters.".into());
            }
            FormDocument::from_script(&file_name, &document.contents)
        } else {
            Session::read_project_file(&file_name, &document.contents, &document.path, self.host_files.as_ref())
                .map_err(|error| error.to_string())?
        };
        self.raw_form = raw;
        let files = if document.path.is_empty() { None } else { self.host_files.clone() };
        self.load(DocumentSource {
            document: opened,
            file_name,
            files,
            path: document.path,
            disk_root: None,
        });
        Ok(())
    }

    fn save_document(&mut self, name: &str) -> Result<String, String> {
        if name.to_ascii_lowercase().ends_with(".form") {
            return self.session.save_contents(SaveFormat::Form);
        }
        self.drafts.clone()?;
        self.session.save_contents(SaveFormat::Instance)
    }

    fn save_dependencies(&self) -> Vec<ToolDocument> {
        self.session
            .script_dependency()
            .map(|(path, contents)| ToolDocument {
                name: path.rsplit('/').next().unwrap_or(&path).to_owned(),
                contents,
                path,
            })
            .into_iter()
            .collect()
    }

    fn set_file_reader(&mut self, reader: Option<ToolFileReader>) {
        self.host_files = reader;
    }

    fn has_unsaved_changes(&self) -> bool {
        self.session.has_edits()
    }

    fn mark_saved(&mut self) {
        // The host writes an edited referenced script with the instance (see `save_dependencies`).
        self.session.mark_saved();
        self.session.mark_script_saved();
    }

    fn page_styles(&self) -> &'static str {
        STYLES
    }

    fn build_toolbar(&mut self, ui: &mut PageUi<'_>, _fields: &mut PageFields, _context: &egui::Context) {
        self.build_run_controls(ui);
    }

    fn build_page(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, _context: &egui::Context) {
        self.build_workbench(ui, fields);
    }

    fn preview_state(&self) -> Option<ToolPreviewState> {
        Some(match self.session.preview_state() {
            PreviewState::Accepted => ToolPreviewState::Current,
            PreviewState::Pending => ToolPreviewState::Pending,
            PreviewState::Failed => ToolPreviewState::Failed,
        })
    }

    fn set_hosting(&mut self, hosting: ToolHosting) {
        if matches!(hosting, ToolHosting::Hosted { .. }) {
            self.session.set_recovery(None);
            self.page = None;
        }
        self.hosting = hosting;
    }

    fn activated(&mut self, context: &mut StartContext<'_>) {
        self.backend = backend_label(context.capabilities.backend);
        context.renderer.set_post_process(PostProcessSettings::DEFAULT);
        let _ = context.renderer.set_scene_effects(None);
        if let Err(error) = self.viewport.prepare(context.renderer) {
            self.gpu_error = Some(error);
        }
    }
}

/// A project reader for a file opened from disk: rooted at the file system root (or drive), so instances and scripts
/// can reach scripts and modules in any folder above them. Returns the reader, the file's path relative to that root,
/// and the root itself. Browsers have no locations, so they never get here.
fn disk_reader(location: &std::path::Path) -> Option<(ToolFileReader, String, std::path::PathBuf)> {
    let root = location.ancestors().last()?.to_path_buf();
    let relative = location.strip_prefix(&root).ok()?.to_string_lossy().replace('\\', "/");
    let base = root.clone();
    let reader: ToolFileReader = std::sync::Arc::new(move |path: &str| {
        std::fs::read_to_string(base.join(path)).map_err(|error| error.to_string())
    });
    Some((reader, relative, root))
}

/// Show `add_contents` over `rect` of the window, which the page leaves for egui.
fn surface<Output>(
    context: &egui::Context,
    id: &str,
    rect: egui::Rect,
    add_contents: impl FnOnce(&mut egui::Ui) -> Output,
) -> Output {
    egui::Area::new(egui::Id::new(id))
        .fixed_pos(rect.min)
        .constrain(false)
        .movable(false)
        .fade_in(false)
        .show(context, |ui| {
            ui.set_min_size(rect.size());
            ui.set_max_size(rect.size());
            ui.set_clip_rect(rect);
            ui.scope_builder(UiBuilder::new().max_rect(rect), add_contents).inner
        })
        .inner
}
