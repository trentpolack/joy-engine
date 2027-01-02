// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The in-game post-processing editor: live tuning of one post-process volume's settings (by default the level's
//! global, unbounded volume) with undo, preview modes, and saving back into the level.
//!
//! A game owns the editor in development builds, shows it every frame, and resolves post-processing through
//! [`preview`](PostProcessEditor::preview) instead of [`PostProcessVolumes::resolve`] while it exists. Native builds
//! given the level's path save into the volume's `postProcess` component and pick up outside edits; browser builds have
//! no file access, so Export copies the settings to the clipboard instead.

use std::path::PathBuf;

use joy_core::math::Vec3;
use joy_gameplay::component_type;
use joy_page_controls::lab_values::{
    EditPhase,
    SliderScale,
};
use joy_page_controls::{
    Action,
    HistoryStep,
    PageEdit,
    PageFields,
    PageNumber,
    PageUi,
    StatusTone,
    Tone,
    choice,
    element,
    label,
    status,
};
use joy_renderer::post_process::{
    POST_PROCESS_CONTROLS,
    PostProcessControl,
    PostProcessControlDefault,
};
use joy_renderer::{
    PostProcessError,
    PostProcessSettings,
};
use joy_scene::{
    PostProcessComponent,
    PostProcessVolumes,
};
use serde_json::Value;

use crate::dev_tools::DevTools;
use crate::dock::{
    DockTool,
    Launcher,
};
use crate::post_process_session::{
    PostProcessSession,
    PostProcessValue,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::volume_file::{
    SaveError,
    VolumeFile,
};

/// The launcher's name.
const LAUNCHER_LABEL: &str = "JOY-ENGINE";

/// Key of the setting that picks the display transform, its AgX value, and the setting only AgX has.
const TONE_MAPPER: &str = "toneMapper";
const AGX: &str = "agx";
const AGX_LOOK: &str = "agxLook";

/// Why Save is missing where it cannot work.
const SAVE_UNAVAILABLE: &str = "Saving needs a native development build with the level's file path.";

/// Largest settings record accepted by Import.
const MAXIMUM_IMPORT_BYTES: usize = 16 * 1024;

/// Editor configuration.
#[derive(Clone, Debug)]
pub struct PostProcessEditorOptions {
    /// Game title shown in the panel.
    pub title: String,
    /// The level document (as JSON) whose volume is edited.
    pub level: Value,
    /// The entity whose `postProcess` volume to edit; `None` edits the level's first enabled unbounded volume.
    pub entity: Option<String>,
    /// Native development builds: the level document's path. Save writes the volume there and outside edits reload.
    /// Ignored in browsers.
    pub file: Option<PathBuf>,
    /// Whether the P key toggles the preview pause. Games that bind P themselves turn this off.
    pub pause_shortcut: bool,
}

impl Default for PostProcessEditorOptions {
    fn default() -> Self {
        Self {
            title: String::new(),
            level: Value::Null,
            entity: None,
            file: None,
            pause_shortcut: true,
        }
    }
}

/// Why an editor could not start.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PostProcessEditorError {
    /// The level has no volume to edit: no entity with an enabled, unbounded `postProcess` component, or the named
    /// entity has no `postProcess` component.
    #[error("The level has no post-process volume to edit{0}.")]
    NoVolume(String),
    /// The volume's component record is invalid.
    #[error("Entity {entity}: {message}")]
    InvalidVolume {
        /// The volume's entity.
        entity: String,
        /// What is wrong with it.
        message: String,
    },
}

