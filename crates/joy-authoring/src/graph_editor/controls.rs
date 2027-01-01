// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Inspector controls, one per kind of parameter. Numbers, seeds, choices, and toggles are the kit's lab controls; ramps,
//! curves, placement pads, and embedded files are drawn here. Each returns a [`ParamEdit`] when the author changed the
//! value, with `finished` set at the end of a gesture so undo can stop coalescing.
//!
//! [`param_control`] picks the control for a spec. A tool's own settings panel gets the same look from
//! [`control_row`] around the kit's controls.

use std::ops::RangeInclusive;

use egui::{
    Id,
    Pos2,
    Rect,
    Sense,
    Stroke,
    StrokeKind,
    Ui,
    vec2,
};

use joy_core::math::deterministic;
use joy_node_graph::{
    CurvePoint,
    GraphFile,
    ParamKind,
    ParamOption,
    ParamSpec,
    ParamValue,
    RampStop,
    SEED_MAX,
    js,
    sample_curve,
    sample_ramp,
};
use joy_ui::theme::{
    colors,
    layout,
};

use super::{
    EditorHost,
    FileRequest,
    ParamEdit,
    style,
};
use crate::{
    ControlResponse,
    EditPhase,
    NUMBER_FIELD_WIDTH,
    NumberField,
    NumericDrafts,
    choice_control,
    components,
    is_modified,
    lab_slider,
    reset_button,
    seed_control,
    toggle_control,
};

/// Width of the label column.
const LABEL_WIDTH: f32 = 96.0;

/// Width a reset button needs beside a slider.
const RESET_WIDTH: f32 = 30.0;

/// Narrowest and tallest a slider gets.
const SLIDER_MINIMUM_WIDTH: f32 = 40.0;
const SLIDER_HEIGHT: f32 = 18.0;

/// Placement step of a vector parameter that names none.
const VECTOR_STEP: f64 = 0.01;

/// Most points a curve gets from clicks.
const CURVE_POINTS: usize = 16;

/// What the ramp control says under its title's tooltip when the parameter has no help of its own.
const RAMP_HELP: &str = "Click the bar to add a stop; drag stops to move them.";

