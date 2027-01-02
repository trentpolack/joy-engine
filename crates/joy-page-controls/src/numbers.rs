// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Numbers, vectors, and colors.
//!
//! Editing rules: values show exactly and are never rounded by being shown; typing is checked
//! on Enter or on leaving the field, and a rejected draft stays visible with its message until repaired; sliders and
//! scrubs report [`EditPhase::Continuing`] while they move and [`EditPhase::Committed`] once at the end, so a drag is one
//! undo step.

use joy_game_ui::{
    PageEventKind,
    PageKey,
    PageNode,
    PageUi,
};

use crate::controls::{
    Action,
    Tone,
    icons,
    label,
    name_part,
    set_attribute,
};
use crate::fields::{
    Gesture,
    PageFields,
};
use crate::lab_values::{
    self,
    EditPhase,
    NumericRules,
    RejectedDraft,
    SliderScale,
    StepScale,
    ValueCheck,
    format_number,
    is_modified,
    parse_number,
    rerolled_seed,
    stepped_value,
    validate_draft,
};

/// Hover help for exact fields.
const NUMBER_HINT: &str = "Type a number · Up and Down step it, with Shift fine and Alt coarse · drag to scrub";
/// Hover help for a reset button.
const RESET_HINT: &str = "Reset to the default";
/// How far a press on a number moves before it scrubs rather than starts typing, in logical points.
const SCRUB_THRESHOLD: f32 = 4.0;
/// Display-space change below which a picker report is floating-point noise rather than a choice.
const PICKER_CHANGE_EPSILON: f64 = 1e-4;
/// Steps between the darkest and lightest value of a display channel.
const DISPLAY_STEPS: f64 = 255.0;

/// What a value control did this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageEdit {
    /// Whether the value changed.
    pub changed: bool,
    /// Where the edit stands with respect to property history.
    pub phase: EditPhase,
    /// The component that changed, for vectors and colors.
    pub component: Option<usize>,
}

impl PageEdit {
    /// Whether history should record now.
    pub fn committed(&self) -> bool {
        self.phase == EditPhase::Committed
    }

    /// Combine with another part of the same control.
    #[must_use]
    pub fn merge(self, other: Self) -> Self {
        Self {
            changed: self.changed || other.changed,
            phase: self.phase.max(other.phase),
            component: self.component.or(other.component),
        }
    }

    fn commit(changed: bool) -> Self {
        Self {
            changed,
            phase: EditPhase::Committed,
            component: None,
        }
    }

    fn of_component(mut self, component: usize) -> Self {
        if self.phase != EditPhase::Idle {
            self.component = Some(component);
        }
        self
    }
}

/// An exact number field with an optional slider, label, and reset button. The slider is called `name:slider` and the
/// reset button `name:reset`.
pub struct PageNumber<'a> {
    name: &'a str,
    value: &'a mut f64,
    rules: NumericRules,
    step: f64,
    slider_step: Option<f64>,
    slider_scale: Option<SliderScale>,
    default: Option<f64>,
    label: Option<&'a str>,
    slider: bool,
    check: Option<ValueCheck<'a>>,
    component: bool,
}

impl<'a> PageNumber<'a> {
    /// A field called `name` for `value`, with no bounds and a step of 0.01.
    pub fn new(name: &'a str, value: &'a mut f64) -> Self {
        Self {
            name,
            value,
            rules: NumericRules::default(),
            step: 0.01,
            slider_step: None,
            slider_scale: None,
            default: None,
            label: None,
            slider: true,
            check: None,
            component: false,
        }
    }

    /// Accept only values within `minimum..=maximum`, and show a slider over that range.
    pub fn range(mut self, minimum: f64, maximum: f64) -> Self {
        self.rules.minimum = Some(minimum);
        self.rules.maximum = Some(maximum);
        self
    }

    /// Accept only values of at least `minimum`.
    pub fn minimum(mut self, minimum: f64) -> Self {
        self.rules.minimum = Some(minimum);
        self
    }

    /// Use complete rules.
    pub fn rules(mut self, rules: NumericRules) -> Self {
        self.rules = rules;
        self
    }

    /// Accept whole numbers only.
    pub fn integer(mut self) -> Self {
        self.rules.integer = true;
        self.step = self.step.max(1.0);
        self
    }

    /// The step of the arrow keys and scrubbing.
    pub fn step(mut self, step: f64) -> Self {
        self.step = step;
        self
    }

