// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! [`JoyfxEditorTool`]: JOYFX EDITOR as a [`App`] (standalone window or page) and an [`AuthoringTool`] (a Joy Editor
//! tab). It wires the session, the interface, and the engine renderer together: the simulation phase advances the
//! session, the render phase draws the accepted effect into the preview region the last interface pass left open, and
//! the UI phase builds the page and what egui draws into it.
//!
//! Standalone, the tool owns its page, restores and saves its working draft through `runtime::Storage`, and owns Open and
//! Save. Hosted, it builds its panels into the editor's page, writes no recovery drafts, hides its header and footer, and
//! the editor owns files through [`AuthoringTool::open_document`] and [`AuthoringTool::save_document`].

use joy_engine::development::page::{
    Action,
    EditorPage,
    PageFields,
    PageUi,
};
use joy_engine::development::{
    AuthoringTool,
    ToolDocument,
    ToolHosting,
    ToolPreviewState,
    editor_shell,
};
use joy_engine::egui;
use joy_engine::game_ui::GamePage;
use joy_engine::math::Vec2;
use joy_engine::runtime::{
    App,
    AppResult,
    Frame,
    RenderTarget,
    StartContext,
    Storage,
};

use crate::compose_panel::live_checkbox;
use crate::constants::STORAGE_APPLICATION;
use crate::document::write_asset;
use crate::interface::Interface;
use crate::session::{
    JoyfxEditor,
    PreviewState,
};
use crate::viewport::{
    PreviewRegion,
    post_process_settings,
};

/// The tool's display name.
pub const TOOL_NAME: &str = "JOYFX EDITOR";

/// Document extensions the tool opens.
pub const DOCUMENT_EXTENSIONS: [&str; 1] = ["joyfx"];

/// The tool's own style sheet, added to the shared editor styles.
const STYLES: &str = include_str!("../assets/joyfx-editor.css");

/// JOYFX EDITOR: session, interface, and renderer wiring.
pub struct JoyfxEditorTool {
    session: JoyfxEditor,
    interface: Interface,
    hosting: ToolHosting,
    render_error: Option<String>,
    /// The standalone tool's page; a hosted tab uses its editor's.
    page: Option<EditorPage>,
    /// Whether the standalone tool restored the author's theme.
    themed: bool,
}

impl Default for JoyfxEditorTool {
    fn default() -> Self {
        Self::new()
    }
}

impl JoyfxEditorTool {
    /// A standalone tool with recovery and layout preferences in the per-user JOYFX EDITOR storage.
    pub fn new() -> Self {
        Self::with_storage(Some(Storage::new(STORAGE_APPLICATION)))
    }

    /// A tool with explicit storage (`None` for a hosted tab or tests: no recovery, default layout).
    pub fn with_storage(storage: Option<Storage>) -> Self {
        Self {
            session: JoyfxEditor::new(storage.clone()),
            interface: Interface::new(storage, false),
            hosting: ToolHosting::Standalone,
            render_error: None,
            page: None,
            themed: false,
        }
    }

    /// The session.
    pub fn session(&self) -> &JoyfxEditor {
        &self.session
    }

    /// The session, for hosts and tests.
    pub fn session_mut(&mut self) -> &mut JoyfxEditor {
        &mut self.session
    }

    /// The interface state, for hosts and tests.
    pub fn interface_mut(&mut self) -> &mut Interface {
        &mut self.interface
    }

    /// The standalone tool's page, for the shell and tests; `None` while hosted.
    pub fn page_mut(&mut self) -> Option<&mut EditorPage> {
        if self.hosting != ToolHosting::Standalone {
            return None;
        }
        Some(self.page.get_or_insert_with(|| EditorPage::new(&[STYLES])))
    }

    /// The last render failure, shown over the preview.
    pub fn render_error(&self) -> Option<&str> {
        self.render_error.as_deref()
    }
}

impl App for JoyfxEditorTool {
    fn start(&mut self, context: &mut StartContext<'_>) -> AppResult {
        context.renderer.set_post_process(post_process_settings());
        let label = context.capabilities.backend.label().to_uppercase();
        self.interface.set_backend_label(if label == "WEBGL" { "WEBGL 2".to_owned() } else { label });
        Ok(())
    }

