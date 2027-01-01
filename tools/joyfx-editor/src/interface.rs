// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The JOYFX EDITOR interface, built as page controls: the header with Open, Save, and the script reference; the project
//! bar; the [compose](crate::compose_panel), [preview](crate::preview_panel), and effect parameter panels side by side;
//! the dialogs; and the keyboard shortcuts.
//!
//! The page leaves two spaces: egui edits scripts in one and reads the preview camera's input in the other, where the
//! engine's render of the scene shows through. Their places are those of the page's last layout, one frame old.

use joy_engine::development::page::{
    self,
    Action,
    PageFields,
    PageUi,
    TextField,
    Tone,
};
use joy_engine::development::{
    FileDialogEvent,
    FileDialogs,
    FileFilter,
    MaximizeMode,
    OpenRequest,
    PaneLimits,
    PaneSide,
    PanelLayout,
    PanelLayoutOptions,
    SaveRequest,
    lab_values,
};
use joy_engine::egui;
use joy_engine::game_ui::{
    PageEventKind,
    PageKey,
    PageNode,
    PageUser,
};
use joy_engine::math::Vec2;
use joy_engine::runtime::Storage;

use crate::compose_panel::ComposePanel;
use crate::constants::PANEL_LAYOUT_KEY;
use crate::document::export_file_name;
use crate::examples::{
    EMITTER_PRESETS,
    EXAMPLES,
};
use crate::parameter_controls::parameter_cards;
use crate::preview_panel::{
    PreviewContext,
    PreviewPanel,
};
use crate::script_reference::script_reference;
use crate::session::JoyfxEditor;
use crate::viewport::PreviewRegion;

/// Product name in the standalone header.
const PRODUCT_NAME: &str = "JOYFX EDITOR";
/// Most characters an effect's name holds.
const MAXIMUM_NAME_CHARACTERS: usize = 80;
/// The element that holds the keyboard after a click on a button, so Space and R keep controlling playback.
const KEYBOARD_REST: &str = "joyfx-keyboard";
/// Classes of what keeps the keyboard while it is open.
const FOCUS_KEEPERS: [&str; 3] = ["ru-popup", "ru-menu open", "joy-dialog"];
/// An arrow leaving a box: save a copy elsewhere.
const EXPORT_ICON: &str = r#"<svg viewBox="0 0 16 16"><path d="M5 3h8v8M13 3L3.5 12.5"/></svg>"#;

/// What a pending file dialog is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DialogPurpose {
    OpenEffect,
    SaveEffect,
    UploadTexture,
}

/// Something a panel asks the interface to do once the page is built, so values typed in the same frame are entered
/// first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Apply the document to the preview.
    Apply,
    /// Choose an effect file to open.
    OpenEffect,
    /// Choose where to save the effect.
    SaveEffect,
    /// Choose a PNG for the selected emitter.
    UploadTexture,
    /// Choose an emitter to add.
    AddEmitter,
    /// Show the script reference.
    OpenReference,
    /// Hide or show a side panel.
    TogglePane(PaneSide),
}

/// Interface state that is not document data.
pub struct Interface {
    layout: PanelLayout,
    compose: ComposePanel,
    preview: PreviewPanel,
    reference_open: bool,
    chooser_open: bool,
    dialogs: FileDialogs,
    dialog_purpose: Option<DialogPurpose>,
    notice: Option<String>,
    example_index: usize,
    hosted: bool,
    /// The document the fields' drafts belong to.
    generation: Option<u64>,
    /// Whether the author is typing into one of the page's fields.
    typing: bool,
    /// Whether the pointer, rather than the keyboard, last chose a control, and whether it is still pressed.
    pointer_chose: bool,
    pressing: bool,
    // Where the standalone theme choice persists.
    theme_storage: Option<Storage>,
}

/// What the three panels share while the page is built.
struct Panels<'a> {
    compose: &'a mut ComposePanel,
    preview: &'a mut PreviewPanel,
    lab: &'a mut JoyfxEditor,
    context: PreviewContext<'a>,
    hosted: bool,
    requests: &'a mut Vec<Request>,
}