    /// Snap the slider to multiples of `step` from its minimum.
    pub fn slider_step(mut self, step: f64) -> Self {
        self.slider_step = Some(step);
        self
    }

    /// Run the slider over `scale` instead of the whole accepted range, which then needs no bounds.
    pub fn slider_scale(mut self, scale: SliderScale) -> Self {
        self.slider_scale = Some(scale);
        self
    }

    /// The value's default: other values are marked and get a reset button.
    pub fn default_value(mut self, default: Option<f64>) -> Self {
        self.default = default;
        self
    }

    /// A label in a column before the control.
    pub fn label(mut self, label: &'a str) -> Self {
        self.label = Some(label);
        self
    }

    /// Leave the slider out even when the range is known.
    pub fn without_slider(mut self) -> Self {
        self.slider = false;
        self
    }

    /// An extra rule beyond bounds and integrality.
    pub fn check(mut self, check: impl Fn(f64) -> Result<(), String> + 'a) -> Self {
        self.check = Some(Box::new(check));
        self
    }

    /// Build the control and apply the author's edits.
    pub fn show(mut self, ui: &mut PageUi<'_>, fields: &mut PageFields) -> PageEdit {
        let modified = is_modified(*self.value, self.default);
        let range = self.slider_range();
        ui.class(if self.component { "lab-number lab-number--component" } else { "lab-number" }).id(self.name);
        if range.is_none() {
            ui.class("no-slider");
        }
        if modified {
            ui.class("modified");
        }
        let (_, edit) = ui.element("div", |ui| {
            let mut edit = PageEdit::default();
            if let Some(text) = self.label {
                ui.class("lab-label").text(text);
            }
            if let Some(range) = range.filter(|_| !self.component) {
                edit = edit.merge(self.slider(ui, fields, range));
            }
            edit = edit.merge(self.field(ui, fields));
            if let Some(range) = self.slider_range().filter(|_| self.component) {
                edit = edit.merge(self.slider(ui, fields, range));
            }
            if let Some(default) = self.default {
                let name = format!("{}:reset", self.name);
                let reset = Action::new(&name, "").icon(icons::REFRESH).tone(Tone::Quiet).tip(RESET_HINT);
                ui.class("lab-reset");
                if reset.enabled(modified).clicked(ui) {
                    *self.value = default;
                    fields.discard(self.name);
                    edit = edit.merge(PageEdit::commit(true));
                }
            }
            if let Some(draft) = fields.rejected(self.name).filter(|draft| draft.confirmed) {
                let message = draft.message.clone();
                label(ui, "numeric-error", &format!("{}:error", self.name), &message);
            }
            edit
        });
        edit
    }

    /// The values the slider runs over, when there is one.
    fn slider_range(&self) -> Option<std::ops::RangeInclusive<f64>> {
        let accepted = self.rules.slider_range();
        let scaled = self.slider_scale.map(|scale| scale.low..=scale.high);
        scaled.or(accepted).filter(|_| self.slider)
    }

    fn validate(&self, text: &str) -> Result<f64, String> {
        let value = validate_draft(text, &self.rules)?;
        self.check.as_ref().map_or(Ok(()), |check| check(value)).map(|()| value)
    }

    /// The range slider. A value it did not edit is never clamped or rounded.
    fn slider(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        range: std::ops::RangeInclusive<f64>,
    ) -> PageEdit {
        let name = format!("{}:slider", self.name);
        let (minimum, maximum) = (*range.start(), *range.end());
        let shown = match &self.slider_scale {
            Some(scale) => scale.fraction(*self.value) as f32,
            None => ((*self.value - minimum) / (maximum - minimum)).clamp(0.0, 1.0) as f32,
        };
        let mut fraction = shown;
        let response = ui.class("lab-range").id("slider").slider("##slider", &mut fraction, 0.0..=1.0);
        name_part(ui, response.node(), &[0], &name);

        let mut changed = false;
        if response.changed() && fraction != shown {
            let next = match &self.slider_scale {
                Some(scale) => scale.value(f64::from(fraction)),
                None => {
                    let candidate = minimum + (f64::from(fraction) * (maximum - minimum));
                    let step = self.slider_step.or(self.rules.integer.then_some(1.0));
                    lab_values::snapped_slider_value(candidate, minimum, maximum, step)
                }
            };
            changed = next != *self.value;
            if changed {
                *self.value = next;
                fields.discard(self.name);
            }
        }
        gesture_edit(fields, &name, response.held(), changed)
    }