/// The control for `spec` on `node`, showing `value` (resolved, so of the spec's kind). Hidden parameters
/// (`visible_when`) are the caller's to skip. Asset controls ask `host` for a file, which arrives later through
/// [`EditorSession::embed_file`](super::EditorSession::embed_file).
pub fn param_control<S>(
    ui: &mut Ui,
    node: &str,
    spec: &ParamSpec,
    value: &ParamValue,
    document: &GraphFile<S>,
    drafts: &mut NumericDrafts,
    host: &mut impl EditorHost<S>,
) -> Option<ParamEdit> {
    let id = ui.id().with(("graph-param", spec.id.as_str()));
    let title = spec.title.as_str();
    let help = spec.help.as_deref();
    match &spec.kind {
        ParamKind::Float {
            unit,
            ..
        } => {
            let number = value.as_number().unwrap_or_default();
            let hint = unit.as_deref().map(|unit| host.unit_hint(unit, number, &document.settings)).unwrap_or_default();
            control_row(ui, title, help, |ui| float_control(ui, spec, number, &hint, drafts))
        }
        ParamKind::Int {
            min,
            max,
            default,
            ..
        } => {
            let number = value.as_number().unwrap_or_default();
            let scale = SliderScale {
                low: *min as f64,
                high: *max as f64,
                step: Some(1.0),
                logarithmic: false,
            };
            control_row(ui, title, help, |ui| {
                number_control(ui, spec, number, *default as f64, &scale, scale.low..=scale.high, drafts)
            })
        }
        ParamKind::Seed {
            ..
        } => {
            let mut seed = value.as_number().unwrap_or_default();
            let response = control_row(ui, title, help, |ui| {
                seed_control(ui, spec.id.as_str(), &mut seed, 0.0, f64::from(SEED_MAX), drafts)
            });
            edit_of(&response, seed)
        }
        ParamKind::Bool {
            ..
        } => {
            let on = value.as_bool().unwrap_or_default();
            let mut flag = if on { 1.0 } else { 0.0 };
            let response = control_row(ui, title, help, |ui| toggle_control(ui, spec.id.as_str(), &mut flag, ""));
            let on = flag >= 0.5;
            response.response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, title));
            response.changed.then(|| ParamEdit::new(on, true))
        }
        ParamKind::Option {
            options,
            ..
        } => {
            let current = value.as_str().unwrap_or_default();
            control_row(ui, title, help, |ui| option_control(ui, spec, options, current))
        }
        ParamKind::Color {
            ..
        } => {
            let color = match value.as_numbers() {
                Some(&[r, g, b]) => [r, g, b],
                _ => [0.0; 3],
            };
            control_row(ui, title, help, |ui| color_well(ui, title, color))
        }
        ParamKind::Vector2 {
            min,
            max,
            step,
            ..
        } => {
            let vector = match value.as_numbers() {
                Some(&[x, y]) => [x, y],
                _ => [0.0; 2],
            };
            let step = step.unwrap_or(VECTOR_STEP);
            control_row(ui, title, help, |ui| vector_pad(ui, title, vector, *min..=*max, step, drafts))
        }
        ParamKind::Ramp {
            ..
        } => {
            let stops = value.as_ramp().unwrap_or_default();
            let presets = host.ramp_presets();
            wide_row(ui, title, Some(help.unwrap_or(RAMP_HELP)), |ui| ramp_editor(ui, id, title, stops, presets))
        }
        ParamKind::Curve {
            ..
        } => {
            let points = value.as_curve().unwrap_or_default();
            wide_row(ui, title, help, |ui| curve_editor(ui, id, title, points))
        }
        ParamKind::Asset {
            accept,
            ..
        } => {
            let current = value.as_str().unwrap_or_default();
            let name = document.assets.get(current).map(|asset| asset.name.as_str());
            if control_row(ui, title, help, |ui| asset_picker(ui, title, name)) {
                host.request_file(FileRequest {
                    node: node.to_owned(),
                    param: spec.id.clone(),
                    accept: accept.clone(),
                });
            }
            None
        }
        ParamKind::String {
            ..
        } => {
            let text = value.as_str().unwrap_or_default();
            control_row(ui, title, help, |ui| text_field(ui, id, title, text)).map(|text| ParamEdit::new(text, true))
        }
    }
}

/// A labeled control row: the title (with `help` as its tooltip) in a fixed column, then the control.
pub fn control_row<R>(ui: &mut Ui, title: &str, help: Option<&str>, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, response) = ui.allocate_exact_size(vec2(LABEL_WIDTH, 22.0), Sense::hover());
        label(ui, rect, title, help.is_some());
        let response = match help {
            Some(help) => response.on_hover_text(help),
            None => response,
        };
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, title));
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
    })
    .inner
}

/// A row for a control that needs the full width (ramps, curves): the title above it.
fn wide_row<R>(ui: &mut Ui, title: &str, help: Option<&str>, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
        label(ui, rect, title, help.is_some());
        let response = match help {
            Some(help) => response.on_hover_text(help),
            None => response,
        };
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, title));
        add(ui)
    })
    .inner
}

fn label(ui: &Ui, rect: Rect, title: &str, has_help: bool) {
    let galley = ui.painter().layout(title.to_owned(), style::strong(11.0), colors::muted(), rect.width());
    let at = rect.left_top() + vec2(0.0, 4.0);
    let size = galley.size();
    ui.painter().galley(at, galley, colors::muted());
    if has_help {
        // A dotted underline marks a label with help.
        let y = at.y + size.y + 1.0;
        let dots: Vec<Pos2> = [at.x, at.x + size.x].map(|x| Pos2::new(x, y)).to_vec();
        ui.painter().extend(egui::Shape::dashed_line(
            &dots,
            Stroke::new(1.0, style::with_opacity(colors::muted(), 0.5)),
            1.0,
            2.0,
        ));
    }
}

