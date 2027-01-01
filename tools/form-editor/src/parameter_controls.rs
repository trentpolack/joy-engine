// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The Parameters inspector (UI module): one group per script parameter with
//! its type badge, default/modified indicator (hover for the script default), and per-parameter reset; bounded
//! scalars pair a slider with an exact field, XYZ components share one group, and colors pair linear RGBA channels
//! with a swatch and sRGB picker. Controls edit the build's resolved values in place and report overrides; the session
//! owns the document and property history.

use std::collections::{
    HashMap,
    HashSet,
};

use joy_engine::development::EditPhase;
use joy_engine::development::page::{
    self,
    Action,
    DraftField,
    PageColor,
    PageComponents,
    PageEdit,
    PageFields,
    PageNumber,
    PageSeed,
    PageUi,
    TextField,
    Tone,
    icons,
};
use joy_engine::form::ParameterControl;
use joy_engine::serde_json::Value as Json;

use crate::page_controls::{
    guidance,
    limit_length,
};
use crate::parameter_values::{
    NumericParameter,
    Parameter,
    ParameterKind,
    ParameterText,
    TextParameter,
    parameter_title,
};
use crate::resource_parameter_controls::resource_controls;

/// Text beside a boolean parameter's checkbox.
const TOGGLE_LABEL: &str = "Enabled";

/// Longest text a text parameter holds, in characters (FORM's text parameter limit).
const TEXT_PARAMETER_LIMIT: usize = 128;

/// The names of the Parameters tab's own controls.
const SEARCH_CONTROL: &str = "parameter-search";
const UNDO_CONTROL: &str = "property-undo";
const REDO_CONTROL: &str = "property-redo";

/// What the author did in the Parameters inspector this frame.
#[derive(Clone, Debug, PartialEq)]
pub enum ParameterAction {
    /// A property override changed; `commit` ends the gesture (record history).
    Set {
        /// Parameter name.
        name: String,
        /// The new override.
        value: Json,
        /// Whether to record property history now.
        commit: bool,
    },
    /// A mesh override changed (meshes stay outside property history).
    SetMesh {
        /// Parameter name.
        name: String,
        /// The mesh resource.
        value: Json,
    },
    /// Remove one override (the script default returns on the next build).
    Reset(String),
    /// Open a GLB for a mesh parameter.
    ImportMesh(String),
    /// Undo the last property edit.
    Undo,
    /// Redo the last undone property edit.
    Redo,
}

/// What the Parameters tab shows of the session, besides the parameters it edits.
#[derive(Clone, Debug, Default)]
pub struct ParameterContext {
    /// The declarations the controls belong to; drafts are dropped when it changes.
    pub signature: String,
    /// The parameters with an override.
    pub overridden: HashSet<String>,
    /// Whether a property edit can be undone.
    pub can_undo: bool,
    /// Whether an undone property edit can be redone.
    pub can_redo: bool,
    /// What saving keeps of the overrides.
    pub guidance: &'static str,
}

/// Inspector state that survives builds: the search text and resource status lines.
#[derive(Clone, Debug, Default)]
pub struct ParameterControls {
    /// Parameter search text.
    pub search: String,
    /// Per-parameter status lines (GLB import progress and errors).
    pub messages: HashMap<String, String>,
    signature: String,
}

/// The name of a parameter's main control on the page. Script names are the author's own, so they get a prefix.
pub fn parameter_control_name(parameter: &str) -> String {
    format!("param:{parameter}")
}

/// The name of a parameter's whole group on the page.
fn parameter_group_name(parameter: &str) -> String {
    format!("parameter:{parameter}")
}

/// The names of the controls `name` may mean: a parameter, or the tab's `search`, `undo`, or `redo`. The first one drawn
/// is meant; a vector or color has no single main control, so its group stands for it.
pub fn parameter_targets(name: &str) -> Vec<String> {
    match name {
        "search" => vec![SEARCH_CONTROL.to_owned()],
        "undo" => vec![UNDO_CONTROL.to_owned()],
        "redo" => vec![REDO_CONTROL.to_owned()],
        _ => vec![parameter_control_name(name), parameter_group_name(name)],
    }
}

impl ParameterControls {
    /// Forget search and messages (a new document).
    pub fn clear(&mut self) {
        self.search.clear();
        self.messages.clear();
        self.signature.clear();
    }

