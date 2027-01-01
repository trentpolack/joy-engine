// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! One control per kind of parameter, built from the page's numbers, choices, and fields, with ramps, curves, and
//! placement pads built here. Each reports a [`ParamEdit`] when the author changed the value, with `finished` set at the
//! end of a gesture so undo can stop coalescing.

use super::{
    EditorHost,
    FileRequest,
    ParamEdit,
    RampPreset,
    style,
};
use crate::lab_values::{
    EditPhase,
    SliderScale,
};
use crate::page::{
    self,
    Action,
    PageComponents,
    PageDisplayColor,
    PageEdit,
    PageFields,
    PageNumber,
    PageSeed,
    PageUi,
    TextField,
};
use egui::{
    Color32,
    Pos2,
    pos2,
};
use joy_core::math::deterministic;
use joy_game_ui::{
    PageEventKind,
    PageNode,
};
use joy_node_graph::{
    CurvePoint,
    GraphFile,
    ParamKind,
    ParamSpec,
    ParamValue,
    RampStop,
    SEED_MAX,
    js,
    sample_curve,
    sample_ramp,
};
use std::collections::HashMap;
use std::fmt::Write;

/// Placement step of a vector parameter that names none.
const VECTOR_STEP: f64 = 0.01;

/// Most points a curve gets from clicks, and how near a press takes one, in the curve's own units.
const CURVE_POINTS: usize = 16;
const CURVE_REACH: f64 = 0.05;

/// Segments a curve is drawn with.
const CURVE_SEGMENTS: u32 = 110;

/// How near a press takes a ramp's stop, in logical points.
const STOP_REACH: f32 = 10.0;

/// Most seconds between the presses of a double click.
const DOUBLE_CLICK_SECONDS: f64 = 0.4;

/// What the ramp control says under its title's tooltip when the parameter has no help of its own.
const RAMP_HELP: &str = "Click the bar to add a stop; drag stops to move them.";

/// Builds parameter controls, keeping what they need between frames: each ramp's selected stop, and the point being
/// dragged. One serves every parameter of a page; [`clear`](Self::clear) it when the node shown changes.
#[derive(Debug, Default)]
pub struct PageParams {
    /// Selected stops, by control name.
    selected: HashMap<String, usize>,
    drag: Option<PointDrag>,
    last_press: Option<Press>,
}

/// A ramp's stop or a curve's point following the pointer. Points stay in the order the drag found them, so `index`
/// keeps its meaning while they cross.
#[derive(Clone, Debug)]
struct PointDrag {
    /// The control.
    name: String,
    index: usize,
    points: Points,
    /// Whether the drag has changed anything yet.
    moved: bool,
}

#[derive(Clone, Debug)]
enum Points {
    Ramp(Vec<RampStop>),
    Curve(Vec<CurvePoint>),
}

/// A press on a curve, to tell a double click by.
#[derive(Clone, Debug)]
struct Press {
    name: String,
    at: CurvePoint,
    seconds: f64,
}