/// What a lab control's response means for a parameter it edited in place.
fn edit_of(response: &ControlResponse, value: f64) -> Option<ParamEdit> {
    (response.changed || response.committed()).then(|| ParamEdit::new(value, response.phase != EditPhase::Continuing))
}

/// The range a slider covers, which a parameter may set narrower than what its field accepts, and how it is divided.
struct SliderScale {
    low: f64,
    high: f64,
    step: Option<f64>,
    logarithmic: bool,
}

impl SliderScale {
    /// Where `value` sits along the slider, 0…1.
    fn fraction(&self, value: f64) -> f64 {
        let fraction = if self.logarithmic {
            deterministic::ln(value / self.low) / deterministic::ln(self.high / self.low)
        } else {
            (value - self.low) / (self.high - self.low)
        };
        if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 0.0 }
    }

    /// The value at `fraction` along the slider: to four significant digits, so fields stay readable.
    fn value(&self, fraction: f64) -> f64 {
        let value = if self.logarithmic {
            self.low * deterministic::powf(self.high / self.low, fraction)
        } else {
            self.low + (fraction * (self.high - self.low))
        };
        format!("{value:.3e}").parse().unwrap_or(value)
    }

    /// Draws the slider over `value` and returns what it was moved to.
    fn show(&self, ui: &mut Ui, value: f64, size: egui::Vec2) -> (egui::Response, Option<f64>) {
        // Stepped sliders land on their steps; the rest divide their travel evenly, by ratio when logarithmic.
        if self.step.is_some() && !self.logarithmic {
            let mut next = value;
            let response = lab_slider(ui, &mut next, self.low..=self.high, self.step, size);
            let moved = response.changed().then_some(next);
            return (response, moved);
        }
        let mut fraction = self.fraction(value);
        let response = lab_slider(ui, &mut fraction, 0.0..=1.0, None, size);
        let moved = response.changed().then(|| self.value(fraction));
        (response, moved)
    }
}

/// A float: a slider over `slider_min…slider_max` (logarithmic when asked), an exact field that takes anything in
/// `min…max`, and the host's unit hint underneath.
fn float_control(
    ui: &mut Ui,
    spec: &ParamSpec,
    value: f64,
    hint: &str,
    drafts: &mut NumericDrafts,
) -> Option<ParamEdit> {
    let ParamKind::Float {
        min,
        max,
        default,
        step,
        slider_min,
        slider_max,
        logarithmic,
        ..
    } = &spec.kind
    else {
        return None;
    };
    let low = slider_min.unwrap_or(*min);
    let high = slider_max.unwrap_or(*max);
    let scale = SliderScale {
        low,
        high,
        step: *step,
        logarithmic: *logarithmic && (low > 0.0),
    };
    let edit = number_control(ui, spec, value, *default, &scale, *min..=*max, drafts);
    if !hint.is_empty() {
        components::guidance(ui, hint);
    }
    edit
}

/// A slider, its exact field, and a reset button while the value differs from `default`. Fields step by the scale's
/// step; a whole-number parameter's field refuses fractions.
fn number_control(
    ui: &mut Ui,
    spec: &ParamSpec,
    value: f64,
    default: f64,
    scale: &SliderScale,
    range: RangeInclusive<f64>,
    drafts: &mut NumericDrafts,
) -> Option<ParamEdit> {
    let mut edit = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = layout::SPACE_SM;
        let width = (ui.available_width() - NUMBER_FIELD_WIDTH - RESET_WIDTH).max(SLIDER_MINIMUM_WIDTH);
        let (slider, moved) = scale.show(ui, value, vec2(width, SLIDER_HEIGHT));
        let name = format!("{} slider", spec.title);
        slider.widget_info(|| egui::WidgetInfo::slider(true, value, name.as_str()));
        if let Some(moved) = moved {
            edit = Some(ParamEdit::new(moved, !slider.is_pointer_button_down_on()));
        } else if slider.drag_stopped() {
            edit = Some(ParamEdit::new(value, true));
        }

        let mut typed = value;
        let field_id = NumberField::id_in(ui, spec.id.as_str());
        let mut field = NumberField::new(spec.id.as_str(), &mut typed)
            .range(*range.start(), *range.end())
            .default_value(Some(default))
            .label(format!("{} value", spec.title));
        if matches!(spec.kind, ParamKind::Int { .. }) {
            field = field.integer();
        }
        if let Some(step) = scale.step {
            field = field.step(step);
        }
        let response = field.show(ui, drafts);
        edit = edit.take().or_else(|| edit_of(&response, typed));

        let modified = is_modified(value, Some(default));
        if modified && reset_button(ui, modified, default).clicked() {
            drafts.discard(field_id);
            edit = Some(ParamEdit::new(default, true));
        }
    });
    edit
}