    /// Build the Parameters tab and return the author's actions.
    pub fn build(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        parameters: &mut [Parameter],
        context: ParameterContext,
    ) -> Vec<ParameterAction> {
        let mut actions = Vec::new();
        if context.signature != self.signature {
            // Controls rebuild when declarations change, discarding drafts of fields that no longer exist.
            self.signature = context.signature;
            fields.clear();
        }
        TextField::live(SEARCH_CONTROL, &mut self.search, "Find a parameter…", ui);
        guidance(ui, context.guidance);
        ui.class("row").id("property-history").element("div", |ui| {
            if Action::new(UNDO_CONTROL, "Undo property").enabled(context.can_undo).clicked(ui) {
                actions.push(ParameterAction::Undo);
            }
            if Action::new(REDO_CONTROL, "Redo property").enabled(context.can_redo).clicked(ui) {
                actions.push(ParameterAction::Redo);
            }
        });
        ui.class("form-disclosure");
        page::collapsible(ui, "tuning-help", "Tuning keys & defaults", false, |ui| {
            guidance(
                ui,
                "Type a value · Shift + arrows fine · Alt + arrows coarse. Reset returns to the script default; \
                 source has separate editor undo. Color channels are linear RGBA; A controls opacity.",
            );
        });

        if parameters.is_empty() {
            page::empty(ui, "Add a param declaration to give your script a control.");
            return actions;
        }
        let query = self.search.trim().to_lowercase().replace('_', " ");
        let mut matches = 0;
        let mut current_group: Option<String> = None;
        for parameter in parameters.iter_mut() {
            let text = parameter.text().clone();
            let searchable = format!("{} {}", text.title, parameter_title(parameter.name())).to_lowercase();
            if !query.is_empty() && !searchable.contains(&query) {
                continue;
            }
            matches += 1;

            // A heading starts each run of parameters that share a script `group`.
            if let Some(group) = text.group.as_ref().filter(|_| text.group != current_group) {
                ui.class("form-group")
                    .id(("group", parameter.name()))
                    .element("h3", |ui| ui.text(group.to_uppercase()));
            }
            current_group = text.group.clone();

            let overridden = context.overridden.contains(parameter.name());
            let message = self.messages.get(parameter.name()).map(String::as_str);
            parameter_group(ui, fields, parameter, overridden, message, &mut actions);
        }
        if matches == 0 {
            page::empty(ui, "No matching parameters.");
        }
        actions
    }
}

/// One parameter: its heading and the controls for its type.
fn parameter_group(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    parameter: &mut Parameter,
    overridden: bool,
    message: Option<&str>,
    actions: &mut Vec<ParameterAction>,
) {
    let modified = match &*parameter {
        Parameter::Numeric(numeric) => numeric.modified(),
        Parameter::Resource(_) => overridden,
        Parameter::Text(text) => text.value != text.default_value,
    };
    let name = parameter.name().to_owned();
    let classes = if modified { "form-parameter modified" } else { "form-parameter" };
    page::element(ui, "section", classes, &parameter_group_name(&name), |ui| match parameter {
        Parameter::Numeric(numeric) => numeric_controls(ui, fields, numeric, overridden, actions),
        Parameter::Resource(resource) => resource_controls(ui, fields, resource, overridden, message, actions),
        Parameter::Text(text) => text_controls(ui, fields, text, overridden, actions),
    });
}

/// A parameter's heading: what it is, and where its value stands.
pub struct ParameterHeading<'a> {
    /// Script name.
    pub name: &'a str,
    /// The declared type.
    pub kind: ParameterKind,
    /// Title and help.
    pub text: &'a ParameterText,
    /// Whether the value differs from the script default.
    pub modified: bool,
    /// Whether the parameter has an override.
    pub overridden: bool,
    /// The script default as text, where it has a short form.
    pub default_text: Option<String>,
}

impl ParameterHeading<'_> {
    /// Build the heading with `swatch` beside the state, and ask for a reset when the author presses its button.
    pub fn build(&self, ui: &mut PageUi<'_>, actions: &mut Vec<ParameterAction>, swatch: impl FnOnce(&mut PageUi<'_>)) {
        ui.class("form-parameter-heading").id("heading").element("header", |ui| {
            let badge = ui.class("form-badge").id("badge").text(self.kind.badge());
            ui.tooltip(&badge, &format!("{} parameter", self.kind.name()));
            let title = ui.class("form-parameter-title").id("title").text(&self.text.title);
            if let Some(info) = &self.text.info {
                ui.tooltip(&title, info);
            }
            swatch(ui);
            let state = match (self.modified, self.overridden) {
                (true, _) => "Modified",
                (false, true) => "Override",
                (false, false) => "Default",
            };
            let state = ui.class("form-parameter-state").id("state").text(state);
            if let Some(default) = &self.default_text {
                ui.tooltip(&state, &format!("Script default: {default}"));
            }
            ui.class("form-reset");
            let reset = Action::new(&format!("{}:reset", parameter_group_name(self.name)), "")
                .icon(icons::REFRESH)
                .tone(Tone::Quiet)
                .enabled(self.overridden)
                .tip(&format!("Reset {} to script default", self.name))
                .clicked(ui);
            if reset {
                actions.push(ParameterAction::Reset(self.name.to_owned()));
            }
        });
    }
}