impl Interface {
    /// Interface state with panel preferences from `storage` (none when hosted).
    pub fn new(storage: Option<Storage>, hosted: bool) -> Self {
        let options = PanelLayoutOptions {
            storage_key: PANEL_LAYOUT_KEY.to_owned(),
            left: PaneLimits {
                default_width: 320.0,
                minimum: 250.0,
                maximum: 600.0,
            },
            right: PaneLimits {
                default_width: 280.0,
                minimum: 220.0,
                maximum: 480.0,
            },
            maximize_mode: MaximizeMode::None,
            ..PanelLayoutOptions::default()
        };
        Self {
            layout: PanelLayout::new(options, storage.clone()),
            compose: ComposePanel::default(),
            preview: PreviewPanel::default(),
            reference_open: false,
            chooser_open: false,
            dialogs: FileDialogs::new(),
            dialog_purpose: None,
            notice: None,
            example_index: 0,
            hosted,
            generation: None,
            typing: false,
            pointer_chose: false,
            pressing: false,
            theme_storage: storage,
        }
    }

    /// Set the renderer label shown in the diagnostics bar (`WEBGPU`, `WEBGL 2`, `VULKAN`, …).
    pub fn set_backend_label(&mut self, label: impl Into<String>) {
        self.preview.set_backend_label(label.into());
    }

    /// Where the standalone theme choice persists.
    pub fn theme_storage(&self) -> Option<&Storage> {
        self.theme_storage.as_ref()
    }

    /// Switch between standalone chrome and a hosted tab.
    pub fn set_hosted(&mut self, hosted: bool) {
        self.hosted = hosted;
    }

    /// The space the page left for the preview, when it has been laid out.
    pub fn region(&self) -> Option<PreviewRegion> {
        let viewport = self.preview.viewport()?;
        Some(PreviewRegion {
            viewport_size: Vec2::ZERO,
            min: Vec2::new(viewport.left(), viewport.top()),
            size: Vec2::new(viewport.width(), viewport.height()),
        })
    }

    /// The file dialogs, for hosts and tests that deliver files.
    pub fn dialogs_mut(&mut self) -> &mut FileDialogs {
        &mut self.dialogs
    }

    /// Build the whole interface and apply the author's actions. `render_error` is the last failure to draw the preview.
    pub fn build(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        context: &egui::Context,
        lab: &mut JoyfxEditor,
        render_error: Option<&str>,
    ) {
        self.poll_dialogs(lab);
        if self.generation != Some(lab.generation()) {
            self.generation = Some(lab.generation());
            fields.clear();
        }

        let mut requests = Vec::new();
        ui.class(if self.hosted { "joyfx hosted" } else { "joyfx" });
        let (root, ()) = page::element(ui, "div", "", "joyfx-editor", |ui| {
            if !self.hosted {
                self.header(ui, context, &mut requests);
            }
            self.project_bar(ui, lab);
            self.panels(ui, fields, lab, render_error, &mut requests);
            if !self.hosted {
                footer(ui);
            }
            let (rest, ()) = page::element(ui, "div", "", KEYBOARD_REST, |_| {});
            page::set_attribute(ui, rest.node(), "tabindex", Some("-1"));

            lab.set_drafts_rejected(fields.has_rejected());
            self.dialogs(ui, lab);
        });
        self.keyboard(ui, fields, root.node(), &mut requests);
        for request in requests {
            self.carry_out(request, lab);
        }
    }

