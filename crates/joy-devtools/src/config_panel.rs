// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The TUNE panel for a [`ConfigSession`] and [`ConfigEditor`], which pairs a session with a game's override document.
//!
//! Games own the editor in development builds, show it every frame, and apply [`take_change`](ConfigEditor::take_change). Native builds given the document path read it at startup and save into
//! it; browser builds tune for the session only.

use std::path::PathBuf;

use indexmap::IndexMap;
use joy_page_controls::lab_values::EditPhase;
use joy_page_controls::{
    Action,
    HistoryStep,
    PageEdit,
    PageFields,
    PageNumber,
    PageUi,
    StatusTone,
    TextField,
    Tone,
    element,
    label,
    status,
};

#[cfg(not(target_arch = "wasm32"))]
use crate::config_file::ConfigFile;
use crate::config_session::ConfigSession;
use crate::dev_tools::DevTools;
use crate::dock::{
    DockTool,
    Launcher,
};
use joy_core::{
    ConfigApplyMode,
    ConfigError,
    ConfigField,
    ConfigValues,
};

/// The launcher's name.
const LAUNCHER_LABEL: &str = "TUNE";

/// One user request from the panel, applied after it is built.
enum Request {
    Edit(String, f64, PageEdit),
    Undo,
    Redo,
    Revert,
    ResetAll,
    Save,
    Restart,
}

/// What a frame of the panel asked the game to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConfigPanelResponse {
    /// The restart button was pressed.
    pub restart: bool,
}

/// The TUNE launcher and panel for one session.
#[derive(Debug)]
pub struct ConfigPanel {
    title: String,
    restart_label: Option<String>,
    search: String,
    status: String,
    status_error: bool,
}

impl ConfigPanel {
    /// A panel titled for the game; `restart_label` adds a restart button (for `restart` apply-mode fields).
    pub fn new(title: impl Into<String>, restart_label: Option<String>) -> Self {
        Self {
            title: title.into(),
            restart_label,
            search: String::new(),
            status: String::new(),
            status_error: false,
        }
    }

    /// Show a status message, for example a load failure.
    pub fn set_status(&mut self, message: impl Into<String>, error: bool) {
        self.status = message.into();
        self.status_error = error;
    }

    /// Show the launcher and, when open, the panel; then apply the requested edits to `session`. Call it once a frame.
    pub fn show(&mut self, tools: &mut DevTools, session: &mut ConfigSession) -> ConfigPanelResponse {
        let launcher = Launcher {
            label: LAUNCHER_LABEL.to_owned(),
            unsaved: session.can_save() && session.dirty(),
            ..Launcher::default()
        };
        let title = self.title.clone();
        let requests = tools.tool(DockTool::Config, launcher, &title, |ui, fields, shortcuts| {
            let mut requests: Vec<Request> = shortcuts
                .iter()
                .map(|shortcut| match shortcut {
                    HistoryStep::Undo => Request::Undo,
                    HistoryStep::Redo => Request::Redo,
                })
                .collect();
            self.build(ui, fields, session, &mut requests);
            requests
        });

        let mut response = ConfigPanelResponse::default();
        let Some(requests) = requests else {
            session.end_edit();
            return response;
        };
        for request in requests {
            response.restart |= matches!(request, Request::Restart);
            self.perform(session, request);
        }
        response
    }

    fn perform(&mut self, session: &mut ConfigSession, request: Request) {
        let result = match request {
            Request::Edit(key, value, edit) => {
                if edit.phase == EditPhase::Continuing {
                    session.begin_edit();
                }
                let result = if edit.changed { session.set_value(&key, value) } else { Ok(()) };
                if edit.committed() {
                    session.end_edit();
                }
                result
            }
            Request::Undo => {
                session.undo();
                Ok(())
            }
            Request::Redo => {
                session.redo();
                Ok(())
            }
            Request::Revert => session.revert(),
            Request::ResetAll => session.reset_all(),
            Request::Save => {
                session.end_edit();
                session.save().map(|()| self.set_status("Saved.", false))
            }
            Request::Restart => {
                self.set_status("Scenario restarted.", false);
                Ok(())
            }
        };
        if let Err(error) = result {
            self.set_status(error.to_string(), true);
        }
    }

