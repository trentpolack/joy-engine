// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Effect parameter cards: a type menu, the name, a linear-RGBA swatch for colors, collapse and delete buttons, then the
//! values (a bounded scalar, or XYZ and RGBA components) and the per-component bounds beneath. Collapsing hides the
//! editors without changing the effect and keeps a compact summary.

use joy_engine::development::lab_values::format_number;
use joy_engine::development::page::{
    self,
    Action,
    PageColor,
    PageComponents,
    PageEdit,
    PageFields,
    PageNumber,
    PageUi,
    TextField,
    Tone,
    icons,
};
use joy_engine::particles::ParticleParameter;

use crate::document::{
    self,
    Bound,
    ParameterKind,
    bound_limits,
    check_bound,
    clamp_parameter_value,
    parameter_components,
};
use crate::session::JoyfxEditor;

/// A structural change a card requested; applied after the list is built.
enum CardAction {
    Collapse(String, bool),
    Delete(String),
    Rename(String, String),
    Kind(String, ParameterKind),
}

/// Build every parameter card and apply the author's edits to `lab`.
pub fn parameter_cards(ui: &mut PageUi<'_>, fields: &mut PageFields, lab: &mut JoyfxEditor) {
    if lab.asset().parameters.is_empty() {
        page::empty(ui, "No named parameters.");
        return;
    }
    let names: Vec<String> = lab.asset().parameters.keys().cloned().collect();
    let mut actions = Vec::new();
    let mut edit = PageEdit::default();
    for name in &names {
        let collapsed = lab.collapsed_parameters.contains(name);
        let Some(parameter) = lab.asset_mut().parameters.get_mut(name) else {
            continue;
        };
        ui.class("joyfx-parameter").id(("parameter", name)).element("section", |ui| {
            edit = edit.merge(heading(ui, fields, name, parameter, collapsed, &mut actions));
            if collapsed {
                let summary = parameter_summary(parameter);
                if !summary.is_empty() {
                    ui.class("code").text(summary);
                }
            } else {
                edit = edit.merge(values(ui, fields, name, parameter));
                edit = edit.merge(bounds(ui, fields, name, parameter));
            }
        });
    }

    lab.property_edited(edit);
    for action in actions {
        apply(lab, fields, action);
    }
}

/// The compact value shown while a card is collapsed; read-only rounding never changes the value. Colors show their
/// swatch instead.
pub fn parameter_summary(parameter: &ParticleParameter) -> String {
    let rounded = |value: f64| format_number((value * 1000.0).round() / 1000.0);
    match parameter {
        ParticleParameter::Scalar {
            value,
            ..
        } => rounded(*value),
        ParticleParameter::Vector3 {
            value,
            ..
        } => ["X", "Y", "Z"]
            .iter()
            .zip(value)
            .map(|(axis, value)| format!("{axis} {}", rounded(*value)))
            .collect::<Vec<_>>()
            .join(" · "),
        ParticleParameter::Color {
            ..
        } => String::new(),
    }
}

/// The card's heading: type, name, swatch, collapse, and delete.
fn heading(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    name: &str,
    parameter: &mut ParticleParameter,
    collapsed: bool,
    actions: &mut Vec<CardAction>,
) -> PageEdit {
    let mut edit = PageEdit::default();
    ui.class("joyfx-parameter-heading").id("heading").element("div", |ui| {
        let kind = ParameterKind::of(parameter);
        let (menu, ()) = ui.class("joyfx-parameter-type").id("type").element("div", |ui| {
            page::menu(ui, &format!("parameter-type:{name}"), kind.code(), |ui| {
                for option in [ParameterKind::Scalar, ParameterKind::Vector, ParameterKind::Color] {
                    let item = format!("parameter-type:{name}:{}", option.label());
                    if page::menu_item(ui, &item, option.label(), "", option == kind) && option != kind {
                        actions.push(CardAction::Kind(name.to_owned(), option));
                    }
                }
            });
        });
        ui.tooltip(&menu, &format!("{name} type"));

        let label = format!("{name} name");
        if let Some(next) = TextField::new(&format!("parameter-name:{name}"), name).label(&label).show(ui, fields) {
            actions.push(CardAction::Rename(name.to_owned(), next));
        }
        if let ParticleParameter::Color {
            value,
            min,
            max,
        } = parameter
        {
            edit = PageColor::new(&format!("parameter-color:{name}"), value, min, max).show(ui, fields);
        }

        let (icon, verb) = if collapsed { (icons::DOWN, "Expand") } else { (icons::UP, "Collapse") };
        let (button, tip) = (format!("parameter-collapse:{name}"), format!("{verb} {name} values"));
        if Action::new(&button, "").icon(icon).tone(Tone::Quiet).tip(&tip).clicked(ui) {
            actions.push(CardAction::Collapse(name.to_owned(), !collapsed));
        }
        let (button, tip) = (format!("parameter-delete:{name}"), format!("Delete {name}"));
        ui.class("joyfx-delete");
        if Action::new(&button, "").icon(icons::CLOSE).tone(Tone::Quiet).tip(&tip).clicked(ui) {
            actions.push(CardAction::Delete(name.to_owned()));
        }
    });
    edit
}