/// A choice list of options; the edit is the chosen option's id.
fn option_control(ui: &mut Ui, spec: &ParamSpec, options: &[ParamOption], current: &str) -> Option<ParamEdit> {
    let titles: Vec<String> = options.iter().map(|option| option.title.clone()).collect();
    let mut index = options.iter().position(|option| option.id == current).unwrap_or_default() as f64;
    let response = choice_control(ui, spec.id.as_str(), &mut index, &titles);
    response.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, &spec.title));
    response.changed.then(|| ParamEdit::new(options[index as usize].id.clone(), true))
}

/// A color well with egui's picker. Graph colors are sRGB, so the kit's [`ColorControl`](crate::ColorControl), which
/// edits linear values, would round every choice twice.
fn color_well(ui: &mut Ui, title: &str, color: [f64; 3]) -> Option<ParamEdit> {
    let original = style::color32(color);
    let mut srgb = [original.r(), original.g(), original.b()];
    let response = ui.color_edit_button_srgb(&mut srgb);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ColorButton, true, title));
    let finished = !ui.input(|i| i.pointer.any_down());
    (srgb != [original.r(), original.g(), original.b()])
        .then(|| ParamEdit::new(style::param_color(srgb).to_vec(), finished))
}

/// Two numbers and a pad covering `range` on both axes, with the 0…1 square (the terrain or the tile) outlined. Drag on
/// the pad to place.
fn vector_pad(
    ui: &mut Ui,
    title: &str,
    value: [f64; 2],
    range: RangeInclusive<f64>,
    step: f64,
    drafts: &mut NumericDrafts,
) -> Option<ParamEdit> {
    let (min, max) = (*range.start(), *range.end());
    let mut edit = None;
    ui.horizontal(|ui| {
        for (axis, name) in [(0, "X"), (1, "Z")] {
            ui.label(egui::RichText::new(name).font(style::strong(10.0)).color(style::faint()));
            let mut next = value;
            let response = NumberField::new(name, &mut next[axis])
                .range(min, max)
                .step(step)
                .label(format!("{title} {name}"))
                .show(ui, drafts);
            if response.changed || response.committed() {
                edit = Some(ParamEdit::new(next.to_vec(), response.phase != EditPhase::Continuing));
            }
        }
    });

    let side = ui.available_width().min(140.0);
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), Sense::click_and_drag());
    let span = max - min;
    let to_screen = |v: [f64; 2]| {
        rect.min + vec2(((v[0] - min) / span) as f32 * rect.width(), ((v[1] - min) / span) as f32 * rect.height())
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, colors::field());
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0, colors::border()), StrokeKind::Inside);
    let unit = Rect::from_min_max(to_screen([0.0, 0.0]), to_screen([1.0, 1.0]));
    painter.rect_filled(unit, 0.0, style::with_opacity(colors::text(), 0.04));
    painter.rect_stroke(unit, 0.0, Stroke::new(1.0, style::with_opacity(colors::text(), 0.35)), StrokeKind::Inside);
    let handle = Rect::from_center_size(to_screen(value), vec2(10.0, 10.0));
    painter.rect(handle, 0.0, colors::accent(), Stroke::new(1.0, colors::canvas()), StrokeKind::Inside);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, format!("{title} pad")));

    let pointer = response.interact_pointer_pos();
    if (response.is_pointer_button_down_on() || response.drag_stopped() || response.clicked())
        && let Some(at) = pointer
    {
        let place = |t: f32| {
            let v = min + f64::from(t.clamp(0.0, 1.0)) * span;
            js::round(v / step) * step
        };
        let next = [place((at.x - rect.left()) / rect.width()), place((at.y - rect.top()) / rect.height())];
        let finished = response.drag_stopped() || response.clicked();
        if next != value || finished {
            edit = Some(ParamEdit::new(next.to_vec(), finished));
        }
    }
    edit
}