    fn simulation(&mut self, frame: &mut Frame<'_>) -> AppResult {
        self.session.frame(f64::from(frame.time.elapsed_seconds));
        Ok(())
    }

    fn render(&mut self, frame: &mut Frame<'_>, target: &mut RenderTarget<'_>) -> AppResult {
        let size = frame.viewport.logical_size;
        let region = self
            .interface
            .region()
            .filter(|region| region.size.x > 1.0 && region.size.y > 1.0)
            .unwrap_or_else(|| PreviewRegion::full(size));
        let region = PreviewRegion {
            viewport_size: size,
            ..region
        };
        self.session.frame_pending_effect(region.size.max(Vec2::ONE));
        // The viewport borrows the session's effect read-only while drawing.
        let (viewport, effect) = self.session.viewport_and_effect();
        let result = viewport.render(target, effect, region);
        // A preview failure is shown over the viewport instead of stopping the tool.
        self.render_error = result.err();
        Ok(())
    }

    fn game_page(&mut self) -> Option<&mut GamePage> {
        self.page_mut().map(EditorPage::page)
    }

    fn ui(&mut self, context: &egui::Context, _frame: &mut Frame<'_>) {
        if self.hosting == ToolHosting::Standalone {
            if !self.themed {
                editor_shell::restore_theme(context, self.interface.theme_storage());
                self.themed = true;
            }
            // Out of the tool while it builds, since building needs the rest of the tool.
            let mut page = self.page.take().unwrap_or_else(|| EditorPage::new(&[STYLES]));
            page.build(|ui, fields| self.build_page(ui, fields, context));
            self.page = Some(page);
        }
        self.interface.shortcuts(context, &mut self.session);
    }
}

impl AuthoringTool for JoyfxEditorTool {
    fn tool_name(&self) -> &'static str {
        TOOL_NAME
    }

    fn document_extensions(&self) -> &'static [&'static str] {
        &DOCUMENT_EXTENSIONS
    }

    fn open_document(&mut self, document: ToolDocument) -> Result<(), String> {
        let asset = crate::document::read_asset(&document.contents)?;
        self.session.load_document(asset);
        Ok(())
    }

    fn save_document(&mut self, _name: &str) -> Result<String, String> {
        self.session.require_valid_drafts()?;
        Ok(write_asset(self.session.asset()))
    }

    fn has_unsaved_changes(&self) -> bool {
        self.session.has_unsaved_changes()
    }

    fn mark_saved(&mut self) {
        self.session.mark_saved();
    }

    fn page_styles(&self) -> &'static str {
        STYLES
    }

    fn build_toolbar(&mut self, ui: &mut PageUi<'_>, _fields: &mut PageFields, _context: &egui::Context) {
        if Action::new("apply", "Apply").tip("Apply the draft to the preview (Ctrl/Cmd+Enter)").clicked(ui) {
            self.session.apply(false);
        }
        live_checkbox(ui, &mut self.session);
    }

    fn build_page(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, context: &egui::Context) {
        self.interface.build(ui, fields, context, &mut self.session, self.render_error.as_deref());
    }

    fn preview_state(&self) -> Option<ToolPreviewState> {
        Some(match (self.session.preview_state(), self.session.error().is_some()) {
            (_, true) => ToolPreviewState::Failed,
            (PreviewState::Pending, false) => ToolPreviewState::Pending,
            (PreviewState::Live, false) => ToolPreviewState::Current,
        })
    }

    fn set_hosting(&mut self, hosting: ToolHosting) {
        let hosted = matches!(hosting, ToolHosting::Hosted { .. });
        if hosted != matches!(self.hosting, ToolHosting::Hosted { .. }) {
            // Hosted tabs leave files and recovery to the editor.
            self.session.set_storage(if hosted { None } else { Some(Storage::new(STORAGE_APPLICATION)) });
            self.interface.set_hosted(hosted);
            self.page = None;
        }
        self.hosting = hosting;
    }

    fn activated(&mut self, context: &mut StartContext<'_>) {
        context.renderer.set_post_process(post_process_settings());
    }
}
