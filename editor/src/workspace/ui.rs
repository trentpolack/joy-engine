// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The workspace's page: the header with the project menu, Run Project, and Save File; the Content Browser (search, type
//! filter, refresh, New, Import, rows with rename and delete, Project Details, and Documentation); document tabs with
//! conflict and return bars; repair views; dialogs; and the status footer.
//!
//! It is HTML and CSS, built with the authoring kit's [`page`] controls and `assets/editor-workspace.css`. The active
//! tab's editor builds its own panels in the document body. What still draws with egui (script text, and a viewport's
//! gizmos) goes into slots the page leaves, in [`WorkspaceView::show`], which also handles the shortcuts: egui receives
//! the keys the page did not use.

use std::collections::HashMap;

use joy_engine::development::editor_shell::{
    StatusTone,
    document_glyph,
    document_tool_name,
    restore_theme,
};
use joy_engine::development::page::{
    self,
    Action,
    DialogChoice,
    EditorPage,
    PageFields,
    PageUi,
    TextField,
    Tone,
    icons,
};
use joy_engine::development::{
    FileDialogEvent,
    FileDialogs,
    FileFilter,
    OpenRequest,
    ScriptEditor,
    ScriptSyntax,
    ToolPreviewState,
};
use joy_engine::egui::{
    self,
    Key,
    KeyboardShortcut,
    Modifiers,
    Rect,
};
use joy_engine::runtime::Storage;
use joy_engine::theme::colors;

use super::asset_types::{
    DEFAULT_NEW_ASSET_KIND,
    NEW_ASSET_KINDS,
    new_asset_hint,
};
use super::constants::{
    CONTENT_BROWSER_DEFAULT_WIDTH,
    CONTENT_BROWSER_MAXIMUM_WIDTH,
    CONTENT_BROWSER_MINIMUM_WIDTH,
    DIVIDER_KEY_STEP,
};
use super::main::{
    Confirmation,
    Outcome,
    SourceView,
    TabContent,
    Workspace,
};
use super::play::PlayState;
use crate::interaction::widgets::{
    ControlMap,
    region,
};
use crate::level::ui::LevelUi;

/// The workspace's own style sheet, for [`EditorPage::new`].
pub const STYLES: &str = include_str!("../../assets/editor-workspace.css");

/// Keys that, with Alt, switch to the first nine document tabs.
const TAB_KEYS: [Key; 9] =
    [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
/// The search field's name.
const SEARCH: &str = "search";
/// The space the active document's remaining egui content draws in.
const SOURCE_SLOT: &str = "source-slot";

/// Asset type filters: value and label.
const FILTERS: [(&str, &str); 5] = [
    ("form", "FORM"),
    ("materiallab", "Materials"),
    ("joyfx", "Effects"),
    ("joylevel", "Levels"),
    ("joyobject", "Objects"),
];

/// A modal dialog.
#[derive(Clone, Debug, PartialEq)]
enum Dialog {
    /// Confirm discarding work.
    Confirm(Confirmation),
    /// Rename an asset; the text is the new name beneath `assets/`.
    Rename { path: String, text: String },
    /// Open a project folder by path.
    OpenFolder { text: String },
    /// The workspace guide.
    Documentation,
}

/// The inline New form.
#[derive(Clone, Debug, PartialEq, Eq)]
struct NewAssetForm {
    kind: String,
    name: String,
}

/// Commands the editor shell performs after the UI pass.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewCommands {
    /// The author confirmed quitting with unsaved edits.
    pub quit: bool,
}

/// Owns workspace UI state: dialogs, the New form, focus requests, and the level editor's UI.
pub struct WorkspaceView {
    /// The rectangles of what egui drew in the latest frame, by name; the page has its own.
    pub controls: ControlMap,
    /// The level editor's UI state.
    pub level: LevelUi,
    /// The region the active tab's editor fills, in logical points.
    pub document_rect: Rect,
    /// Import's file picker; tests deliver files through it.
    pub file_dialogs: FileDialogs,
    source_editors: HashMap<String, ScriptEditor>,
    source_rect: Option<Rect>,
    dialog: Option<Dialog>,
    new_asset: Option<NewAssetForm>,
    focus_search: bool,
    commands: ViewCommands,
    // Where the chosen theme persists.
    storage: Option<Storage>,
}

impl WorkspaceView {
    /// Fresh UI state; editor panel widths persist in `storage`.
    pub fn new(storage: Option<Storage>) -> Self {
        Self {
            controls: ControlMap::default(),
            level: LevelUi::new(storage.clone()),
            document_rect: Rect::NOTHING,
            file_dialogs: FileDialogs::new(),
            source_editors: HashMap::new(),
            source_rect: None,
            dialog: None,
            new_asset: None,
            focus_search: false,
            commands: ViewCommands::default(),
            storage,
        }
    }