    /// The exact field: typed, stepped with the arrow keys, or scrubbed by dragging.
    fn field(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields) -> PageEdit {
        // A rejected draft stays in the field after the author leaves it.
        let shown = fields.rejected(self.name).map_or_else(|| format_number(*self.value), |draft| draft.text.clone());
        ui.class("lab-number-value");
        if fields.rejected(self.name).is_some_and(|draft| draft.confirmed) {
            ui.class("invalid");
        }
        let entry = fields.entry(ui, self.name, &shown, "");
        let Some(node) = entry.node else {
            return PageEdit::default();
        };
        set_attribute(ui, node, "inputmode", Some("decimal"));
        set_attribute(ui, node, "title", Some(NUMBER_HINT));

        if let Some(edit) = self.step_keys(ui, fields, node, &entry.text) {
            return edit;
        }
        let scrubbed = self.scrub(ui, fields, node, entry.focused);
        if scrubbed.phase != EditPhase::Idle || scrubbed.changed {
            return scrubbed;
        }
        if entry.entered {
            return self.enter(fields, entry.text, entry.submitted);
        }
        // Invalid text counts as a pending draft while it is typed, so actions still refuse it, but shows no error yet.
        if entry.focused && entry.text != shown {
            match self.validate(&entry.text) {
                Ok(_) => fields.forget_rejection(self.name),
                Err(message) => fields.reject(
                    self.name,
                    RejectedDraft {
                        text: entry.text,
                        message,
                        confirmed: false,
                    },
                ),
            }
        }
        PageEdit::default()
    }

    /// Accept or reject entered text. A rejected Enter keeps the draft in the field, ready to repair.
    fn enter(&mut self, fields: &mut PageFields, text: String, keep_typing: bool) -> PageEdit {
        match self.validate(&text) {
            Ok(accepted) => {
                let changed = accepted != *self.value;
                *self.value = accepted;
                fields.discard(self.name);
                PageEdit::commit(changed)
            }
            Err(message) => {
                if !keep_typing {
                    fields.stop_typing(self.name);
                }
                let confirmed = true;
                fields.reject(
                    self.name,
                    RejectedDraft {
                        text,
                        message,
                        confirmed,
                    },
                );
                PageEdit::default()
            }
        }
    }

    /// Up and Down step the number being typed.
    fn step_keys(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        node: PageNode,
        text: &str,
    ) -> Option<PageEdit> {
        let mut steps = Vec::new();
        for event in fields.events_on(ui, node) {
            let PageEventKind::Key {
                key,
                ..
            } = event.kind
            else {
                continue;
            };
            let scale = StepScale::from_keys(event.mods.shift, event.mods.alt);
            match key {
                PageKey::Up => steps.push((1.0, scale)),
                PageKey::Down => steps.push((-1.0, scale)),
                _ => {}
            }
        }
        let mut current = parse_number(text).filter(|_| !steps.is_empty())?;
        for (direction, scale) in steps {
            current = stepped_value(current, self.step, scale, direction, &self.rules);
        }
        let text = format_number(current);
        Some(self.enter(fields, text, false))
    }

    /// Dragging across the field changes the number; a press that does not move starts typing instead.
    fn scrub(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, node: PageNode, typing: bool) -> PageEdit {
        let mut edit = PageEdit::default();
        for event in fields.events_on(ui, node) {
            match event.kind {
                // Dragging in a field that is being typed in selects text.
                PageEventKind::Press {
                    x,
                    ..
                } if !typing || fields.gesture.is_none() => {
                    fields.gesture = Some(Gesture {
                        name: self.name.to_owned(),
                        start: *self.value,
                        origin: x,
                    });
                }
                PageEventKind::Drag {
                    x,
                    ..
                } => {
                    let Some(gesture) = fields.gesture.clone().filter(|gesture| gesture.name == self.name) else {
                        continue;
                    };
                    let distance = x - gesture.origin;
                    if distance.abs() < SCRUB_THRESHOLD && *self.value == gesture.start {
                        continue;
                    }
                    let scale = StepScale::from_keys(event.mods.shift, event.mods.alt);
                    let next = lab_values::scrubbed_value(gesture.start, distance, self.step, scale, &self.rules);
                    if next != *self.value && self.validate(&format_number(next)).is_ok() {
                        *self.value = next;
                        edit.changed = true;
                        edit.phase = edit.phase.max(EditPhase::Continuing);
                        fields.discard(self.name);
                    }
                }
                PageEventKind::Release => {
                    let gesture = fields.gesture.take().filter(|gesture| gesture.name == self.name);
                    if gesture.is_some_and(|gesture| gesture.start != *self.value) {
                        edit.phase = EditPhase::Committed;
                    }
                }
                _ => {}
            }
        }
        edit
    }
}