    fn build(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        session: &ConfigSession,
        requests: &mut Vec<Request>,
    ) {
        ui.class("dev-bar").element("div", |ui| {
            TextField::live("config-search", &mut self.search, "Search settings", ui);
        });
        let query = self.search.trim().to_lowercase();
        element(ui, "div", "scroll dev-body", "config-body", |ui| {
            // Groups appear in the order their first field does.
            let mut groups: IndexMap<&str, Vec<&ConfigField>> = IndexMap::new();
            for field in session.fields().iter().filter(|field| matches_search(field, &query)) {
                groups.entry(field.group.as_str()).or_default().push(field);
            }
            if groups.is_empty() {
                ui.class("empty-note").text("No settings match.");
            }
            for (group, group_fields) in groups {
                ui.class("dev-group").id(("group", group)).text(group);
                for field in group_fields {
                    field_row(ui, fields, session, field, requests);
                }
            }
        });
        ui.class("dev-footer").element("footer", |ui| self.build_footer(ui, session, requests));
    }

    /// What is saved, and the actions on the whole record.
    fn build_footer(&self, ui: &mut PageUi<'_>, session: &ConfigSession, requests: &mut Vec<Request>) {
        let (tone, state) = match (session.can_save(), session.dirty()) {
            (false, _) => (StatusTone::Quiet, "This session only: changes are not saved"),
            (true, true) => (StatusTone::Pending, "Unsaved changes"),
            (true, false) => (StatusTone::Good, "Saved"),
        };
        status(ui, "config-state", state, tone);
        if !self.status.is_empty() {
            label(ui, if self.status_error { "error-text" } else { "hint" }, "config-status", &self.status);
        }
        ui.class("dev-actions").element("div", |ui| {
            if session.can_save() {
                let save = Action::new("config-save", "Save").tone(Tone::Primary).enabled(session.dirty());
                if save.clicked(ui) {
                    requests.push(Request::Save);
                }
            }
            if Action::new("config-undo", "Undo").enabled(session.can_undo()).clicked(ui) {
                requests.push(Request::Undo);
            }
            if Action::new("config-redo", "Redo").enabled(session.can_redo()).clicked(ui) {
                requests.push(Request::Redo);
            }
            if Action::new("config-revert", "Revert").enabled(session.dirty()).clicked(ui) {
                requests.push(Request::Revert);
            }
            if Action::new("config-reset-all", "Reset All").clicked(ui) {
                requests.push(Request::ResetAll);
            }
            if let Some(text) = &self.restart_label
                && Action::new("config-restart", text).clicked(ui)
            {
                requests.push(Request::Restart);
            }
        });
    }
}

/// Whether `field` belongs in the results of a lowercase `query`; its group's name counts.
fn matches_search(field: &ConfigField, query: &str) -> bool {
    [&field.group, &field.label, &field.description, &field.units, &field.key]
        .iter()
        .any(|text| text.to_lowercase().contains(query))
}