impl PageParams {
    /// Forget selections and drags, for another node.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The control called `name` for `spec` on `node`, showing `value` (resolved, so of the spec's kind). Hidden
    /// parameters (`visible_when`) are the caller's to skip. Asset controls ask `host` for a file, which arrives later
    /// through [`EditorSession::embed_file`](super::EditorSession::embed_file).
    // The page's two halves and the host each have to be borrowed on their own.
    #[allow(clippy::too_many_arguments)]
    pub fn show<S>(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        name: &str,
        node: &str,
        spec: &ParamSpec,
        value: &ParamValue,
        document: &GraphFile<S>,
        host: &mut impl EditorHost<S>,
    ) -> Option<ParamEdit> {
        let title = spec.title.as_str();
        let help = spec.help.as_deref();
        match &spec.kind {
            ParamKind::Float {
                unit,
                ..
            } => {
                let number = value.as_number().unwrap_or_default();
                let hint =
                    unit.as_deref().map(|unit| host.unit_hint(unit, number, &document.settings)).unwrap_or_default();
                param_row(ui, name, title, help, |ui| float_control(ui, fields, name, spec, number, &hint))
            }
            ParamKind::Int {
                min,
                max,
                default,
                ..
            } => {
                let mut number = value.as_number().unwrap_or_default();
                let edit = param_row(ui, name, title, help, |ui| {
                    PageNumber::new(name, &mut number)
                        .range(*min as f64, *max as f64)
                        .integer()
                        .default_value(Some(*default as f64))
                        .show(ui, fields)
                });
                edit_of(edit, number)
            }
            ParamKind::Seed {
                ..
            } => {
                let mut seed = value.as_number().unwrap_or_default();
                let edit = param_row(ui, name, title, help, |ui| {
                    PageSeed::new(name, &mut seed, 0.0, f64::from(SEED_MAX)).show(ui, fields)
                });
                edit_of(edit, seed)
            }
            ParamKind::Bool {
                ..
            } => {
                let mut on = value.as_bool().unwrap_or_default();
                let state = if on { "On" } else { "Off" };
                param_row(ui, name, title, help, |ui| page::checkbox(ui, name, state, &mut on))
                    .then(|| ParamEdit::new(on, true))
            }
            ParamKind::Option {
                options,
                ..
            } => {
                let current = value.as_str().unwrap_or_default();
                let options = options.iter().map(|option| (option.id.as_str(), option.title.as_str()));
                param_row(ui, name, title, help, |ui| page::choice(ui, name, current, options))
                    .map(|chosen| ParamEdit::new(chosen, true))
            }
            ParamKind::Color {
                ..
            } => {
                let mut color = match value.as_numbers() {
                    Some(&[r, g, b]) => [r, g, b],
                    _ => [0.0; 3],
                };
                let edit =
                    param_row(ui, name, title, help, |ui| PageDisplayColor::new(name, &mut color).show(ui, fields));
                edit_of(edit, color.to_vec())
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
                let pad = PadRange {
                    min: *min,
                    max: *max,
                    step: step.unwrap_or(VECTOR_STEP),
                };
                param_row(ui, name, title, help, |ui| vector_pad(ui, fields, name, vector, &pad))
            }
            ParamKind::Ramp {
                ..
            } => {
                let stops = value.as_ramp().unwrap_or_default();
                let presets = host.ramp_presets();
                let help = Some(help.unwrap_or(RAMP_HELP));
                wide_row(ui, name, title, help, |ui| self.ramp(ui, fields, name, stops, presets))
            }
            ParamKind::Curve {
                ..
            } => {
                let points = value.as_curve().unwrap_or_default();
                wide_row(ui, name, title, help, |ui| self.curve(ui, fields, name, points))
            }
            ParamKind::Asset {
                accept,
                ..
            } => {
                let current = value.as_str().unwrap_or_default();
                let file = document.assets.get(current).map(|asset| asset.name.as_str());
                if param_row(ui, name, title, help, |ui| asset_picker(ui, name, file)) {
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
                param_row(ui, name, title, help, |ui| TextField::new(name, text).label(title).show(ui, fields))
                    .map(|text| ParamEdit::new(text, true))
            }
        }
    }

    /// A gradient bar (`name:bar`) over draggable stops (`name:stops`): press the bar to add a stop, which takes the
    /// ramp's color there; select a stop to recolor it (`name:color`), remove it (`name:remove`), or start again from a
    /// preset (`name:presets`).
    fn ramp(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        name: &str,
        stops: &[RampStop],
        presets: &[RampPreset],
    ) -> Option<ParamEdit> {
        let mut edit = None;
        let mut current = match &self.drag {
            Some(PointDrag {
                name: dragged,
                points: Points::Ramp(points),
                ..
            }) if dragged == name => points.clone(),
            _ => stops.to_vec(),
        };
        let mut selected = self.selected.get(name).copied().unwrap_or(0).min(current.len().saturating_sub(1));

        let fill = format!("background: {}", ramp_gradient(&current));
        let (bar, ()) = ui.style(&fill).id("bar").class("graph-ramp-bar").element("div", |_| {});
        page::name_element(ui, &bar, &format!("{name}:bar"));
        for event in fields.events_on(ui, bar.node()) {
            if let PageEventKind::Press {
                x,
                y,
            } = event.kind
                && let Some(at) = place(ui, bar.node(), x, y)
                && !current.is_empty()
            {
                let position = f64::from(at.x);
                sort_stops(&mut current);
                let stop = RampStop::new(position, sample_ramp(&current, position));
                current.push(stop);
                sort_stops(&mut current);
                selected = current.iter().position(|candidate| *candidate == stop).unwrap_or(0);
                edit = Some(ParamEdit::new(current.clone(), true));
            }
        }

        let (handles, ()) = ui.class("graph-ramp-stops").id("stops").element("div", |ui| {
            for (index, stop) in current.iter().enumerate() {
                let place = format!("left: {}%; background: {}", stop.position * 100.0, srgb(stop.color));
                ui.class(if index == selected { "graph-stop selected" } else { "graph-stop" });
                ui.id(index).style(&place).element("i", |_| {});
            }
        });
        page::name_element(ui, &handles, &format!("{name}:stops"));
        let moved = self.drag_stops(ui, fields, name, handles.node(), &mut current, &mut selected);
        edit = moved.or(edit);

        ui.class("row").id("actions").element("div", |ui| {
            if let Some(stop) = current.get_mut(selected) {
                let well = format!("{name}:color");
                let picked = PageDisplayColor::new(&well, &mut stop.color).show(ui, fields);
                edit = edit_of(picked, current.clone()).or(edit.take());
            }
            let remove = format!("{name}:remove");
            if Action::new(&remove, "Remove").enabled(current.len() > 2).clicked(ui) && current.len() > 2 {
                current.remove(selected);
                selected = selected.saturating_sub(1);
                edit = Some(ParamEdit::new(current.clone(), true));
            }
            if presets.is_empty() {
                return;
            }
            let options = presets.iter().map(|preset| (preset.name, preset.name));
            let chosen = page::choice(ui, &format!("{name}:presets"), "Presets…", options);
            if let Some(preset) = chosen.and_then(|chosen| presets.iter().find(|preset| preset.name == chosen)) {
                selected = 0;
                edit = Some(ParamEdit::new(preset.stops.to_vec(), true));
            }
        });
        self.selected.insert(name.to_owned(), selected);
        edit
    }

    /// Follow the pointer over a ramp's stops. Leaves the ramp as it now is in `current`.
    fn drag_stops(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &PageFields,
        name: &str,
        handles: PageNode,
        current: &mut Vec<RampStop>,
        selected: &mut usize,
    ) -> Option<ParamEdit> {
        let mut edit = None;
        for event in fields.events_on(ui, handles) {
            match event.kind {
                PageEventKind::Press {
                    x,
                    y,
                } => {
                    let Some(at) = place(ui, handles, x, y) else { continue };
                    let width = page::drawn_rect(ui, handles).map_or(1.0, |rect| rect.width());
                    let distance = |stop: &RampStop| ((stop.position as f32) - at.x).abs() * width;
                    let Some(index) = nearest(current.iter().map(|stop| f64::from(distance(stop))), STOP_REACH.into())
                    else {
                        continue;
                    };
                    *selected = index;
                    self.drag = Some(PointDrag {
                        name: name.to_owned(),
                        index,
                        points: Points::Ramp(current.clone()),
                        moved: false,
                    });
                }
                PageEventKind::Drag {
                    x,
                    y,
                } => {
                    let Some(at) = place(ui, handles, x, y) else { continue };
                    let Some((index, points)) = self.dragged_stops(name) else { continue };
                    points[index].position = f64::from(at.x);
                    current.clone_from(points);
                    edit = Some(ParamEdit::new(current.clone(), false));
                }
                PageEventKind::Release => {
                    let Some(drag) = self.drag.take_if(|drag| drag.name == name) else { continue };
                    let Points::Ramp(mut points) = drag.points else { continue };
                    let moving = points[drag.index];
                    sort_stops(&mut points);
                    *selected = points.iter().position(|stop| *stop == moving).unwrap_or(0);
                    *current = points;
                    if drag.moved {
                        edit = Some(ParamEdit::new(current.clone(), true));
                    }
                }
                _ => {}
            }
        }
        edit
    }

    /// The stops being dragged on the ramp called `name`, marked as moved.
    fn dragged_stops(&mut self, name: &str) -> Option<(usize, &mut Vec<RampStop>)> {
        let drag = self.drag.as_mut().filter(|drag| drag.name == name)?;
        drag.moved = true;
        match &mut drag.points {
            Points::Ramp(points) => Some((drag.index, points)),
            Points::Curve(_) => None,
        }
    }

    /// A square curve editor (`name:plot`): drag points, press empty space to add one, double-click a point to remove
    /// it, or start again from a straight line (`name:linear`).
    fn curve(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &PageFields,
        name: &str,
        points: &[CurvePoint],
    ) -> Option<ParamEdit> {
        let mut edit = None;
        let mut current = match &self.drag {
            Some(PointDrag {
                name: dragged,
                points: Points::Curve(points),
                ..
            }) if dragged == name => points.clone(),
            _ => points.to_vec(),
        };
        let markup = curve_markup(&current);
        let (plot, ()) = ui.class("graph-curve").id("plot").element("div", |ui| {
            ui.html(&markup);
        });
        page::name_element(ui, &plot, &format!("{name}:plot"));
        for event in fields.events_on(ui, plot.node()) {
            match event.kind {
                PageEventKind::Press {
                    x,
                    y,
                } => {
                    let Some(at) = curve_place(ui, plot.node(), x, y) else { continue };
                    edit = self.press_curve(ui.document().time(), name, at, &mut current).or(edit);
                }
                PageEventKind::Drag {
                    x,
                    y,
                } => {
                    let Some(at) = curve_place(ui, plot.node(), x, y) else { continue };
                    let Some(drag) = self.drag.as_mut().filter(|drag| drag.name == name) else { continue };
                    let Points::Curve(points) = &mut drag.points else { continue };
                    points[drag.index] = at;
                    drag.moved = true;
                    current.clone_from(points);
                    edit = Some(ParamEdit::new(current.clone(), false));
                }
                PageEventKind::Release => {
                    let Some(drag) = self.drag.take_if(|drag| drag.name == name) else { continue };
                    let Points::Curve(mut points) = drag.points else { continue };
                    points.sort_by(|a, b| a.x.total_cmp(&b.x));
                    current = points;
                    if drag.moved {
                        edit = Some(ParamEdit::new(current.clone(), true));
                    }
                }
                _ => {}
            }
        }

        ui.class("row").id("actions").element("div", |ui| {
            if Action::new(&format!("{name}:linear"), "Linear").clicked(ui) {
                self.drag = None;
                edit = Some(ParamEdit::new(vec![CurvePoint::new(0.0, 0.0), CurvePoint::new(1.0, 1.0)], true));
            }
            ui.class("hint").text("Click to add, double-click to remove");
        });
        edit
    }

    /// A press on a curve: takes the point there or adds one, or removes the point a double click landed on.
    fn press_curve(
        &mut self,
        seconds: f64,
        name: &str,
        at: CurvePoint,
        current: &mut Vec<CurvePoint>,
    ) -> Option<ParamEdit> {
        let distance = |a: CurvePoint, b: CurvePoint| deterministic::hypot(a.x - b.x, a.y - b.y);
        let double = self.last_press.take().is_some_and(|last| {
            (last.name == name)
                && ((seconds - last.seconds) < DOUBLE_CLICK_SECONDS)
                && (distance(last.at, at) < CURVE_REACH)
        });
        let found = nearest(current.iter().map(|point| distance(*point, at)), CURVE_REACH);
        if double {
            self.drag = None;
            let index = found.filter(|_| current.len() > 2)?;
            current.remove(index);
            return Some(ParamEdit::new(current.clone(), true));
        }
        self.last_press = Some(Press {
            name: name.to_owned(),
            at,
            seconds,
        });
        let added = found.is_none();
        let index = match found {
            Some(index) => index,
            None if current.len() < CURVE_POINTS => {
                current.push(at);
                current.len() - 1
            }
            None => return None,
        };
        self.drag = Some(PointDrag {
            name: name.to_owned(),
            index,
            points: Points::Curve(current.clone()),
            moved: added,
        });
        added.then(|| ParamEdit::new(current.clone(), false))
    }
}

/// A labeled control row on an authoring page: the title (with `help` as its tooltip) in a fixed column, then the
/// control. A tool's own settings panel gets the inspector's look from it.
pub fn param_row<Output>(
    ui: &mut PageUi<'_>,
    name: &str,
    title: &str,
    help: Option<&str>,
    build: impl FnOnce(&mut PageUi<'_>) -> Output,
) -> Output {
    labeled(ui, "graph-row", name, title, help, build)
}

/// A row for a control that needs the full width (ramps, curves): the title above it.
fn wide_row<Output>(
    ui: &mut PageUi<'_>,
    name: &str,
    title: &str,
    help: Option<&str>,
    build: impl FnOnce(&mut PageUi<'_>) -> Output,
) -> Output {
    labeled(ui, "graph-row wide", name, title, help, build)
}

fn labeled<Output>(
    ui: &mut PageUi<'_>,
    classes: &str,
    name: &str,
    title: &str,
    help: Option<&str>,
    build: impl FnOnce(&mut PageUi<'_>) -> Output,
) -> Output {
    let (_, output) = ui.class(classes).id(("param-row", name)).element("div", |ui| {
        let label = ui.class(if help.is_some() { "graph-title help" } else { "graph-title" }).text(title);
        if let Some(help) = help {
            ui.tooltip(&label, help);
        }
        let (_, output) = ui.class("graph-control").element("div", build);
        output
    });
    output
}

/// What a page control's edit means for a parameter it edited in place.
fn edit_of(edit: PageEdit, value: impl Into<ParamValue>) -> Option<ParamEdit> {
    (edit.changed || edit.committed()).then(|| ParamEdit::new(value, edit.phase != EditPhase::Continuing))
}

/// A float: a slider over `slider_min…slider_max` (logarithmic when asked), an exact field that takes anything in
/// `min…max`, and the host's unit hint underneath.
fn float_control(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    name: &str,
    spec: &ParamSpec,
    value: f64,
    hint: &str,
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
    let scale = SliderScale {
        low,
        high: slider_max.unwrap_or(*max),
        step: *step,
        logarithmic: *logarithmic && (low > 0.0),
    };
    let mut number = value;
    let mut control =
        PageNumber::new(name, &mut number).range(*min, *max).slider_scale(scale).default_value(Some(*default));
    if let Some(step) = step {
        control = control.step(*step);
    }
    let edit = control.show(ui, fields);
    if !hint.is_empty() {
        ui.class("hint").text(hint);
    }
    edit_of(edit, number)
}

/// What a placement pad covers on both axes.
struct PadRange {
    min: f64,
    max: f64,
    step: f64,
}

/// Two numbers and a pad (`name:pad`) covering `range` on both axes, with the 0…1 square (the terrain or the tile)
/// outlined. Press or drag on the pad to place.
fn vector_pad(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    name: &str,
    value: [f64; 2],
    range: &PadRange,
) -> Option<ParamEdit> {
    let mut next = value;
    let (minimums, maximums) = ([range.min; 2], [range.max; 2]);
    let numbers = PageComponents::new(name, &mut next, &["X", "Z"]).bounds(&minimums, &maximums);
    let typed = numbers.without_sliders().step(range.step).show(ui, fields);
    let mut edit = edit_of(typed, next.to_vec());

    let span = range.max - range.min;
    let percent = |axis: f64| ((axis - range.min) / span) * 100.0;
    let (pad, ()) = ui.class("graph-pad").id("pad").element("div", |ui| {
        let (corner, side) = (percent(0.0), 100.0 / span);
        let unit = format!("left: {corner}%; top: {corner}%; width: {side}%; height: {side}%");
        ui.class("graph-pad-unit").id("unit").style(&unit).element("i", |_| {});
        let handle = format!("left: {}%; top: {}%", percent(next[0]), percent(next[1]));
        ui.class("graph-pad-handle").id("handle").style(&handle).element("i", |_| {});
    });
    page::name_element(ui, &pad, &format!("{name}:pad"));
    let snapped = |fraction: f32| {
        let value = range.min + (f64::from(fraction) * span);
        js::round(value / range.step) * range.step
    };
    for event in fields.events_on(ui, pad.node()) {
        match event.kind {
            PageEventKind::Press {
                x,
                y,
            }
            | PageEventKind::Drag {
                x,
                y,
            } => {
                if let Some(at) = place(ui, pad.node(), x, y) {
                    next = [snapped(at.x), snapped(at.y)];
                    edit = Some(ParamEdit::new(next.to_vec(), false));
                }
            }
            PageEventKind::Release => edit = Some(ParamEdit::new(next.to_vec(), true)),
            _ => {}
        }
    }
    edit
}

/// An embedded file's button, with its name below. Returns whether the author asked for a file.
fn asset_picker(ui: &mut PageUi<'_>, name: &str, file: Option<&str>) -> bool {
    let label = if file.is_some() { "Replace…" } else { "Choose image…" };
    let clicked = Action::new(name, label).clicked(ui);
    page::label(ui, "hint", &format!("{name}:file"), file.unwrap_or("No image"));
    clicked
}

/// Where a page point is in `node`'s box, 0…1 on both axes, held to its edges.
fn place(ui: &mut PageUi<'_>, node: PageNode, x: f32, y: f32) -> Option<Pos2> {
    let (across, down) = ui.document().fraction_in(node, x, y)?;
    Some(pos2(across, down))
}

fn curve_place(ui: &mut PageUi<'_>, node: PageNode, x: f32, y: f32) -> Option<CurvePoint> {
    let at = place(ui, node, x, y)?;
    Some(CurvePoint::new(f64::from(at.x), 1.0 - f64::from(at.y)))
}

/// The nearest of `distances` within `reach`.
fn nearest(distances: impl Iterator<Item = f64>, reach: f64) -> Option<usize> {
    distances
        .enumerate()
        .filter(|(_, distance)| *distance <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(index, _)| index)
}

fn sort_stops(stops: &mut [RampStop]) {
    stops.sort_by(|a, b| a.position.total_cmp(&b.position));
}

/// The ramp as a CSS gradient, linear between stops like [`sample_ramp`].
fn ramp_gradient(stops: &[RampStop]) -> String {
    let mut sorted = stops.to_vec();
    sort_stops(&mut sorted);
    if let [only] = sorted[..] {
        return srgb(only.color);
    }
    let stops: Vec<String> =
        sorted.iter().map(|stop| format!("{} {}%", srgb(stop.color), stop.position * 100.0)).collect();
    format!("linear-gradient(to right, {})", stops.join(", "))
}

/// A curve's grid, identity diagonal, line, and points, in a 100-unit square.
fn curve_markup(points: &[CurvePoint]) -> String {
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| a.x.total_cmp(&b.x));
    let mut line = String::new();
    if !sorted.is_empty() {
        for segment in 0..=CURVE_SEGMENTS {
            let x = f64::from(segment) / f64::from(CURVE_SEGMENTS);
            let y = sample_curve(&sorted, x).clamp(0.0, 1.0);
            // Writing to a string never fails.
            let _ = write!(line, "{:.2},{:.2} ", x * 100.0, (1.0 - y) * 100.0);
        }
    }
    let mut handles = String::new();
    for point in points {
        let (x, y) = ((point.x * 100.0) - 1.6, ((1.0 - point.y) * 100.0) - 1.6);
        let _ = write!(handles, r#"<rect class="point" x="{x:.2}" y="{y:.2}" width="3.2" height="3.2"/>"#);
    }
    format!(
        r#"<svg viewBox="0 0 100 100"><path class="grid" d="M25 0V100M50 0V100M75 0V100M0 25H100M0 50H100M0 75H100M0 100L100 0"/><polyline class="line" points="{}"/>{handles}</svg>"#,
        line.trim_end()
    )
}

/// A graph color as CSS.
fn srgb(color: [f64; 3]) -> String {
    css_color(style::color32(color))
}

/// An opaque egui color as CSS.
pub(super) fn css_color(color: Color32) -> String {
    let [red, green, blue, _] = color.to_array();
    format!("#{red:02x}{green:02x}{blue:02x}")
}