    /// Draw what egui owns into the spaces the page left, and take the shortcuts the page did not.
    pub fn show(&mut self, context: &egui::Context, lab: &mut JoyfxEditor) {
        self.shortcuts(context, lab);
        self.preview.show_viewport(context, lab);
        self.compose.show_script(context, lab);
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Actions
    // -----------------------------------------------------------------------------------------------------------------

    fn carry_out(&mut self, request: Request, lab: &mut JoyfxEditor) {
        match request {
            Request::Apply => {
                lab.apply(false);
            }
            Request::OpenEffect => self.request_file(DialogPurpose::OpenEffect, lab),
            Request::SaveEffect => self.request_file(DialogPurpose::SaveEffect, lab),
            Request::UploadTexture => self.request_file(DialogPurpose::UploadTexture, lab),
            Request::OpenReference => self.reference_open = true,
            Request::AddEmitter => match lab.require_valid_drafts() {
                Ok(()) => self.chooser_open = true,
                Err(message) => lab.show_error(message),
            },
            Request::TogglePane(side) => {
                self.layout.toggle(side);
            }
        }
    }

    /// Start a file dialog request and remember what it is for.
    fn request_file(&mut self, purpose: DialogPurpose, lab: &mut JoyfxEditor) {
        let result = match purpose {
            DialogPurpose::OpenEffect => self.dialogs.open(
                OpenRequest::text("Open particle effect", FileFilter::new("Particle effect", &["joyfx", "json"]))
                    .maximum_bytes(crate::document::MAX_ASSET_BYTES),
            ),
            DialogPurpose::UploadTexture => self.dialogs.open(
                OpenRequest::binary("Upload sprite texture", FileFilter::new("PNG image", &["png"]))
                    .maximum_bytes(crate::session::MAXIMUM_TEXTURE_UPLOAD_BYTES),
            ),
            DialogPurpose::SaveEffect => match lab.export_text() {
                Ok(text) => self.dialogs.save(SaveRequest::text(
                    "Save particle effect",
                    export_file_name(&lab.asset().name),
                    FileFilter::new("Particle effect", &["joyfx"]),
                    text,
                )),
                Err(_) => return,
            },
        };
        match result {
            Ok(()) => self.dialog_purpose = Some(purpose),
            Err(error) => lab.show_error(error.to_string()),
        }
    }

    /// Deliver finished dialog results to the session.
    fn poll_dialogs(&mut self, lab: &mut JoyfxEditor) {
        let Some(event) = self.dialogs.poll() else {
            return;
        };
        let purpose = self.dialog_purpose.take();
        match (purpose, event) {
            (Some(DialogPurpose::OpenEffect), FileDialogEvent::Opened(file)) => match file.contents.text() {
                Some(text) => {
                    if lab.open_text(text).is_ok() {
                        self.notice = Some(format!("Opened {}", file.name));
                    }
                }
                None => lab.show_error(format!("{} is not text.", file.name)),
            },
            (Some(DialogPurpose::UploadTexture), FileDialogEvent::Opened(file)) => {
                let _ = lab.upload_texture(file.contents.as_bytes());
            }
            (
                _,
                FileDialogEvent::Saved {
                    location,
                    ..
                },
            ) => {
                lab.mark_saved();
                self.notice = Some(format!("Saved {location}"));
            }
            (_, FileDialogEvent::Failed(message)) => lab.show_error(message),
            _ => {}
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Keyboard
    // -----------------------------------------------------------------------------------------------------------------

    /// Ctrl/Cmd+Enter in a page field applies what was typed. A button that was clicked gives the keyboard up, so Space
    /// keeps toggling playback instead of pressing it again; one reached with Tab keeps it.
    fn keyboard(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, root: PageNode, requests: &mut Vec<Request>) {
        self.typing = ui.document().input_hints(PageUser::FIRST).is_some();
        for event in fields.events_on(ui, root) {
            match event.kind {
                PageEventKind::Press {
                    ..
                } => (self.pointer_chose, self.pressing) = (true, true),
                PageEventKind::Release => self.pressing = false,
                PageEventKind::Key {
                    key,
                    ..
                } => {
                    self.pointer_chose = false;
                    if key == PageKey::Enter && (event.mods.ctrl || event.mods.meta) {
                        requests.push(Request::Apply);
                    }
                }
                _ => {}
            }
        }
        if self.pointer_chose && !self.pressing && !self.typing && focus_can_rest(ui) {
            fields.request_focus(KEYBOARD_REST);
        }
    }

    /// Document shortcuts: Ctrl/Cmd+Enter applies; Ctrl/Cmd+S saves and Ctrl/Cmd+O opens a `.joyfx` when standalone (a
    /// hosting editor owns saving and opening); Space toggles playback and R restarts outside text fields.
    fn shortcuts(&mut self, context: &egui::Context, lab: &mut JoyfxEditor) {
        let editing = self.typing || context.text_edit_focused();
        let standalone = !self.hosted;
        let (apply, space, restart, save, open) = context.input_mut(|input| {
            let apply = input.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter);
            let space = !editing && input.consume_key(egui::Modifiers::NONE, egui::Key::Space);
            let restart = !editing && input.consume_key(egui::Modifiers::NONE, egui::Key::R);
            let save = standalone && input.consume_key(egui::Modifiers::COMMAND, egui::Key::S);
            let open = standalone && input.consume_key(egui::Modifiers::COMMAND, egui::Key::O);
            (apply, space, restart, save, open)
        });
        let pressed = [(save, Request::SaveEffect), (open, Request::OpenEffect), (apply, Request::Apply)];
        for (_, request) in pressed.into_iter().filter(|(pressed, _)| *pressed) {
            self.carry_out(request, lab);
        }
        if space {
            lab.toggle_play();
        }
        if restart {
            lab.restart();
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Page
    // -----------------------------------------------------------------------------------------------------------------

    fn header(&mut self, ui: &mut PageUi<'_>, context: &egui::Context, requests: &mut Vec<Request>) {
        ui.class("joyfx-header bar").id("header").element("header", |ui| {
            ui.class("joyfx-title").element("h1", |ui| ui.text(PRODUCT_NAME));
            ui.class("joyfx-version").text(env!("CARGO_PKG_VERSION"));
            ui.class("spread").id("gap").element("div", |_| {});
            if Action::new("open", "Open").tip("Open a .joyfx asset (Ctrl/Cmd+O)").clicked(ui) {
                requests.push(Request::OpenEffect);
            }
            ui.class("joyfx-export");
            let save = Action::new("save-effect", "Save .joyfx").icon(EXPORT_ICON);
            if save.tip("Save the current definition as a portable .joyfx asset").clicked(ui) {
                requests.push(Request::SaveEffect);
            }
            if Action::new("reference", "?").tip("Script Reference").clicked(ui) {
                requests.push(Request::OpenReference);
            }
            page::theme_menu(ui, "theme", context, self.theme_storage.as_ref());
        });
    }

    fn project_bar(&mut self, ui: &mut PageUi<'_>, lab: &mut JoyfxEditor) {
        ui.class("joyfx-project bar").id("project").element("div", |ui| {
            ui.class("joyfx-project-dot").id("dot").element("i", |_| {});
            let mut name = lab.asset().name.clone();
            ui.class("joyfx-asset-name").id("name").element("div", |ui| {
                TextField::live("asset-name", &mut name, "Effect name", ui);
            });
            if name != lab.asset().name {
                lab.asset_mut().name = name.chars().take(MAXIMUM_NAME_CHARACTERS).collect();
                lab.document_changed();
            }
            ui.class("code joyfx-format").text("PARTICLE ASSET / .JOYFX");
            page::label(ui, "joyfx-notice spread", "notice", self.notice.as_deref().unwrap_or_default());

            ui.class("code joyfx-format").text("EXAMPLES");
            ui.class("joyfx-examples").id("examples").element("div", |ui| {
                let options = EXAMPLES.iter().map(|example| (example.label, example.label));
                let chosen = page::choice(ui, "examples", EXAMPLES[self.example_index].label, options);
                let Some(index) = EXAMPLES.iter().position(|example| Some(example.label) == chosen) else {
                    return;
                };
                if lab.load_example(index).is_ok() {
                    self.example_index = index;
                } else {
                    lab.show_error(lab_values::REPAIR_DRAFTS_MESSAGE);
                }
            });
        });
    }

    fn panels(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        lab: &mut JoyfxEditor,
        render_error: Option<&str>,
        requests: &mut Vec<Request>,
    ) {
        let hidden = [PaneSide::Left, PaneSide::Right].map(|side| self.layout.is_collapsed(side));
        let mut panels = Panels {
            compose: &mut self.compose,
            preview: &mut self.preview,
            lab,
            context: PreviewContext {
                hidden,
                render_error,
            },
            hosted: self.hosted,
            requests,
        };
        if hidden[0] {
            panels.compose.hide();
        }
        self.layout.build(
            ui,
            fields,
            &mut panels,
            |ui, fields, state| {
                state.compose.build(ui, fields, state.lab, state.hosted, state.requests);
            },
            |ui, fields, state| {
                state.preview.build(ui, fields, state.lab, &state.context, state.requests);
            },
            |ui, fields, state| parameter_panel(ui, fields, state.lab),
        );
    }

    fn dialogs(&mut self, ui: &mut PageUi<'_>, lab: &mut JoyfxEditor) {
        script_reference(ui, &mut self.reference_open);

        let mut chosen = None;
        let mut cancelled = false;
        page::dialog(ui, "emitter-chooser", "Add Emitter", &mut self.chooser_open, |ui| {
            ui.text("Insert one emitter into this effect.");
            for info in EMITTER_PRESETS {
                let name = format!("preset:{}", info.label);
                let (preset, ()) = page::element(ui, "button", "joy-button joyfx-preset", &name, |ui| {
                    ui.text(info.label);
                    ui.class("hint").text(info.description);
                });
                if preset.clicked() {
                    chosen = Some(info.preset);
                }
            }
            ui.class("dialog-actions").id("actions").element("div", |ui| {
                cancelled = Action::new("emitter-chooser-cancel", "Cancel").clicked(ui);
            });
        });
        if let Some(preset) = chosen
            && let Err(message) = lab.add_emitter(preset)
        {
            lab.show_error(message);
        }
        if cancelled || chosen.is_some() {
            self.chooser_open = false;
        }
    }
}

/// The values scripts read by name, with property undo.
fn parameter_panel(ui: &mut PageUi<'_>, fields: &mut PageFields, lab: &mut JoyfxEditor) {
    page::panel_heading(ui, Some("03"), "Effect Parameters", |ui| {
        let add = Action::new("add-parameter", "+ Add").tone(Tone::Accent).tip("Add Parameter");
        if add.clicked(ui)
            && let Err(message) = lab.add_parameter()
        {
            lab.show_error(message);
        }
    });
    page::element(ui, "div", "joyfx-parameters scroll", "parameters", |ui| {
        ui.class("row").id("history").element("div", |ui| {
            let undo = Action::new("undo-property", "Undo").tip("Undo property").enabled(lab.can_undo());
            if undo.clicked(ui) {
                lab.undo();
            }
            let redo = Action::new("redo-property", "Redo").tip("Redo property").enabled(lab.can_redo());
            if redo.clicked(ui) {
                lab.redo();
            }
        });
        parameter_cards(ui, fields, lab);
    });
}

fn footer(ui: &mut PageUi<'_>) {
    ui.class("joyfx-footer bar").id("footer").element("footer", |ui| {
        ui.class("joyfx-footer-brand").text("JOY-GAMES");
        ui.class("spread").text("/ JOYFX EDITOR");
        ui.text("LOCAL WORKSPACE · NO CLOUD REQUIRED");
    });
}

/// Whether the control with the keyboard would take Space for itself and can give the keyboard up: a button or checkbox,
/// outside every open menu and dialog, which keep it until they close.
fn focus_can_rest(ui: &mut PageUi<'_>) -> bool {
    let document = ui.document();
    let Some(focused) = document.focused(PageUser::FIRST) else {
        return false;
    };
    if document.attr(focused, "role") == Some("slider") || document.attr(focused, "id") == Some(KEYBOARD_REST) {
        return false;
    }
    let mut at = Some(focused);
    while let Some(node) = at {
        let classes = document.attr(node, "class").unwrap_or_default();
        if FOCUS_KEEPERS.iter().any(|keeper| classes.contains(keeper)) {
            return false;
        }
        at = document.tree().get(node).and_then(|node| node.parent());
    }
    true
}

/// Draw `contents` with egui in `rect`, a space the page left, as the area called `id`.
pub(crate) fn in_slot<Output>(
    context: &egui::Context,
    id: &str,
    rect: egui::Rect,
    contents: impl FnOnce(&mut egui::Ui) -> Output,
) -> Output {
    let area = egui::Area::new(egui::Id::new(id)).fixed_pos(rect.min).order(egui::Order::Middle);
    let response = area.constrain(false).movable(false).fade_in(false).show(context, |ui| {
        ui.set_min_size(rect.size());
        ui.set_max_size(rect.size());
        ui.set_clip_rect(rect);
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), contents).inner
    });
    response.inner
}