/// One user request from the panel, applied after it is built.
enum Request {
    Number(&'static str, f64, PageEdit),
    Choice(&'static str, String),
    Reset(&'static str),
    Undo,
    Redo,
    Revert,
    Save,
    UseDisk,
    KeepLocal,
    Export,
    Import,
    Paused(bool),
    CompareSaved(bool),
    Bypass(bool),
}

/// Live tuning of one post-process volume.
pub struct PostProcessEditor {
    title: String,
    entity: String,
    session: PostProcessSession,
    pause_shortcut: bool,
    paused: bool,
    compare_saved: bool,
    bypassed: bool,
    error: String,
    notice: String,
    clock: f64,
    import_open: bool,
    import_text: String,
    #[cfg(not(target_arch = "wasm32"))]
    file: Option<VolumeFile>,
}

impl PostProcessEditor {
    /// Find and validate the volume to edit and, natively, load the level document.
    pub fn new(options: PostProcessEditorOptions) -> Result<Self, PostProcessEditorError> {
        let (entity, component) = find_volume(&options.level, options.entity.as_deref())?;
        let editor = Self {
            title: options.title,
            session: PostProcessSession::new(component.overrides, ""),
            pause_shortcut: options.pause_shortcut,
            paused: false,
            compare_saved: false,
            bypassed: false,
            error: String::new(),
            notice: String::new(),
            clock: 0.0,
            import_open: false,
            import_text: String::new(),
            #[cfg(not(target_arch = "wasm32"))]
            file: options.file.map(|path| VolumeFile::new(path, entity.clone())),
            entity,
        };
        #[cfg(not(target_arch = "wasm32"))]
        let mut editor = editor;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(file) = &mut editor.file {
            match file.read() {
                Ok(snapshot) => editor.session.receive_external(snapshot.overrides, &snapshot.revision),
                Err(error) => {
                    editor.error = format!("Cannot load the level: {error}");
                    editor.file = None;
                }
            }
        }
        Ok(editor)
    }

    /// The entity whose volume is edited.
    pub fn entity(&self) -> &str {
        &self.entity
    }

    /// The editing session, for tests and tools.
    pub fn session(&self) -> &PostProcessSession {
        &self.session
    }

    /// Whether the preview pause is on; games skip simulation while it is.
    pub fn paused(&self) -> bool {
        self.paused
    }

    /// Toggle the preview pause.
    pub fn toggle_paused(&mut self) {
        self.paused = !self.paused;
    }

    /// Advance the render clock by a frame's elapsed seconds unless paused, and return it. Time-varying effects (film
    /// grain) read this clock so a paused frame holds still.
    pub fn render_time(&mut self, elapsed_seconds: f64) -> f64 {
        if !self.paused {
            self.clock += elapsed_seconds;
        }
        self.clock
    }

    /// The settings to display at `view_point`: `editor`'s preview while a game has one (development builds), otherwise
    /// the volumes as authored. Games call this once per frame and pass the result to the renderer.
    pub fn resolve(editor: Option<&Self>, volumes: &mut PostProcessVolumes, view_point: Vec3) -> PostProcessSettings {
        match editor {
            Some(editor) => editor.preview(volumes, view_point),
            None => volumes.resolve(view_point),
        }
    }

    /// The settings to display at `view_point`: the volumes resolved with this editor's draft (or, comparing, the
    /// saved settings) in place of the edited volume's, or neutral settings while effects are bypassed.
    pub fn preview(&self, volumes: &mut PostProcessVolumes, view_point: Vec3) -> PostProcessSettings {
        let shown = if self.compare_saved { self.session.saved() } else { self.session.draft() };
        volumes.set_overrides(&self.entity, shown.clone());
        if self.bypassed {
            // Still resolve linear scene color to the display.
            return PostProcessSettings::NEUTRAL;
        }
        volumes.resolve(view_point)
    }

    /// Whether Save can write the level.
    pub fn can_save(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.file.is_some()
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }

    /// Show the launcher and, when open, the panel; then apply the requested edits. Call it once a frame.
    pub fn show(&mut self, tools: &mut DevTools) {
        self.poll_file();
        if self.pause_shortcut && tools.claim_key(joy_input::key::KEY_P) {
            self.toggle_paused();
        }

        let launcher = Launcher {
            label: LAUNCHER_LABEL.to_owned(),
            unsaved: self.session.dirty(),
            ..Launcher::default()
        };
        let requests = tools.tool(DockTool::PostProcessing, launcher, "Post-Processing", |ui, fields, shortcuts| {
            let mut requests: Vec<Request> = shortcuts
                .iter()
                .map(|shortcut| match shortcut {
                    HistoryStep::Undo => Request::Undo,
                    HistoryStep::Redo => Request::Redo,
                })
                .collect();
            self.build(ui, fields, &mut requests);
            requests
        });
        let Some(requests) = requests else {
            self.session.end_edit();
            return;
        };
        for request in requests {
            if let Some(text) = self.perform(request) {
                tools.copy_text(&text);
            }
        }
    }

    fn build(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, requests: &mut Vec<Request>) {
        ui.class("dev-bar").element("div", |ui| self.build_state(ui, requests));
        element(ui, "div", "scroll dev-body", "post-body", |ui| {
            let record = self.session.settings().to_record();
            let agx = record.get(TONE_MAPPER).and_then(Value::as_str) == Some(AGX);
            let mut group = "";
            for control in POST_PROCESS_CONTROLS {
                if control.key == AGX_LOOK && !agx {
                    continue;
                }
                if control.group != group {
                    group = control.group;
                    ui.class("dev-group").id(("group", group)).text(group);
                }
                self.build_control(ui, fields, control, record.get(control.key), requests);
            }
        });
        ui.class("dev-footer").element("footer", |ui| self.build_exchange(ui, requests));
    }

    /// The volume, whether it is saved, and what the view shows of it.
    fn build_state(&self, ui: &mut PageUi<'_>, requests: &mut Vec<Request>) {
        let session = &self.session;
        label(ui, "hint", "post-volume", &format!("{} · volume {}", self.title, self.entity));
        if self.error.is_empty() {
            let (tone, state) = match (session.saving(), session.dirty()) {
                (true, _) => (StatusTone::Pending, "Saving…"),
                (false, true) => (StatusTone::Pending, "Unsaved changes"),
                (false, false) => (StatusTone::Good, "Saved"),
            };
            let notice = if self.notice.is_empty() { String::new() } else { format!(" · {}", self.notice) };
            status(ui, "post-state", &format!("{state}{notice}"), tone);
        } else {
            label(ui, "error-text", "post-state", &self.error);
        }

        ui.class("dev-actions").id("edits").element("div", |ui| {
            let can_save = self.can_save() && session.dirty() && session.conflict().is_none() && !session.saving();
            let save = Action::new("post-save", "Save to Level").tone(Tone::Primary).enabled(can_save);
            let save = if self.can_save() { save } else { save.tip(SAVE_UNAVAILABLE) };
            if save.clicked(ui) {
                requests.push(Request::Save);
            }
            if Action::new("post-undo", "Undo").enabled(session.can_undo()).clicked(ui) {
                requests.push(Request::Undo);
            }
            if Action::new("post-redo", "Redo").enabled(session.can_redo()).clicked(ui) {
                requests.push(Request::Redo);
            }
            if Action::new("post-revert", "Revert").enabled(session.dirty()).clicked(ui) {
                requests.push(Request::Revert);
            }
        });

        if session.conflict().is_some() {
            element(ui, "div", "dev-conflict", "post-conflict", |ui| {
                ui.text("The level changed while you had local edits.");
                ui.class("dev-actions").element("div", |ui| {
                    if Action::new("post-use-disk", "Use Disk").clicked(ui) {
                        requests.push(Request::UseDisk);
                    }
                    if Action::new("post-keep-local", "Keep Local").clicked(ui) {
                        requests.push(Request::KeepLocal);
                    }
                });
            });
        }

        // Preview modes are never saved.
        ui.class("dev-actions").id("views").element("div", |ui| {
            let pause = Action::new("post-pause", "Pause").pressed(self.paused).tip("Hold the simulation still");
            if pause.clicked(ui) {
                requests.push(Request::Paused(!self.paused));
            }
            let compare = Action::new("post-compare", "Show Saved").pressed(self.compare_saved);
            if compare.tip("Show the saved settings instead of the edited ones").clicked(ui) {
                requests.push(Request::CompareSaved(!self.compare_saved));
            }
            let bypass = Action::new("post-bypass", "Bypass").pressed(self.bypassed);
            if bypass.tip("Show the scene without post-processing, only resolved to the display").clicked(ui) {
                requests.push(Request::Bypass(!self.bypassed));
            }
        });
    }

    /// One setting: its name, the value, and what it does.
    fn build_control(
        &self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        control: &'static PostProcessControl,
        current: Option<&Value>,
        requests: &mut Vec<Request>,
    ) {
        let overridden = self.session.draft().contains(control.key);
        let name = format!("post:{}", control.key);
        ui.class("dev-field").id(control.key).element("div", |ui| {
            ui.class("dev-field-heading").element("div", |ui| {
                ui.class("dev-field-name").text(control.label);
                // Settings the volume leaves alone come from the volumes beneath it, or the engine's defaults.
                if overridden {
                    let clear_name = format!("{name}:clear");
                    let clear = Action::new(&clear_name, "Clear").tone(Tone::Quiet);
                    if clear.tip("Remove this volume's setting, so it inherits").clicked(ui) {
                        fields.discard(&name);
                        requests.push(Request::Reset(control.key));
                    }
                } else {
                    ui.class("dev-tag").text("Inherited");
                }
            });
            match control.default {
                PostProcessControlDefault::Choice(_) => {
                    let shown = current.and_then(Value::as_str).unwrap_or_default();
                    let names: Vec<String> = control.choices.iter().map(|choice| choice_name(choice)).collect();
                    let options = control.choices.iter().copied().zip(names.iter().map(String::as_str));
                    if let Some(chosen) =
                        ui.class("dev-choice").element("div", |ui| choice(ui, &name, shown, options)).1
                    {
                        requests.push(Request::Choice(control.key, chosen.to_owned()));
                    }
                }
                PostProcessControlDefault::Number(_) => {
                    let current = current.and_then(Value::as_f64).unwrap_or_default();
                    if let Some((value, edit)) = number_control(ui, fields, &name, control, current) {
                        requests.push(Request::Number(control.key, value, edit));
                    }
                }
            }
            ui.class("hint").text(control.description);
        });
    }

    /// Copying the settings out, and pasting others in.
    fn build_exchange(&mut self, ui: &mut PageUi<'_>, requests: &mut Vec<Request>) {
        if self.import_open {
            element(ui, "div", "dev-import", "post-import-text", |ui| {
                ui.input_text_multiline("##text", &mut self.import_text);
            });
            ui.class("hint").text("Paste a postProcess record's JSON. Save to Level commits it.");
        }
        ui.class("dev-actions").element("div", |ui| {
            if self.import_open {
                let ready = !self.import_text.trim().is_empty();
                if Action::new("post-import", "Preview Import").tone(Tone::Accent).enabled(ready).clicked(ui) {
                    requests.push(Request::Import);
                }
            } else if Action::new("post-export", "Copy Settings").tip("Copy the volume's settings as JSON").clicked(ui)
            {
                requests.push(Request::Export);
            }
            if Action::new("post-import-open", if self.import_open { "Cancel" } else { "Paste Settings" }).clicked(ui) {
                self.import_open = !self.import_open;
                self.import_text.clear();
            }
        });
    }

    /// Carry out `request`; returns text to put on the clipboard, when it asked for that.
    fn perform(&mut self, request: Request) -> Option<String> {
        self.notice.clear();
        match request {
            Request::Number(key, value, edit) => {
                if edit.phase == EditPhase::Continuing {
                    self.session.begin_edit();
                }
                if edit.changed {
                    self.change(|session| session.set_value(key, PostProcessValue::Number(value)));
                }
                if edit.committed() {
                    self.session.end_edit();
                }
            }
            Request::Choice(key, choice) => {
                self.change(|session| session.set_value(key, PostProcessValue::Choice(choice)));
            }
            Request::Reset(key) => self.change(|session| {
                session.reset_value(key);
                Ok(())
            }),
            Request::Undo => self.change(|session| {
                session.undo();
                Ok(())
            }),
            Request::Redo => self.change(|session| {
                session.redo();
                Ok(())
            }),
            Request::Revert => self.change(|session| {
                session.revert();
                Ok(())
            }),
            Request::UseDisk => self.change(|session| {
                session.use_disk();
                Ok(())
            }),
            Request::KeepLocal => self.change(|session| {
                session.keep_local();
                Ok(())
            }),
            Request::Save => self.save(),
            Request::Export => match serde_json::to_string_pretty(self.session.draft()) {
                Ok(text) => {
                    self.notice = "Copied to the clipboard".to_owned();
                    return Some(format!("{text}\n"));
                }
                Err(error) => self.error = error.to_string(),
            },
            Request::Import => self.import(),
            Request::Paused(paused) => self.paused = paused,
            Request::CompareSaved(compare) => self.compare_saved = compare,
            Request::Bypass(bypass) => self.bypassed = bypass,
        }
        None
    }

    /// Replace the draft with the pasted record's settings; text that is not one stays in the field.
    fn import(&mut self) {
        if self.import_text.len() > MAXIMUM_IMPORT_BYTES {
            self.error = "Settings must be at most 16 KiB.".to_owned();
            return;
        }
        let record = match serde_json::from_str::<Value>(&self.import_text) {
            Ok(Value::Object(record)) => record,
            Ok(_) => {
                self.error = "Paste a postProcess record (a JSON object).".to_owned();
                return;
            }
            Err(error) => {
                self.error = format!("Settings are not valid JSON: {error}");
                return;
            }
        };
        // A whole postProcess record imports its settings; its volume fields stay with this volume.
        match PostProcessComponent::read(&record) {
            Ok(component) => {
                self.change(|session| session.replace(component.overrides.record()));
                self.import_open = false;
                self.import_text.clear();
            }
            Err(error) => self.error = error.to_string(),
        }
    }

    /// Run one session operation; failures leave the session unchanged and show their message.
    fn change(&mut self, operation: impl FnOnce(&mut PostProcessSession) -> Result<(), PostProcessError>) {
        match operation(&mut self.session) {
            Ok(()) => self.error.clear(),
            Err(error) => self.error = error.to_string(),
        }
    }

    /// Pick up outside edits to the level.
    fn poll_file(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(result) = self.file.as_mut().and_then(VolumeFile::poll) else {
                return;
            };
            match result {
                Ok(snapshot) => self.session.receive_external(snapshot.overrides, &snapshot.revision),
                Err(error) => self.error = error,
            }
        }
    }

    fn save(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.session.saving() || self.session.conflict().is_some() {
                return;
            }
            let Some(file) = self.file.as_mut() else {
                return;
            };
            let submitted = self.session.begin_save();
            match file.save(&submitted, self.session.revision()) {
                Ok(revision) => {
                    self.session.mark_saved(submitted, &revision);
                    self.error.clear();
                }
                Err(SaveError::Conflict(snapshot, message)) => {
                    self.session.end_save();
                    self.session.receive_external(snapshot.overrides, &snapshot.revision);
                    self.error = message;
                }
                Err(SaveError::Failed(message)) => {
                    self.session.end_save();
                    self.error = message;
                }
            }
        }
    }
}

/// How a setting's choice reads in the panel: `filmic` as Filmic.
fn choice_name(choice: &str) -> String {
    if choice == AGX {
        return "AgX".to_owned();
    }
    let mut letters = choice.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

/// A numeric setting's slider and exact field; returns the value and the edit once someone uses either.
fn number_control(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    name: &str,
    control: &PostProcessControl,
    current: f64,
) -> Option<(f64, PageEdit)> {
    let step = control.step.unwrap_or(0.01);
    let minimum = match control.minimum {
        Some(_) if control.exclusive_minimum => step,
        Some(minimum) => minimum,
        None => 0.0,
    };
    let slider_maximum = control.slider_maximum.or(control.maximum).unwrap_or(minimum + 1.0).max(minimum);
    // Settings are f32: show 0.35, not the 0.3499999940395355 it widens to.
    let mut value = (current as f32).to_string().parse().unwrap_or(current);
    let mut number = PageNumber::new(name, &mut value).minimum(minimum).step(step).slider_scale(SliderScale {
        low: minimum,
        high: slider_maximum,
        step: Some(step),
        logarithmic: false,
    });
    if let Some(maximum) = control.maximum {
        number = number.range(minimum, maximum);
    }
    let edit = number.show(ui, fields);
    (edit.phase != EditPhase::Idle).then_some((value, edit))
}

/// The volume to edit in a level document: the named entity's, or the first enabled unbounded one.
fn find_volume(level: &Value, entity: Option<&str>) -> Result<(String, PostProcessComponent), PostProcessEditorError> {
    let entities = level.get("entities").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    for candidate in entities {
        let Some(id) = candidate.get("id").and_then(Value::as_str) else {
            continue;
        };
        if entity.is_some_and(|wanted| wanted != id) {
            continue;
        }
        let Some(record) = candidate
            .get("components")
            .and_then(|components| components.get(component_type::POST_PROCESS))
            .and_then(Value::as_object)
        else {
            continue;
        };
        let component = PostProcessComponent::read(record).map_err(|error| PostProcessEditorError::InvalidVolume {
            entity: id.to_owned(),
            message: error.to_string(),
        })?;
        if entity.is_some() || (component.enabled && component.unbounded) {
            return Ok((id.to_owned(), component));
        }
    }
    let detail = entity.map_or_else(String::new, |entity| format!(" on entity {entity}"));
    Err(PostProcessEditorError::NoVolume(detail))
}

#[cfg(test)]
#[path = "post_process_editor.test.rs"]
mod tests;