/// What the ramp editor remembers between frames.
#[derive(Clone, Debug, Default)]
struct RampState {
    selected: usize,
    /// The stop being dragged and the ramp as it was dragged (unsorted, so the dragged stop keeps its index).
    dragging: Option<(usize, Vec<RampStop>)>,
}

/// A gradient bar with draggable stops: click the bar to add a stop (taking the ramp's color there), select a stop to
/// recolor it, Remove it, or start again from a preset.
fn ramp_editor(
    ui: &mut Ui,
    id: Id,
    title: &str,
    stops: &[RampStop],
    presets: &[super::RampPreset],
) -> Option<ParamEdit> {
    let state_id = id.with("ramp");
    let mut state: RampState = ui.data_mut(|d| d.get_temp(state_id)).unwrap_or_default();
    let mut current: Vec<RampStop> = match &state.dragging {
        Some((_, dragged)) => dragged.clone(),
        None => stops.to_vec(),
    };
    state.selected = state.selected.min(current.len().saturating_sub(1));
    let mut edit = None;

    // The bar: click to add a stop.
    let width = ui.available_width();
    let (bar, bar_response) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click());
    style::paint_ramp(ui.painter(), bar, &current);
    ui.painter().rect_stroke(bar, 0.0, Stroke::new(1.0, colors::border()), StrokeKind::Inside);
    bar_response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, format!("{title} bar")));
    if bar_response.clicked()
        && let Some(at) = bar_response.interact_pointer_pos()
        && !current.is_empty()
    {
        let position = f64::from(((at.x - bar.left()) / bar.width()).clamp(0.0, 1.0));
        let mut sorted = current.clone();
        sorted.sort_by(|a, b| a.position.total_cmp(&b.position));
        let stop = RampStop::new(position, sample_ramp(&sorted, position));
        sorted.push(stop);
        sorted.sort_by(|a, b| a.position.total_cmp(&b.position));
        state.selected = sorted.iter().position(|candidate| *candidate == stop).unwrap_or(0);
        current = sorted;
        edit = Some(ParamEdit::new(current.clone(), true));
    }

    // The handles: drag to move.
    let (handles, handles_response) = ui.allocate_exact_size(vec2(width, 14.0), Sense::click_and_drag());
    let handle_x = |stop: &RampStop| handles.left() + stop.position as f32 * handles.width();
    if (handles_response.drag_started() || handles_response.clicked())
        && let Some(at) = handles_response.interact_pointer_pos()
    {
        let nearest = current
            .iter()
            .enumerate()
            .map(|(index, stop)| (index, (handle_x(stop) - at.x).abs()))
            .filter(|(_, distance)| *distance <= 10.0)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((index, _)) = nearest {
            state.selected = index;
            if handles_response.drag_started() {
                state.dragging = Some((index, current.clone()));
            }
        }
    }
    if handles_response.dragged()
        && let Some((index, dragged)) = &mut state.dragging
        && let Some(at) = handles_response.interact_pointer_pos()
    {
        dragged[*index].position = f64::from(((at.x - handles.left()) / handles.width()).clamp(0.0, 1.0));
        current = dragged.clone();
        edit = Some(ParamEdit::new(current.clone(), false));
    }
    if handles_response.drag_stopped()
        && let Some((index, dragged)) = state.dragging.take()
    {
        let moving = dragged[index];
        let mut sorted = dragged;
        sorted.sort_by(|a, b| a.position.total_cmp(&b.position));
        state.selected = sorted.iter().position(|stop| *stop == moving).unwrap_or(0);
        current = sorted;
        edit = Some(ParamEdit::new(current.clone(), true));
    }
    for (index, stop) in current.iter().enumerate() {
        let handle = Rect::from_center_size(Pos2::new(handle_x(stop), handles.center().y), vec2(12.0, 12.0));
        let ring = if index == state.selected { colors::text() } else { colors::muted() };
        ui.painter().rect(handle, 0.0, style::color32(stop.color), Stroke::new(2.0, ring), StrokeKind::Inside);
    }

    // The selected stop's color, Remove, presets.
    ui.horizontal(|ui| {
        if let Some(stop) = current.get(state.selected) {
            let original = style::color32(stop.color);
            let mut srgb = [original.r(), original.g(), original.b()];
            let well = ui.color_edit_button_srgb(&mut srgb);
            well.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ColorButton, true, "Stop color"));
            if srgb != [original.r(), original.g(), original.b()] {
                current[state.selected].color = style::param_color(srgb);
                let finished = !ui.input(|i| i.pointer.any_down());
                edit = Some(ParamEdit::new(current.clone(), finished));
            }
        }
        let remove = ui
            .add_enabled(current.len() > 2, egui::Button::new(egui::RichText::new("Remove").font(style::strong(10.5))));
        if remove.clicked() && current.len() > 2 {
            current.remove(state.selected);
            state.selected = state.selected.saturating_sub(1);
            edit = Some(ParamEdit::new(current.clone(), true));
        }
        if !presets.is_empty() {
            let combo = egui::ComboBox::from_id_salt(id.with("presets")).selected_text("Presets…").show_ui(ui, |ui| {
                for preset in presets {
                    if ui.selectable_label(false, preset.name).clicked() {
                        current = preset.stops.to_vec();
                        state.selected = 0;
                        edit = Some(ParamEdit::new(current.clone(), true));
                    }
                }
            });
            combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, "Ramp presets"));
        }
    });
    ui.data_mut(|d| d.insert_temp(state_id, state));
    edit
}

