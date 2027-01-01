// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The compose panel: Live and Apply, the emitter stack, the selected emitter's settings or one of its scripts, and why
//! the last edit was refused. The script editor draws with egui into a slot the page leaves; everything else is page
//! controls.

use joy_engine::development::page::{
    self,
    Action,
    PageFields,
    PageUi,
    Tone,
};
use joy_engine::egui;

use crate::editor::ParticleScriptEditor;
use crate::emitter_inspector::{
    EmitterInspector,
    InspectorAction,
};
use crate::interface::{
    Request,
    in_slot,
};
use crate::session::JoyfxEditor;

/// The space the script editor draws in.
const SCRIPT_SLOT: &str = "script-editor";

/// Which compose tab shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposeTab {
    /// Emitter settings.
    Emitter,
    /// The spawn script.
    Spawn,
    /// The update script.
    Update,
}

impl ComposeTab {
    /// Every tab in order: itself, its control's name, and its label.
    const ALL: [(Self, &'static str, &'static str); 3] = [
        (Self::Emitter, "compose:emitter", "Emitter"),
        (Self::Spawn, "compose:spawn", "Spawn Script"),
        (Self::Update, "compose:update", "Update Script"),
    ];
}

/// The compose panel's state that is not document data.
pub struct ComposePanel {
    tab: ComposeTab,
    inspector: EmitterInspector,
    spawn_editor: ParticleScriptEditor,
    update_editor: ParticleScriptEditor,
    /// The script editor's place on the page this frame, while a script tab shows.
    script_rect: Option<egui::Rect>,
    /// The script editor's cursor position, as of the last frame that drew it.
    script_status: String,
}

impl Default for ComposePanel {
    fn default() -> Self {
        Self {
            tab: ComposeTab::Emitter,
            inspector: EmitterInspector::default(),
            spawn_editor: ParticleScriptEditor::new("joyfx-editor-spawn"),
            update_editor: ParticleScriptEditor::new("joyfx-editor-update"),
            script_rect: None,
            script_status: String::new(),
        }
    }
}

impl ComposePanel {
    /// Build the panel. A hosting editor shows Live and Apply in its own toolbar, so they are left out when `hosted`.
    pub fn build(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        lab: &mut JoyfxEditor,
        hosted: bool,
        requests: &mut Vec<Request>,
    ) {
        self.script_rect = None;
        ui.class("joyfx-top").id("compose-top").element("div", |ui| {
            page::panel_heading(ui, Some("01"), "Emitters", |ui| {
                if !hosted {
                    live_checkbox(ui, lab);
                    let apply = Action::new("apply", "Apply").tone(Tone::Primary);
                    if apply.tip("Apply (Ctrl/Cmd+Enter)").clicked(ui) {
                        requests.push(Request::Apply);
                    }
                }
            });
            emitter_stack(ui, lab, requests);
            ui.class("joyfx-tabs").id("compose-tabs").element("div", |ui| {
                for (tab, name, label) in ComposeTab::ALL {
                    ui.class(if tab == self.tab { "selected" } else { "" });
                    let (button, ()) = page::element(ui, "button", "joyfx-tab", name, |ui| {
                        ui.text(label);
                    });
                    if button.clicked() {
                        self.tab = tab;
                    }
                }
            });
        });

        if self.tab == ComposeTab::Emitter {
            page::element(ui, "div", "joyfx-inspector scroll", "emitter-settings", |ui| {
                // Keyed by emitter, so each keeps its own scrolling and half-typed text.
                let emitter = (lab.generation(), lab.current_emitter());
                ui.class("stack").id(emitter).element("div", |ui| {
                    if let Some(InspectorAction::UploadTexture) = self.inspector.build(ui, fields, lab) {
                        requests.push(Request::UploadTexture);
                    }
                });
            });
        } else {
            ui.class("joyfx-script").id("script").element("div", |ui| {
                self.script_rect = page::slot(ui, SCRIPT_SLOT);
            });
        }

        ui.class("joyfx-bottom").id("compose-bottom").element("div", |ui| {
            if self.tab != ComposeTab::Emitter {
                ui.class("joyfx-strip").id("script-strip").element("div", |ui| {
                    page::label(ui, "code spread", "script-status", &self.script_status);
                    if Action::new("open-reference", "Script Reference").tone(Tone::Quiet).clicked(ui) {
                        requests.push(Request::OpenReference);
                    }
                });
            }
            if let Some(message) = lab.error() {
                page::error(ui, "compose-error", message);
            }
            ui.class("joyfx-strip").id("compose-hint").element("div", |ui| {
                ui.class("code spread").text("SPAWN / UPDATE");
                ui.class("code").text("Ctrl / Cmd + Enter to apply");
            });
        });
    }