/// A scalar, vector, or color.
fn numeric_controls(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    parameter: &mut NumericParameter,
    overridden: bool,
    actions: &mut Vec<ParameterAction>,
) {
    let minimums = vec![parameter.minimum; parameter.value.len()];
    let maximums = vec![parameter.maximum; parameter.value.len()];
    let defaults: Vec<String> =
        parameter.default_value.iter().map(|value| joy_engine::core::format_number(*value)).collect();
    let heading = ParameterHeading {
        name: &parameter.name,
        kind: parameter.kind,
        text: &parameter.text,
        modified: parameter.modified(),
        overridden,
        default_text: Some(defaults.join(", ")),
    };
    let name = parameter_control_name(&parameter.name);
    let step = step_or_default(parameter.step);
    let value = &mut parameter.value;
    let mut edit = PageEdit::default();
    heading.build(ui, actions, |ui| {
        if parameter.kind == ParameterKind::Color {
            edit = PageColor::new(&format!("{name}:picker"), value, &minimums, &maximums).show(ui, fields);
        }
    });
    edit = edit.merge(match parameter.kind {
        ParameterKind::Scalar => match value.first_mut() {
            Some(value) => {
                let bounds = (parameter.minimum, parameter.maximum);
                scalar_control(ui, fields, &name, &parameter.control, value, bounds, step)
            }
            None => PageEdit::default(),
        },
        ParameterKind::Vector => {
            PageComponents::xyz(&name, value).bounds(&minimums, &maximums).step(step).show(ui, fields)
        }
        _ => PageComponents::rgba(&name, value).bounds(&minimums, &maximums).step(step).show(ui, fields),
    });
    if edit.changed || edit.committed() {
        actions.push(ParameterAction::Set {
            name: parameter.name.clone(),
            value: parameter.override_value(&parameter.value),
            commit: edit.committed(),
        });
    }
}

/// The control a scalar parameter asks for.
fn scalar_control(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    name: &str,
    control: &ParameterControl,
    value: &mut f64,
    (minimum, maximum): (f64, f64),
    step: f64,
) -> PageEdit {
    // Toggles and choices are one change each, recorded at once.
    let chosen = PageEdit {
        changed: true,
        phase: EditPhase::Committed,
        component: None,
    };
    match control {
        ParameterControl::Toggle => {
            let mut on = *value >= 0.5;
            if !page::checkbox(ui, name, TOGGLE_LABEL, &mut on) {
                return PageEdit::default();
            }
            *value = if on { 1.0 } else { 0.0 };
            chosen
        }
        ParameterControl::Choice(labels) => {
            // Values outside the list display as the nearest valid option.
            let current = (value.round().max(0.0) as usize).min(labels.len().saturating_sub(1)).to_string();
            let indices: Vec<String> = (0..labels.len()).map(|index| index.to_string()).collect();
            let options = indices.iter().map(String::as_str).zip(labels.iter().map(String::as_str));
            let Some(index) = page::choice(ui, name, &current, options).and_then(|index| index.parse().ok()) else {
                return PageEdit::default();
            };
            *value = index;
            chosen
        }
        ParameterControl::Seed => PageSeed::new(name, value, minimum, maximum).show(ui, fields),
        ParameterControl::Integer => PageNumber::new(name, value)
            .range(minimum, maximum)
            .integer()
            .step(step.max(1.0))
            .slider_step(step.max(1.0))
            .show(ui, fields),
        // Text parameters have their own group; numeric parameters never ask for a text field.
        ParameterControl::Continuous | ParameterControl::Text => {
            PageNumber::new(name, value).range(minimum, maximum).step(step).show(ui, fields)
        }
    }
}

/// A free text parameter: a one-line text field. Each edit rebuilds; leaving the field or pressing Enter records property
/// history.
fn text_controls(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    parameter: &mut TextParameter,
    overridden: bool,
    actions: &mut Vec<ParameterAction>,
) {
    let heading = ParameterHeading {
        name: &parameter.name,
        kind: ParameterKind::Text,
        text: &parameter.text,
        modified: parameter.value != parameter.default_value,
        overridden,
        default_text: Some(parameter.default_value.clone()),
    };
    heading.build(ui, actions, |_| {});
    let name = parameter_control_name(&parameter.name);
    let event = DraftField::new(&name, &parameter.value).show(ui, fields);
    limit_length(ui, &name, TEXT_PARAMETER_LIMIT);

    // Escape leaves the text as typed, since every key already applied it.
    let commit = event.commit || event.revert;
    let changed = event.changed.is_some();
    if let Some(text) = event.changed {
        parameter.value = text;
    }
    if changed || commit {
        actions.push(ParameterAction::Set {
            name: parameter.name.clone(),
            value: Json::String(parameter.value.clone()),
            commit,
        });
    }
}

/// A usable control step: FORM's declared step, or a hundredth when a script declares none.
fn step_or_default(step: f64) -> f64 {
    if step.is_finite() && step > 0.0 { step } else { 0.01 }
}