/// A square curve editor: drag points, click empty space to add one, double-click a point to remove it, or start again
/// from a straight line.
fn curve_editor(ui: &mut Ui, id: Id, title: &str, points: &[CurvePoint]) -> Option<ParamEdit> {
    let state_id = id.with("curve");
    let mut dragging: Option<(usize, Vec<CurvePoint>)> = ui.data_mut(|d| d.get_temp(state_id)).unwrap_or_default();
    let mut current = dragging.as_ref().map_or_else(|| points.to_vec(), |(_, dragged)| dragged.clone());
    let mut edit = None;

    let side = ui.available_width().min(220.0);
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, format!("{title} editor")));
    let to_screen =
        |point: CurvePoint| rect.min + vec2(point.x as f32 * rect.width(), (1.0 - point.y as f32) * rect.height());
    let from_screen = |at: Pos2| {
        CurvePoint::new(
            f64::from(((at.x - rect.left()) / rect.width()).clamp(0.0, 1.0)),
            f64::from((1.0 - (at.y - rect.top()) / rect.height()).clamp(0.0, 1.0)),
        )
    };
    let nearest = |points: &[CurvePoint], at: CurvePoint| {
        points
            .iter()
            .enumerate()
            .map(|(index, point)| (index, deterministic::hypot(point.x - at.x, point.y - at.y)))
            .filter(|(_, distance)| *distance < 0.05)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(index, _)| index)
    };

    if response.double_clicked()
        && let Some(at) = response.interact_pointer_pos()
        && let Some(index) = nearest(&current, from_screen(at))
        && current.len() > 2
    {
        current.remove(index);
        dragging = None;
        edit = Some(ParamEdit::new(current.clone(), true));
    } else if (response.drag_started() || response.clicked())
        && let Some(at) = response.interact_pointer_pos()
    {
        let point = from_screen(at);
        let index = match nearest(&current, point) {
            Some(index) => Some(index),
            None if current.len() < CURVE_POINTS => {
                current.push(point);
                edit = Some(ParamEdit::new(current.clone(), response.clicked()));
                Some(current.len() - 1)
            }
            None => None,
        };
        if response.drag_started()
            && let Some(index) = index
        {
            dragging = Some((index, current.clone()));
        }
    }
    if response.dragged()
        && let Some((index, dragged)) = &mut dragging
        && let Some(at) = response.interact_pointer_pos()
    {
        dragged[*index] = from_screen(at);
        current = dragged.clone();
        edit = Some(ParamEdit::new(current.clone(), false));
    }
    if response.drag_stopped()
        && let Some((_, dragged)) = dragging.take()
    {
        let mut sorted = dragged;
        sorted.sort_by(|a, b| a.x.total_cmp(&b.x));
        current = sorted;
        edit = Some(ParamEdit::new(current.clone(), true));
    }

    // Grid, the identity diagonal, the curve and its points.
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, colors::field());
    let grid = Stroke::new(1.0, style::tint(0.08));
    for i in 1..4 {
        let t = i as f32 / 4.0;
        painter.vline(rect.left() + t * rect.width(), rect.y_range(), grid);
        painter.hline(rect.x_range(), rect.top() + t * rect.height(), grid);
    }
    painter.line_segment([rect.left_bottom(), rect.right_top()], Stroke::new(1.0, style::tint(0.18)));
    let mut sorted = current.clone();
    sorted.sort_by(|a, b| a.x.total_cmp(&b.x));
    if !sorted.is_empty() {
        let line: Vec<Pos2> = (0..=110)
            .map(|i| {
                let x = f64::from(i) / 110.0;
                to_screen(CurvePoint::new(x, sample_curve(&sorted, x).clamp(0.0, 1.0)))
            })
            .collect();
        painter.add(egui::Shape::line(line, Stroke::new(2.0, colors::accent())));
    }
    for point in &current {
        painter.rect_filled(Rect::from_center_size(to_screen(*point), vec2(7.0, 7.0)), 0.0, colors::text());
    }
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0, colors::border()), StrokeKind::Inside);

    ui.horizontal(|ui| {
        if ui.button(egui::RichText::new("Linear").font(style::strong(10.5))).clicked() {
            current = vec![CurvePoint::new(0.0, 0.0), CurvePoint::new(1.0, 1.0)];
            dragging = None;
            edit = Some(ParamEdit::new(current.clone(), true));
        }
        ui.label(
            egui::RichText::new("Click to add, double-click to remove").font(style::body(10.0)).color(colors::muted()),
        );
    });
    ui.data_mut(|d| d.insert_temp(state_id, dragging));
    edit
}

/// An embedded file's button, with its name below. Returns whether the author asked for a file.
fn asset_picker(ui: &mut Ui, title: &str, name: Option<&str>) -> bool {
    let text = if name.is_some() { "Replace…" } else { "Choose image…" };
    let button = ui.add(components::button(text));
    button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{title}: {text}")));
    components::guidance(ui, name.unwrap_or("No image"));
    button.clicked()
}

/// A line of text, committed with Enter or by leaving the field.
fn text_field(ui: &mut Ui, id: Id, title: &str, value: &str) -> Option<String> {
    let text_id = id.with("text");
    let mut text = ui.data_mut(|d| d.get_temp::<String>(text_id)).unwrap_or_else(|| value.to_owned());
    let field = ui.add(
        egui::TextEdit::singleline(&mut text)
            .id(text_id.with("field"))
            .font(style::body(11.5))
            .desired_width(f32::INFINITY),
    );
    field.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, title));
    if field.has_focus() {
        ui.data_mut(|d| d.insert_temp(text_id, text));
        None
    } else {
        ui.data_mut(|d| d.remove::<String>(text_id));
        (field.lost_focus() && text != value).then_some(text)
    }
}