    /// Forget the script editor's place while the panel is hidden.
    pub fn hide(&mut self) {
        self.script_rect = None;
    }

    /// Draw the open script into the slot the page left and apply edits to the document.
    pub fn show_script(&mut self, context: &egui::Context, lab: &mut JoyfxEditor) {
        let Some(rect) = self.script_rect.filter(egui::Rect::is_positive) else {
            return;
        };
        let index = lab.current_emitter();
        let owner = (lab.generation(), index);
        let parameters: Vec<String> = lab.asset().parameters.keys().cloned().collect();
        let (spawn_diagnostics, update_diagnostics) = lab.script_diagnostics();
        let emitter = &lab.asset().emitters[index];
        let spawn = self.tab == ComposeTab::Spawn;
        let (editor, mut text, diagnostics) = if spawn {
            (&mut self.spawn_editor, emitter.spawn.clone(), spawn_diagnostics)
        } else {
            (&mut self.update_editor, emitter.update.clone(), update_diagnostics)
        };

        let response = in_slot(context, "joyfx-editor-script", rect, |ui| {
            editor.show(ui, &mut text, owner, parameters, diagnostics)
        });
        self.script_status = response.status_text();
        if response.changed {
            let emitter = &mut lab.asset_mut().emitters[index];
            if spawn {
                emitter.spawn = text;
            } else {
                emitter.update = text;
            }
            lab.script_changed();
        }
        if response.run_requested {
            lab.apply(false);
        }
    }
}

/// The Live switch.
pub fn live_checkbox(ui: &mut PageUi<'_>, lab: &mut JoyfxEditor) {
    let mut live = lab.live();
    if page::checkbox(ui, "live", "Live", &mut live) {
        lab.set_live(live);
    }
}

/// The emitters in order, and what to do with the selected one.
fn emitter_stack(ui: &mut PageUi<'_>, lab: &mut JoyfxEditor, requests: &mut Vec<Request>) {
    let selected = lab.current_emitter();
    ui.class("joyfx-stack-heading").id("stack-heading").element("div", |ui| {
        ui.class("code spread").text("Emitter Stack");
        if Action::new("add-emitter", "+ Add").tone(Tone::Accent).tip("Add emitter").clicked(ui) {
            requests.push(Request::AddEmitter);
        }
    });

    let mut select = None;
    page::element(ui, "div", "joyfx-emitters", "emitters", |ui| {
        for (index, emitter) in lab.asset().emitters.iter().enumerate() {
            ui.class(if index == selected { "selected" } else { "" });
            let (row, ()) = page::element(ui, "button", "joyfx-emitter", &format!("emitter:{index}"), |ui| {
                ui.class(if emitter.enabled { "joyfx-dot on" } else { "joyfx-dot" }).id("dot").element("i", |_| {});
                ui.class("joyfx-emitter-name").text(&emitter.id);
                let role = if emitter.root { "ROOT" } else { "CHILD" };
                ui.class("joyfx-emitter-kind").text(format!("{role} · {}", emitter.renderer.as_str().to_uppercase()));
            });
            if row.clicked() {
                select = Some(index);
            }
        }
    });

    let mut result = select.map_or(Ok(()), |index| lab.select_emitter(index));
    ui.class("joyfx-emitter-actions").id("emitter-actions").element("div", |ui| {
        let current = &lab.asset().emitters[selected].id;
        ui.class("hint spread").text(format!("Selected: {current}"));
        if Action::new("duplicate-emitter", "Duplicate").clicked(ui) {
            result = lab.duplicate_emitter();
        }
        if Action::new("delete-emitter", "Delete").tone(Tone::Danger).clicked(ui) {
            result = lab.delete_emitter();
        }
    });
    if let Err(message) = result {
        lab.show_error(message);
    }
}