/// Follow a widget that is `held` while it is dragged: its edits continue until it is let go, and are then one change.
fn gesture_edit(fields: &mut PageFields, name: &str, held: bool, changed: bool) -> PageEdit {
    let dragging = fields.gesture.as_ref().is_some_and(|gesture| gesture.name == name);
    if held {
        if changed && !dragging {
            fields.gesture = Some(Gesture {
                name: name.to_owned(),
                start: 0.0,
                origin: 0.0,
            });
        }
        let phase = if changed { EditPhase::Continuing } else { EditPhase::Idle };
        return PageEdit {
            changed,
            phase,
            component: None,
        };
    }
    if dragging {
        fields.gesture = None;
    }
    if changed || dragging { PageEdit::commit(changed) } else { PageEdit::default() }
}

/// Numbers edited together, such as a position: one labeled field per component, each called `name:label`.
pub struct PageComponents<'a> {
    name: &'a str,
    values: &'a mut [f64],
    labels: &'a [&'a str],
    bounds: Option<(&'a [f64], &'a [f64])>,
    defaults: Option<&'a [f64]>,
    step: f64,
    sliders: bool,
}

impl<'a> PageComponents<'a> {
    /// Fields for `values` with one of `labels` each.
    pub fn new(name: &'a str, values: &'a mut [f64], labels: &'a [&'a str]) -> Self {
        Self {
            name,
            values,
            labels,
            bounds: None,
            defaults: None,
            step: 0.01,
            sliders: true,
        }
    }

    /// Fields labeled X, Y, and Z.
    pub fn xyz(name: &'a str, values: &'a mut [f64]) -> Self {
        Self::new(name, values, &["X", "Y", "Z"])
    }

    /// Fields labeled R, G, B, and A.
    pub fn rgba(name: &'a str, values: &'a mut [f64]) -> Self {
        Self::new(name, values, &["R", "G", "B", "A"])
    }

    /// Bounds per component, which also show sliders.
    pub fn bounds(mut self, minimums: &'a [f64], maximums: &'a [f64]) -> Self {
        self.bounds = Some((minimums, maximums));
        self
    }

    /// Defaults per component, which mark changed values and add reset buttons.
    pub fn defaults(mut self, defaults: Option<&'a [f64]>) -> Self {
        self.defaults = defaults;
        self
    }

    /// The step of the arrow keys and scrubbing.
    pub fn step(mut self, step: f64) -> Self {
        self.step = step;
        self
    }

    /// Leave the sliders out even when bounds are known.
    pub fn without_sliders(mut self) -> Self {
        self.sliders = false;
        self
    }

    /// Build the fields and apply edits.
    pub fn show(self, ui: &mut PageUi<'_>, fields: &mut PageFields) -> PageEdit {
        let mut edit = PageEdit::default();
        let columns = format!("--lab-components: {}", self.values.len());
        ui.class("lab-components").id(self.name).style(&columns).element("div", |ui| {
            for (component, value) in self.values.iter_mut().enumerate() {
                let text = self.labels.get(component).copied().unwrap_or_default();
                let bound = |bounds: &[f64]| bounds.get(component).copied();
                let name = format!("{}:{text}", self.name);
                let mut number = PageNumber::new(&name, value).step(self.step).label(text);
                number.component = true;
                number.slider = self.sliders;
                number.rules.minimum = self.bounds.and_then(|(minimums, _)| bound(minimums));
                number.rules.maximum = self.bounds.and_then(|(_, maximums)| bound(maximums));
                number.default = self.defaults.and_then(bound);
                edit = edit.merge(number.show(ui, fields).of_component(component));
            }
        });
        edit
    }
}