/// One field: its name, what stands out about it, the value, and what it does.
fn field_row(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    session: &ConfigSession,
    field: &ConfigField,
    requests: &mut Vec<Request>,
) {
    let mut value = session.value(&field.key).unwrap_or(field.default_value);
    let saved = session.stored_values().get(&field.key).copied() == Some(value);
    ui.class("dev-field").id(("field", &field.key)).element("div", |ui| {
        ui.class("dev-field-heading").element("div", |ui| {
            ui.class("dev-field-name").text(&field.label);
            if !field.units.is_empty() {
                ui.class("dev-field-units").text(&field.units);
            }
            if let Some(mode) = apply_mode_label(field.apply_mode) {
                ui.class("dev-tag").text(mode);
            }
            if !saved {
                ui.class("dev-tag pending").text("Unsaved");
            } else if value != field.default_value {
                ui.class("dev-tag").text("Override");
            }
        });
        let name = format!("config:{}", field.key);
        let mut number = PageNumber::new(&name, &mut value)
            .range(field.min, field.max)
            .step(field.step)
            .slider_step(field.step)
            .default_value(Some(field.default_value));
        // The field contract reads a step of exactly one as whole numbers only.
        if field.step == 1.0 {
            number = number.integer();
        }
        let edit = number.show(ui, fields);
        if edit.phase != EditPhase::Idle {
            requests.push(Request::Edit(field.key.clone(), value, edit));
        }
        ui.class("hint").text(&field.description);
    });
}

/// When a field's value takes effect, unless that is at once.
fn apply_mode_label(mode: ConfigApplyMode) -> Option<&'static str> {
    match mode {
        ConfigApplyMode::Live => None,
        ConfigApplyMode::NextSpawn => Some("Next Spawn"),
        ConfigApplyMode::Restart => Some("On Restart"),
    }
}

/// Config editor configuration.
#[derive(Clone, Debug)]
pub struct ConfigEditorOptions {
    /// App title shown in the panel.
    pub title: String,
    /// The game's tuning fields.
    pub fields: Vec<ConfigField>,
    /// Authored overrides, for example the shipped `tuning-overrides.json` values.
    pub values: IndexMap<String, f64>,
    /// Native development builds: the override document Save writes, read at startup in place of `values`. Ignored
    /// in browsers.
    pub file: Option<PathBuf>,
    /// Label for a restart button, for games with `restart` apply-mode fields.
    pub restart_label: Option<String>,
}

/// A config session, its TUNE panel, and (natively) its override document.
pub struct ConfigEditor {
    session: ConfigSession,
    panel: ConfigPanel,
    restart_requested: bool,
}

impl ConfigEditor {
    /// Validate the fields and authored values and, natively, load the override document. A document that cannot be
    /// read leaves a session-only editor that says why.
    pub fn new(options: ConfigEditorOptions) -> Result<Self, ConfigError> {
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut panel = ConfigPanel::new(options.title, options.restart_label);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = options.file.clone() {
            match ConfigFile::open(path, &options.fields) {
                Ok((mut file, values)) => {
                    let mut session = ConfigSession::new(&options.fields, &values)?
                        .with_save(Box::new(move |values: &ConfigValues| file.save(values)));
                    // The document is the development source of truth; games apply it on the first frame.
                    session.mark_changed();
                    return Ok(Self {
                        session,
                        panel,
                        restart_requested: false,
                    });
                }
                Err(error) => panel.set_status(format!("Cannot load config: {error}"), true),
            }
        }
        let session = ConfigSession::new(&options.fields, &options.values)?;
        Ok(Self {
            session,
            panel,
            restart_requested: false,
        })
    }

    /// The editing session.
    pub fn session(&self) -> &ConfigSession {
        &self.session
    }

    /// The editing session, for presets and programmatic edits.
    pub fn session_mut(&mut self) -> &mut ConfigSession {
        &mut self.session
    }

    /// Current values.
    pub fn values(&self) -> &ConfigValues {
        self.session.values()
    }

    /// The values when they changed since the last call; apply them to the game.
    pub fn take_change(&mut self) -> Option<ConfigValues> {
        self.session.take_change()
    }

    /// Whether the restart button was pressed since the last call.
    pub fn take_restart(&mut self) -> bool {
        std::mem::take(&mut self.restart_requested)
    }

    /// Show the launcher and panel and apply edits. Call it once a frame.
    pub fn show(&mut self, tools: &mut DevTools) {
        if self.panel.show(tools, &mut self.session).restart {
            self.restart_requested = true;
        }
    }
}

#[cfg(test)]
#[path = "config_panel.test.rs"]
mod tests;