/// The parameter's default value: `parameter:<name>`, with components `parameter:<name>:X` and so on.
fn values(ui: &mut PageUi<'_>, fields: &mut PageFields, name: &str, parameter: &mut ParticleParameter) -> PageEdit {
    let field = value_field(name);
    match parameter {
        ParticleParameter::Scalar {
            value,
            min,
            max,
        } => PageNumber::new(&field, value).range(*min, *max).show(ui, fields),
        ParticleParameter::Vector3 {
            value,
            min,
            max,
        } => PageComponents::xyz(&field, value).bounds(min, max).show(ui, fields),
        ParticleParameter::Color {
            value,
            min,
            max,
        } => PageComponents::rgba(&field, value).bounds(min, max).show(ui, fields),
    }
}

/// The range each component accepts, in a section that starts closed.
fn bounds(ui: &mut PageUi<'_>, fields: &mut PageFields, name: &str, parameter: &mut ParticleParameter) -> PageEdit {
    let kind = ParameterKind::of(parameter);
    let title = if kind == ParameterKind::Color { "Bounds · Linear RGB (HDR) · Alpha 0–1" } else { "Bounds" };
    let mut edit = PageEdit::default();
    ui.class("joyfx-bounds").id("bounds").element("div", |ui| {
        page::collapsible(ui, &format!("parameter-bounds:{name}"), title, false, |ui| {
            for (component, label) in component_labels(kind).iter().enumerate() {
                ui.class("joyfx-bound").id(component).element("div", |ui| {
                    if !label.is_empty() {
                        ui.class("joyfx-bound-axis").text(label);
                    }
                    for bound in [Bound::Minimum, Bound::Maximum] {
                        ui.class("joyfx-bound-name").text(if bound == Bound::Minimum { "MIN" } else { "MAX" });
                        edit = edit.merge(bound_field(ui, fields, name, parameter, bound, component));
                    }
                });
            }
        });
    });
    edit
}

/// One end of a component's range. Tightened bounds clamp the value immediately.
fn bound_field(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    name: &str,
    parameter: &mut ParticleParameter,
    bound: Bound,
    component: usize,
) -> PageEdit {
    let (lower, upper) = bound_limits(parameter, component);
    let snapshot = parameter.clone();
    let field = bound_name(name, bound, component);
    let (_, minimums, maximums) = parameter_components(parameter);
    let value = if bound == Bound::Minimum { &mut minimums[component] } else { &mut maximums[component] };
    let number = PageNumber::new(&field, value).range(lower, upper).step(0.1).without_slider();
    let edit = number.check(|value| check_bound(&snapshot, bound, component, value)).show(ui, fields);
    if edit.changed {
        clamp_parameter_value(parameter);
    }
    edit
}

/// Apply a structural change through the document, and report a refusal.
fn apply(lab: &mut JoyfxEditor, fields: &mut PageFields, action: CardAction) {
    let result = match action {
        CardAction::Collapse(name, collapse) => {
            if collapse {
                lab.collapsed_parameters.insert(name);
            } else {
                lab.collapsed_parameters.remove(&name);
            }
            Ok(false)
        }
        CardAction::Delete(name) => document::delete_parameter(lab.asset_mut(), &name).map(|()| {
            lab.collapsed_parameters.remove(&name);
            discard_drafts(fields, &name);
            true
        }),
        CardAction::Rename(name, next) => document::rename_parameter(lab.asset_mut(), &name, &next).map(|renamed| {
            let Some(renamed) = renamed else {
                return false;
            };
            if lab.collapsed_parameters.remove(&name) {
                lab.collapsed_parameters.insert(renamed);
            }
            discard_drafts(fields, &name);
            true
        }),
        CardAction::Kind(name, kind) => document::change_parameter_kind(lab.asset_mut(), &name, kind).map(|()| {
            discard_drafts(fields, &name);
            true
        }),
    };
    match result {
        Ok(true) => lab.structure_changed(),
        Ok(false) => {}
        Err(message) => lab.show_error(message),
    }
}

/// Drop what was typed into the number fields of a parameter that no longer has them.
fn discard_drafts(fields: &mut PageFields, name: &str) {
    let value = value_field(name);
    fields.discard(&value);
    for kind in [ParameterKind::Vector, ParameterKind::Color] {
        for (component, label) in component_labels(kind).iter().enumerate() {
            fields.discard(&format!("{value}:{label}"));
            for bound in [Bound::Minimum, Bound::Maximum] {
                fields.discard(&bound_name(name, bound, component));
            }
        }
    }
}

fn value_field(name: &str) -> String {
    format!("parameter:{name}")
}

fn bound_name(name: &str, bound: Bound, component: usize) -> String {
    let end = if bound == Bound::Minimum { "minimum" } else { "maximum" };
    format!("parameter-{end}:{name}:{component}")
}

fn component_labels(kind: ParameterKind) -> &'static [&'static str] {
    match kind {
        ParameterKind::Scalar => &[""],
        ParameterKind::Vector => &["X", "Y", "Z"],
        ParameterKind::Color => &["R", "G", "B", "A"],
    }
}