/// A swatch of a linear color that opens an sRGB picker. Opening it never writes, so exact and HDR channels survive until
/// the author picks; a pick converts RGB back to linear within the owner's bounds and keeps alpha.
pub struct PageColor<'a> {
    name: &'a str,
    values: &'a mut [f64],
    minimums: &'a [f64],
    maximums: &'a [f64],
}

impl<'a> PageColor<'a> {
    /// A swatch called `name` for linear `values` (RGB or RGBA) with bounds per channel.
    pub fn new(name: &'a str, values: &'a mut [f64], minimums: &'a [f64], maximums: &'a [f64]) -> Self {
        Self {
            name,
            values,
            minimums,
            maximums,
        }
    }

    /// Build the swatch and its picker, and apply a pick. An invalid number draft blocks picks until it is repaired.
    pub fn show(self, ui: &mut PageUi<'_>, fields: &mut PageFields) -> PageEdit {
        let display = |index: usize| lab_values::linear_to_display(self.values.get(index).copied().unwrap_or(0.0));
        let shown = [display(0), display(1), display(2)];
        let mut picked = shown.map(|channel| channel as f32);
        let response = ui.class("lab-color").id(self.name).color3("##color", &mut picked);
        name_part(ui, response.node(), &[0], self.name);

        let picked = picked.map(f64::from);
        let moved = picked.iter().zip(shown).any(|(picked, shown)| (picked - shown).abs() > PICKER_CHANGE_EPSILON);
        let changed = response.changed() && moved && !fields.has_rejected();
        if changed {
            let next = lab_values::picked_color(picked, self.values, self.minimums, self.maximums);
            let channels = self.values.len().min(next.len());
            self.values[..channels].copy_from_slice(&next[..channels]);
        }
        gesture_edit(fields, self.name, response.held(), changed)
    }
}

/// A swatch of a color authored in sRGB, as node graphs store them, that opens the same picker. Unlike [`PageColor`] it
/// converts nothing; picks land on the 256 steps of a display channel.
pub struct PageDisplayColor<'a> {
    name: &'a str,
    channels: &'a mut [f64; 3],
}

impl<'a> PageDisplayColor<'a> {
    /// A swatch called `name` for sRGB `channels`, each 0…1.
    pub fn new(name: &'a str, channels: &'a mut [f64; 3]) -> Self {
        Self {
            name,
            channels,
        }
    }

    /// Build the swatch and its picker, and apply a pick.
    pub fn show(self, ui: &mut PageUi<'_>, fields: &mut PageFields) -> PageEdit {
        let byte = |channel: f64| (channel.clamp(0.0, 1.0) * DISPLAY_STEPS).round();
        let mut picked = self.channels.map(|channel| channel as f32);
        let response = ui.class("lab-color").id(self.name).color3("##color", &mut picked);
        name_part(ui, response.node(), &[0], self.name);

        let picked = picked.map(|channel| byte(f64::from(channel)));
        let changed = response.changed() && picked != self.channels.map(byte);
        if changed {
            *self.channels = picked.map(|step| step / DISPLAY_STEPS);
        }
        gesture_edit(fields, self.name, response.held(), changed)
    }
}

/// A whole-number seed with a button (`name:reroll`) that picks another.
pub struct PageSeed<'a> {
    name: &'a str,
    value: &'a mut f64,
    minimum: f64,
    maximum: f64,
}

impl<'a> PageSeed<'a> {
    /// A seed between `minimum` and `maximum`.
    pub fn new(name: &'a str, value: &'a mut f64, minimum: f64, maximum: f64) -> Self {
        Self {
            name,
            value,
            minimum,
            maximum,
        }
    }

    /// Build the field and button, and apply edits.
    pub fn show(self, ui: &mut PageUi<'_>, fields: &mut PageFields) -> PageEdit {
        let (_, edit) = ui.class("lab-seed").id(("seed", self.name)).element("div", |ui| {
            let number = PageNumber::new(self.name, self.value).range(self.minimum, self.maximum).integer();
            let edit = number.without_slider().show(ui, fields);
            let name = format!("{}:reroll", self.name);
            let reroll = Action::new(&name, "Reroll")
                .icon(icons::REFRESH)
                .tip("Pick a new seed; the result is reproducible from the number shown");
            if reroll.clicked(ui) {
                *self.value = rerolled_seed(*self.value, self.minimum, self.maximum);
                fields.discard(self.name);
                return edit.merge(PageEdit::commit(true));
            }
            edit
        });
        edit
    }
}