    /// Apply the saved editor theme; call during the first UI pass.
    pub fn restore_theme(&self, context: &egui::Context) {
        restore_theme(context, self.storage.as_ref());
    }

    /// Ask the author to confirm quitting with unsaved edits.
    pub fn confirm_quit(&mut self) {
        self.dialog = Some(Dialog::Confirm(Confirmation::Quit));
    }

    /// Whether a modal dialog is open.
    pub fn dialog_open(&self) -> bool {
        self.dialog.is_some()
    }

    /// Commands collected during the last pass.
    pub fn take_commands(&mut self) -> ViewCommands {
        std::mem::take(&mut self.commands)
    }

    /// Build the page for one frame, then draw the active editor's egui content into the slots it leaves.
    pub fn show(&mut self, context: &egui::Context, page: &mut EditorPage, workspace: &mut Workspace) {
        self.controls.clear();
        self.poll_dialogs(workspace);
        self.shortcuts(context, page, workspace);
        page.build(|ui, fields| self.build(ui, fields, context, workspace));
        self.source_view(context, workspace);
        if let Some((level, _)) = workspace.active_level() {
            self.level.show(context, page, level, &mut self.controls);
        }
        workspace.route_level_requests();
    }

    fn build(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        context: &egui::Context,
        workspace: &mut Workspace,
    ) {
        fields.set_scope("");
        self.header(ui, context, workspace);
        ui.class("workspace-body").id("workspace-body").element("div", |ui| {
            let mut layout = workspace.layout();
            if !layout.content_browser_collapsed && !workspace.maximized {
                let width =
                    layout.content_browser_width.clamp(CONTENT_BROWSER_MINIMUM_WIDTH, CONTENT_BROWSER_MAXIMUM_WIDTH);
                self.content_browser(ui, fields, workspace, width);

                let moved = page::Divider::show(ui, fields, "assets-divider");
                let next = if moved.reset {
                    CONTENT_BROWSER_DEFAULT_WIDTH
                } else {
                    moved.position.unwrap_or(width) + (moved.steps * DIVIDER_KEY_STEP)
                };
                let next = next.clamp(CONTENT_BROWSER_MINIMUM_WIDTH, CONTENT_BROWSER_MAXIMUM_WIDTH);
                if next != width {
                    layout.content_browser_width = next;
                    workspace.set_layout(layout);
                }
            }
            ui.class("document-area").id("document-area").element("section", |ui| {
                self.document_area(ui, fields, context, workspace);
            });
        });
        self.footer(ui, workspace);
        fields.set_scope("");
        self.dialogs(ui, fields, workspace);
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Shortcuts
    // -----------------------------------------------------------------------------------------------------------------

    fn shortcuts(&mut self, context: &egui::Context, page: &EditorPage, workspace: &mut Workspace) {
        if self.dialog.is_some() {
            return;
        }
        let save = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
        let search = KeyboardShortcut::new(Modifiers::COMMAND, Key::P);
        if context.input_mut(|input| input.consume_shortcut(&save)) {
            workspace.save_active();
        }
        if context.input_mut(|input| input.consume_shortcut(&search)) {
            self.reveal_search(workspace);
        }

        // Ctrl/Cmd+O opens a project folder (native builds); Alt+1 through Alt+9 switch to that document tab. Tab
        // switching and F2 yield to a focused text field, where macOS Option+digit types a character.
        let open = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
        if cfg!(not(target_arch = "wasm32")) && context.input_mut(|input| input.consume_shortcut(&open)) {
            self.ask_for_folder();
        }
        let typing = context.text_edit_focused() || page.is_typing();
        for (index, key) in TAB_KEYS.iter().enumerate().filter(|_| !typing) {
            let shortcut = KeyboardShortcut::new(Modifiers::ALT, *key);
            if !context.input_mut(|input| input.consume_shortcut(&shortcut)) {
                continue;
            }
            if let Some(path) = workspace.tabs().get(index).map(|tab| tab.document.path.clone()) {
                workspace.activate(&path);
            }
        }
        if !typing
            && context.input(|input| input.key_pressed(Key::F2))
            && let Some(path) = workspace.selected_asset().map(str::to_owned)
        {
            self.begin_rename(workspace, &path);
        }
        if !typing && workspace.maximized && context.input(|input| input.key_pressed(Key::Escape)) {
            workspace.maximized = false;
        }
    }

    /// Show and focus the search field (Cmd/Ctrl+P), from anywhere including a tool.
    pub fn reveal_search(&mut self, workspace: &mut Workspace) {
        workspace.maximized = false;
        let mut layout = workspace.layout();
        layout.content_browser_collapsed = false;
        workspace.set_layout(layout);
        self.focus_search = true;
    }

    fn ask_for_folder(&mut self) {
        self.dialog = Some(Dialog::OpenFolder {
            text: String::new(),
        });
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Header and footer
    // -----------------------------------------------------------------------------------------------------------------

    /// The header: the mark, Open… (projects, recent folders, and Open Folder), the Content Browser, Run Project, the
    /// theme, the active file's state, and Save.
    fn header(&mut self, ui: &mut PageUi<'_>, context: &egui::Context, workspace: &mut Workspace) {
        ui.class("workspace-header bar").id("workspace-header").element("header", |ui| {
            let (brand, ()) = ui.class("brand").id("brand").element("div", |ui| {
                ui.class("brand-mark").text("J");
                ui.class("brand-name").text("JOY");
                ui.class("brand-product").text("EDITOR");
            });
            ui.tooltip(&brand, concat!("Joy Editor ", env!("CARGO_PKG_VERSION")));
            self.open_menu(ui, workspace);
            let project = workspace.project_summary().map_or("", |project| project.name.as_str());
            page::label(ui, "project-name", "project", project);
            ui.class("spread").element("div", |_| {});

            let browser_visible = !workspace.layout().content_browser_collapsed && !workspace.maximized;
            let browser = Action::new("assets-toggle", "Content Browser").pressed(browser_visible);
            if browser.tip("Show or hide the Content Browser").clicked(ui) {
                workspace.maximized = false;
                let mut layout = workspace.layout();
                layout.content_browser_collapsed = browser_visible;
                workspace.set_layout(layout);
            }
            play_button(ui, workspace);
            page::theme_menu(ui, "theme-menu", context, self.storage.as_ref());
            save_controls(ui, workspace);
        });
    }

    /// Open…: switch between the workspace's projects and recent folders, or open another project folder.
    fn open_menu(&mut self, ui: &mut PageUi<'_>, workspace: &mut Workspace) {
        let mut chosen = None;
        let mut folder = None;
        let mut browse = false;
        page::menu(ui, "open-menu", "Open…", |ui| {
            if cfg!(not(target_arch = "wasm32")) {
                browse = page::menu_item(ui, "open-folder", "Project folder or .joyproject…", "⌘O", false);
            }
            page::caption(ui, "Projects");
            for project in workspace.projects() {
                let current = project.id == workspace.project();
                let name = format!("project:{}", project.id);
                if page::menu_item(ui, &name, &project.name, "", current) && !current {
                    chosen = Some(project.id.clone());
                }
            }
            if !workspace.recent_folders().is_empty() {
                page::caption(ui, "Recent folders");
            }
            for path in workspace.recent_folders() {
                if page::menu_item(ui, &format!("recent:{path}"), path, "", false) {
                    folder = Some(path.clone());
                }
            }
        });
        if browse {
            self.ask_for_folder();
        }
        if let Some(id) = chosen {
            let outcome = workspace.select_project(&id, false);
            self.handle(outcome);
        }
        if let Some(path) = folder {
            let outcome = workspace.open_folder(&path);
            self.handle(outcome);
        }
    }

    /// The status bar: the active file and the latest message on the left, the active editor's context on the right.
    fn footer(&mut self, ui: &mut PageUi<'_>, workspace: &mut Workspace) {
        let level_context = workspace.active_level().map(|(level, _)| self.level.status_context(level));
        let right = level_context.unwrap_or_else(|| format!("{} assets · Joy Engine", workspace.files().len()));
        let left = match workspace.active_tab() {
            Some(tab) => format!("{} · {}", tab.file_name(), workspace.status()),
            None => workspace.status().to_owned(),
        };
        ui.class("workspace-footer bar").id("workspace-footer").element("footer", |ui| {
            ui.class("status-dot").element("span", |_| {});
            page::label(ui, "status-line", "status", &left);
            page::label(ui, "footer-context", "file-count", &right);
        });
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Content Browser
    // -----------------------------------------------------------------------------------------------------------------

    fn content_browser(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, workspace: &mut Workspace, width: f32) {
        ui.style(&format!("width: {width}px"));
        page::element(ui, "aside", "content-browser panel", "content-browser", |ui| {
            ui.class("browser-title").id("browser-title").element("div", |ui| {
                page::caption(ui, "Content Browser");
                let refresh = Action::new("refresh", "").icon(icons::REFRESH).tone(Tone::Accent);
                if refresh.tip("Refresh content").clicked(ui) {
                    workspace.refresh_files();
                    workspace.set_status("Content refreshed.");
                }
            });

            ui.class("asset-search").id("asset-search").element("div", |ui| {
                TextField::live(SEARCH, &mut workspace.search, "Find an asset…", ui);
                if std::mem::take(&mut self.focus_search) {
                    fields.request_focus(SEARCH);
                }
                filter_menu(ui, fields, workspace);
            });

            ui.class("asset-actions").id("asset-actions").element("div", |ui| {
                let writable = workspace.writable();
                if Action::new("new-asset", "+ New").tone(Tone::Accent).enabled(writable).clicked(ui) {
                    self.new_asset = Some(NewAssetForm {
                        kind: DEFAULT_NEW_ASSET_KIND.to_owned(),
                        name: String::new(),
                    });
                    fields.request_focus("new-asset-name");
                }
                if Action::new("import-asset", "Import").tone(Tone::Accent).enabled(writable).clicked(ui) {
                    self.begin_import(workspace);
                }
            });
            self.new_asset_form(ui, workspace);
            ui.class("hint").text("Import FORM, material, JOYFX, level, or object files.");

            page::element(ui, "div", "file-tree scroll", "files", |ui| self.file_rows(ui, workspace));
            project_details(ui, workspace);
            ui.class("documentation");
            if Action::new("workspace-help-open", "Documentation").clicked(ui) {
                self.dialog = Some(Dialog::Documentation);
            }
        });
    }

    fn new_asset_form(&mut self, ui: &mut PageUi<'_>, workspace: &mut Workspace) {
        let Some(form) = self.new_asset.as_mut() else {
            return;
        };
        let mut create = false;
        let mut cancel = false;
        page::element(ui, "div", "new-asset-form", "new-asset-form", |ui| {
            field_row(ui, "Type", |ui| {
                let kinds = NEW_ASSET_KINDS.iter().copied();
                if let Some(kind) = page::choice(ui, "new-asset-type", &form.kind, kinds) {
                    form.kind = kind.to_owned();
                }
            });
            field_row(ui, "Name", |ui| {
                create = TextField::live("new-asset-name", &mut form.name, "asset-name", ui);
            });
            ui.class("hint").text(new_asset_hint(&form.kind));
            ui.class("row").id("new-asset-actions").element("div", |ui| {
                create |= Action::new("new-asset-create", "Create").tone(Tone::Primary).clicked(ui);
                cancel = Action::new("cancel-new-asset", "Cancel").clicked(ui);
            });
        });
        let created = create && workspace.create_asset(&form.name, &form.kind).is_ok();
        if created || cancel {
            self.new_asset = None;
        }
    }

    fn file_rows(&mut self, ui: &mut PageUi<'_>, workspace: &mut Workspace) {
        let files: Vec<_> = workspace.filtered_files().into_iter().cloned().collect();
        let mut folder = String::new();
        let mut open = None;
        let mut rename = None;
        let mut delete = None;
        for file in &files {
            if file.folder() != folder {
                folder = file.folder().to_owned();
                ui.class("folder-name").id(("folder", &folder)).text(&folder);
            }
            let path = file.path.as_str();
            let selected = workspace.selected_asset() == Some(path);
            ui.class(if selected { "file-item selected" } else { "file-item" });
            ui.id(path).element("div", |ui| {
                let classes = if selected { "file-row selected" } else { "file-row" };
                let (row, ()) = page::element(ui, "button", classes, &format!("row:{path}"), |ui| {
                    asset_icon(ui, path, &file.kind);
                    ui.class("name").text(file.file_name());
                });
                page::set_attribute(ui, row.node(), "title", Some(path));
                if row.clicked() {
                    open = Some(path.to_owned());
                }
                ui.context_menu(row.node(), |ui| {
                    if page::menu_item(ui, "rename-asset", "Rename", "F2", false) {
                        rename = Some(path.to_owned());
                    }
                });
                ui.class("file-actions").id("file-actions").element("div", |ui| {
                    page::more_menu(ui, &format!("more:{path}"), "Asset actions", |ui| {
                        if page::menu_item(ui, "rename-asset", "Rename", "F2", false) {
                            rename = Some(path.to_owned());
                        }
                    });
                    let name = format!("delete:{path}");
                    let trash = Action::new(&name, "").icon(icons::TRASH).tone(Tone::Danger).tip("Delete asset");
                    if trash.clicked(ui) {
                        delete = Some(path.to_owned());
                    }
                });
            });
        }
        if files.is_empty() {
            ui.class("folder-name").text("No matching assets.");
        }
        if let Some(path) = open {
            workspace.select_asset(&path);
            let _ = workspace.open(&path);
        }
        if let Some(path) = rename {
            self.begin_rename(workspace, &path);
        }
        if let Some(path) = delete {
            let outcome = workspace.delete_asset(&path, false);
            self.handle(outcome);
        }
    }

    fn begin_rename(&mut self, workspace: &mut Workspace, path: &str) {
        if workspace.check_modifiable(path, "renaming").is_ok() {
            let text = path.strip_prefix("assets/").unwrap_or(path).to_owned();
            self.dialog = Some(Dialog::Rename {
                path: path.to_owned(),
                text,
            });
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Documents
    // -----------------------------------------------------------------------------------------------------------------

    fn document_area(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        context: &egui::Context,
        workspace: &mut Workspace,
    ) {
        self.source_rect = None;
        self.tab_strip(ui, workspace);
        let Some(path) = workspace.active_path().map(str::to_owned) else {
            self.empty_state(ui, workspace);
            return;
        };
        fields.set_scope(&path);
        self.toolbar(ui, fields, context, workspace, &path);
        self.document_bar(ui, workspace);

        // Elements of one document are never another's, so focus and scrolling stay with it.
        let (body, ()) = page::element(ui, "div", "document-body", "document-body", |ui| {
            ui.id(("document", &path)).class("document-body").element("div", |ui| {
                self.document_body(ui, fields, context, workspace, &path);
            });
        });
        self.document_rect = page::drawn_rect(ui, body.node()).unwrap_or(Rect::NOTHING);
    }

    fn document_body(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        context: &egui::Context,
        workspace: &mut Workspace,
        path: &str,
    ) {
        let mut created = false;
        if let Some((level, mut access)) = workspace.active_level() {
            self.level.build(ui, fields, level, &mut access);
            created = !access.created.is_empty();
        }
        if created {
            workspace.refresh_files();
        }
        match workspace.active_tab_mut().map(|tab| &mut tab.content) {
            Some(TabContent::Tool(tool)) if tool.started() => tool.tool_mut().build_page(ui, fields, context),
            Some(TabContent::Source(view)) => {
                ui.class("source-view").id("source-view").element("div", |ui| {
                    let (classes, heading) = match &view.message {
                        Some(message) => (
                            "source-message error-text",
                            format!(
                                "Preview unavailable. {}. Edit the source below and save to retry.",
                                message.trim_end_matches('.')
                            ),
                        ),
                        None => {
                            ("source-message", "Source view. Save File writes this text to the project.".to_owned())
                        }
                    };
                    page::label(ui, classes, &format!("source-message:{path}"), &heading);
                    self.source_rect = page::slot(ui, SOURCE_SLOT);
                });
            }
            _ => {}
        }
    }

    fn tab_strip(&mut self, ui: &mut PageUi<'_>, workspace: &mut Workspace) {
        let mut activate = None;
        let mut close = None;
        ui.class("document-tabs bar").id("document-tabs").element("div", |ui| {
            for tab in workspace.tabs() {
                let path = tab.document.path.as_str();
                let active = workspace.active_path() == Some(path);
                ui.class(if active { "document-tab active" } else { "document-tab" });
                ui.id(path).element("div", |ui| {
                    let (name, ()) = page::element(ui, "button", "name", &format!("tab:{path}"), |ui| {
                        let kind = path.rsplit('.').next().unwrap_or_default();
                        asset_icon(ui, path, kind);
                        ui.text(tab.file_name());
                        if tab.document.conflict.is_some() {
                            ui.class("tab-marker conflict").element("span", |_| {});
                        } else if tab.dirty() {
                            ui.class("tab-marker").element("span", |_| {});
                        }
                    });
                    let title = format!("{} / {path}", workspace.project());
                    page::set_attribute(ui, name.node(), "title", Some(&title));
                    if name.clicked() {
                        activate = Some(path.to_owned());
                    }
                    let (button, ()) = page::element(ui, "button", "close", &format!("close:{path}"), |ui| {
                        ui.class("icon").html(icons::CLOSE);
                    });
                    page::set_attribute(ui, button.node(), "aria-label", Some(&format!("Close {path}")));
                    if button.clicked() {
                        close = Some(path.to_owned());
                    }
                });
            }
        });
        if let Some(path) = close {
            let outcome = workspace.close(&path, false);
            self.handle(outcome);
        } else if let Some(path) = activate {
            workspace.activate(&path);
        }
    }

    /// The active document's toolbar: its tool, the tool's actions, and Focus Viewport.
    fn toolbar(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        context: &egui::Context,
        workspace: &mut Workspace,
        path: &str,
    ) {
        ui.class("document-toolbar bar").id("document-toolbar").element("div", |ui| {
            ui.class("tool-badge").id("tool-badge").text(document_tool_name(path));
            let mut created = false;
            if let Some((level, mut access)) = workspace.active_level() {
                self.level.build_toolbar(ui, level, &mut access);
                created = !access.created.is_empty();
            }
            if created {
                workspace.refresh_files();
            }

            let maximized = workspace.maximized;
            let Some(TabContent::Tool(tool)) = workspace.active_tab_mut().map(|tab| &mut tab.content) else {
                return;
            };
            if tool.started() {
                tool.tool_mut().build_toolbar(ui, fields, context);
            }
            ui.class("spread").element("div", |_| {});
            if let Some(preview) = tool.preview_state() {
                let tone = match preview {
                    ToolPreviewState::Current => StatusTone::Good,
                    ToolPreviewState::Pending => StatusTone::Pending,
                    ToolPreviewState::Failed => StatusTone::Problem,
                };
                page::status(ui, "tool-preview-state", preview.label(), tone);
            }
            let label = if maximized { "Restore Layout" } else { "Focus Viewport" };
            let focus = Action::new("lab-maximize", label).tip("Give the tool the whole document area");
            if focus.pressed(maximized).clicked(ui) {
                workspace.maximized = !maximized;
            }
        });
    }

    /// The way back to the document a source was opened from, and what to do about a file that changed on disk.
    fn document_bar(&mut self, ui: &mut PageUi<'_>, workspace: &mut Workspace) {
        let conflict = workspace.active_tab().is_some_and(|tab| tab.document.conflict.is_some());
        let owner = workspace.return_path().map(str::to_owned);
        if owner.is_none() && !conflict {
            return;
        }
        ui.class(if conflict { "document-bar conflict bar" } else { "document-bar bar" });
        ui.id("document-bar").element("div", |ui| {
            if let Some(owner) = owner {
                let name = owner.rsplit('/').next().unwrap_or(&owner);
                if Action::new("return-owner", &format!("← {name}")).tone(Tone::Accent).clicked(ui) {
                    workspace.return_to_owner();
                }
            }
            if conflict {
                ui.class("spread").text("This file changed on disk. Your edits are still here.");
                if Action::new("reload-disk", "Use Disk Version").tone(Tone::Danger).clicked(ui) {
                    let outcome = workspace.reload_disk(false);
                    self.handle(outcome);
                }
                if Action::new("keep-local", "Keep My Edits").clicked(ui) {
                    workspace.keep_local();
                }
            }
        });
    }

    fn empty_state(&mut self, ui: &mut PageUi<'_>, workspace: &mut Workspace) {
        ui.class("empty-state").id("empty-state").element("div", |ui| {
            ui.class("empty-mark").text("J");
            ui.element("h1", |ui| ui.text("A place for your next idea."));
            ui.class("empty-copy").element("div", |ui| {
                ui.class("empty-line").text("Open a FORM, particle, or level asset from the project.");
                ui.class("empty-line").text("Edit it here. See it in the game.");
            });
            if Action::new("open-first", "Open Project Content").tone(Tone::Primary).clicked(ui)
                && let Some(first) = workspace.files().first().map(|file| file.path.clone())
            {
                let _ = workspace.open(&first);
            }
            ui.class("empty-foot").text("Same files. One workspace.");
        });
    }

    /// Draw the active source or repair view's script editor into its slot.
    fn source_view(&mut self, context: &egui::Context, workspace: &mut Workspace) {
        let Some(rect) = self.source_rect.filter(Rect::is_positive) else {
            return;
        };
        let Some(tab) = workspace.active_tab_mut() else {
            return;
        };
        let path = tab.document.path.clone();
        let TabContent::Source(SourceView {
            text,
            ..
        }) = &mut tab.content
        else {
            return;
        };
        region(context, "joy-editor-source", rect, colors::document(), egui::Order::Middle, |ui| {
            let editor = self.source_editors.entry(path.clone()).or_insert_with(|| source_editor(&path));
            let response = editor.show(ui, text);
            if response.changed {
                tab.document.edit(text.clone());
            }
            self.controls.mark(format!("repair:{path}"), response.response);
        });
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Dialogs
    // -----------------------------------------------------------------------------------------------------------------

    fn dialogs(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, workspace: &mut Workspace) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut open = true;
        // What replaces this dialog: a follow-up question, or itself while it stays open.
        let next = match &mut dialog {
            Dialog::Confirm(confirmation) => page::dialog(ui, "confirm-dialog", "Please confirm", &mut open, |ui| {
                ui.class("prompt").text(confirmation.message());
                match page::dialog_actions(ui, "dialog", confirmation.action(), Tone::Danger)? {
                    DialogChoice::Confirmed => Some(self.confirmed(workspace, confirmation)),
                    DialogChoice::Cancelled => Some(None),
                }
            }),
            Dialog::Rename {
                path,
                text,
            } => page::dialog(ui, "rename-dialog", "Rename asset", &mut open, |ui| {
                ui.class("prompt").text(format!("Rename {path} to:"));
                focus_when_new(ui, fields, "rename-field");
                let submitted = TextField::live("rename-field", text, "", ui);
                match page::dialog_actions(ui, "dialog", "Rename", Tone::Primary) {
                    Some(DialogChoice::Cancelled) => Some(None),
                    choice if submitted || choice.is_some() => {
                        workspace.rename_asset(path, text).is_ok().then_some(None)
                    }
                    _ => None,
                }
            }),
            Dialog::OpenFolder {
                text,
            } => page::dialog(ui, "folder-dialog", "Open project", &mut open, |ui| {
                ui.class("prompt").text("A Joy project folder, one with a project.joyproject manifest:");
                focus_when_new(ui, fields, "folder-field");
                let submitted = TextField::live("folder-field", text, "/path/to/project", ui);
                match page::dialog_actions(ui, "dialog", "Open", Tone::Primary) {
                    Some(DialogChoice::Cancelled) => Some(None),
                    choice if submitted || choice.is_some() => match workspace.open_folder(text.trim()) {
                        Outcome::Done => Some(None),
                        Outcome::Confirm(question) => Some(Some(Dialog::Confirm(question))),
                        Outcome::Blocked => None,
                    },
                    _ => None,
                }
            }),
            Dialog::Documentation => {
                page::dialog(ui, "workspace-help", "Joy Editor Documentation", &mut open, documentation)
            }
        };
        self.dialog = match next.flatten() {
            Some(replacement) => replacement,
            None => open.then_some(dialog),
        };
    }

    /// Do what the author confirmed; returns a follow-up question.
    fn confirmed(&mut self, workspace: &mut Workspace, confirmation: &Confirmation) -> Option<Dialog> {
        let outcome = match confirmation {
            Confirmation::SwitchProject(id) => workspace.select_project(id, true),
            Confirmation::CloseTab(path) => workspace.close(path, true),
            Confirmation::DeleteAsset(path) => workspace.delete_asset(path, true),
            Confirmation::ReloadDisk(_) => workspace.reload_disk(true),
            Confirmation::Quit => {
                self.commands.quit = true;
                Outcome::Done
            }
        };
        match outcome {
            Outcome::Confirm(question) => Some(Dialog::Confirm(question)),
            _ => None,
        }
    }

    /// Ask for a file to import through the platform file dialog.
    fn begin_import(&mut self, workspace: &mut Workspace) {
        let filter =
            FileFilter::new("Joy assets", &["form", "forminst", "materiallab", "joyfx", "joylevel", "joyobject"]);
        let request = OpenRequest::text("Import asset", filter).maximum_bytes(crate::server::MAXIMUM_ASSET_BYTES);
        if let Err(error) = self.file_dialogs.open(request) {
            workspace.set_status(error.to_string());
        }
    }

    /// Import a file the picker produced; existing project files are never replaced.
    fn poll_dialogs(&mut self, workspace: &mut Workspace) {
        while let Some(event) = self.file_dialogs.poll() {
            match event {
                FileDialogEvent::Opened(file) => match file.contents.text() {
                    Some(text) => {
                        let _ = workspace.import_asset(&file.name, text);
                    }
                    None => workspace.set_status(format!("{} is not a text asset.", file.name)),
                },
                FileDialogEvent::Failed(message) => workspace.set_status(message),
                FileDialogEvent::Cancelled
                | FileDialogEvent::Saved {
                    ..
                } => {}
            }
        }
    }

    /// Show the question for a confirmation outcome.
    fn handle(&mut self, outcome: Outcome) {
        if let Outcome::Confirm(confirmation) = outcome {
            self.dialog = Some(Dialog::Confirm(confirmation));
        }
    }
}

/// Run Project or Stop for the selected project's game in its own window; hidden where games cannot start (browser builds
/// and read-only examples).
fn play_button(ui: &mut PageUi<'_>, workspace: &mut Workspace) {
    if !workspace.can_play() {
        return;
    }
    if let PlayState::Running {
        project,
    } = workspace.play_state()
    {
        let tip = format!("Stop {project}");
        if Action::new("play", "Stop").icon(icons::STOP).tone(Tone::Accent).tip(&tip).clicked(ui) {
            workspace.stop_play();
        }
        return;
    }
    let play = Action::new("play", "Run Project").icon(icons::PLAY).tone(Tone::Primary);
    if play.tip("Run this project's game in its own window; saved assets reload live").clicked(ui) {
        workspace.play();
    }
}

/// The active file's state, Save File, and, for read-only projects, Download.
fn save_controls(ui: &mut PageUi<'_>, workspace: &mut Workspace) {
    let tab = workspace.active_tab();
    let dirty = tab.is_some_and(|tab| tab.dirty());
    let saving = tab.is_some_and(|tab| tab.document.saving);
    let conflict = tab.is_some_and(|tab| tab.document.conflict.is_some());
    let (state, tone) = match tab {
        None if workspace.writable() => ("Local files", StatusTone::Quiet),
        None => ("Read-only examples", StatusTone::Quiet),
        Some(_) if saving => ("File: Saving…", StatusTone::Pending),
        Some(_) if conflict => ("File: Disk conflict", StatusTone::Problem),
        Some(_) if dirty => ("File: Unsaved", StatusTone::Pending),
        Some(_) if !workspace.writable() => ("File: Bundled example", StatusTone::Quiet),
        Some(_) => ("File: Saved", StatusTone::Good),
    };
    let can_save = dirty && !saving && !conflict && workspace.writable();
    let can_download = tab.is_some() && !workspace.writable();
    page::status(ui, "document-state", state, tone);
    if can_download && Action::new("download", "Download").clicked(ui) {
        download_active(workspace);
    }
    if Action::new("save", "Save File").tone(Tone::Primary).shortcut("⌘ S").enabled(can_save).clicked(ui) {
        workspace.save_active();
    }
}

/// The Content Browser's type filter: every checked type shows.
fn filter_menu(ui: &mut PageUi<'_>, fields: &mut PageFields, workspace: &mut Workspace) {
    let count = workspace.filters().len();
    let tip = if count > 0 { format!("Filter assets, {count} types selected") } else { "Filter assets".to_owned() };
    let funnel = Action::new("filter-toggle", "").icon(icons::FILTER).tone(Tone::Accent).pressed(count > 0);
    page::popover(ui, fields, funnel.tip(&tip), |ui, _| {
        if Action::new("filter-all", "All types").tone(Tone::Accent).clicked(ui) {
            workspace.clear_filters();
        }
        for (kind, label) in FILTERS {
            let mut checked = workspace.filters().contains(kind);
            if page::checkbox(ui, &format!("filter:{kind}"), label, &mut checked) {
                workspace.toggle_filter(kind);
            }
        }
    });
}

/// What the project's manifest says: where it is and what its game can load.
fn project_details(ui: &mut PageUi<'_>, workspace: &Workspace) {
    ui.class("project-details").id("project-details-host").element("div", |ui| {
        page::collapsible(ui, "project-details", "Project Details", false, |ui| {
            let Some(project) = workspace.project_summary() else {
                return;
            };
            ui.element("strong", |ui| ui.text(&project.name));
            ui.class("code").text(&project.location);
            for capability in &project.manifest.capabilities {
                let enabled = capability.features.iter().filter(|(_, enabled)| **enabled);
                let features: Vec<&str> = enabled.map(|(name, _)| name.as_str()).collect();
                let features = match features.as_slice() {
                    [] => "No optional renderer features".to_owned(),
                    features => features.join(" · "),
                };
                ui.id(&capability.id).element("div", |ui| {
                    ui.class("capability").text(&capability.label);
                    ui.class("hint").text(capability.extensions.join(", "));
                    ui.class("hint").text(&features);
                });
            }
        });
    });
}

/// The square mark of an asset's type.
fn asset_icon(ui: &mut PageUi<'_>, path: &str, kind: &str) {
    ui.class("asset-icon").class(&format!("kind-{kind}")).text(document_glyph(path));
}

/// A muted label beside its control.
fn field_row<Output>(ui: &mut PageUi<'_>, text: &str, build: impl FnOnce(&mut PageUi<'_>) -> Output) -> Output {
    let (_, output) = ui.class("field-row").id(("field-row", text)).element("div", |ui| {
        ui.class("field-label").text(text);
        build(ui)
    });
    output
}

/// Give a dialog's field the keyboard when the dialog opens.
fn focus_when_new(ui: &mut PageUi<'_>, fields: &mut PageFields, name: &str) {
    if ui.document().element_by_id(name).is_none() {
        fields.request_focus(name);
    }
}

/// The workspace guide's sections. They never close the dialog themselves.
fn documentation(ui: &mut PageUi<'_>) -> Option<Option<Dialog>> {
    for (title, body) in super::documentation::SECTIONS {
        ui.class("help-section").id(title).element("section", |ui| {
            ui.element("h3", |ui| ui.text(title));
            for paragraph in body {
                ui.id(paragraph).text(paragraph);
            }
        });
    }
    None
}

/// A script editor for a source or repair view, highlighted for the file's language.
fn source_editor(path: &str) -> ScriptEditor {
    let id = ("joy-editor-source", path.to_owned());
    match crate::server::extension_of(path).as_str() {
        ".form" => ScriptEditor::new(id, ScriptSyntax::form())
            .with_catalog(joy_engine::form::form_language_catalog())
            .with_document_symbols(joy_engine::form::form_document_symbols),
        ".forminst" | ".materiallab" | ".joyfx" | ".joylevel" | ".joyobject" | ".joyproject" | ".json" => {
            ScriptEditor::new(id, ScriptSyntax::json())
        }
        _ => ScriptEditor::new(id, ScriptSyntax::plain()),
    }
}

/// Hand the active document's current text to the browser (or the working directory natively).
fn download_active(workspace: &mut Workspace) {
    let Some(tab) = workspace.active_tab() else {
        return;
    };
    let name = tab.file_name().to_owned();
    let text = tab.document.text.clone();
    let message = match joy_engine::runtime::save_text_file(&name, &text) {
        Ok(location) => format!("Downloaded {location}"),
        Err(error) => error.to_string(),
    };
    workspace.set_status(message);
}
