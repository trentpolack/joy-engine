// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Mesh and material parameter controls (UI module). Mesh parameters
//! offer the current mesh, a unit box or sphere, and a geometry-only GLB import; material parameters edit linear RGBA
//! base color (alpha below one switches to BLEND), metallic, and roughness. Controls own no runtime state: every edit
//! publishes an explicit override.

use joy_engine::development::page::{
    self,
    Action,
    PageColor,
    PageComponents,
    PageEdit,
    PageFields,
    PageNumber,
    PageUi,
};

use crate::page_controls::guidance;
use crate::parameter_controls::{
    ParameterAction,
    ParameterHeading,
    parameter_control_name,
};
use crate::parameter_values::{
    MeshPreset,
    ParameterKind,
    ResourceParameter,
    material_factors,
    mesh_name,
    mesh_summary,
    with_material_color,
    with_material_factor,
};

/// The mesh source that stands for the mesh the parameter has now.
const CURRENT_MESH: &str = "current";

/// A mesh or material's heading and controls; `message` replaces the mesh status line while an import reports progress or
/// failure.
pub fn resource_controls(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    parameter: &mut ResourceParameter,
    overridden: bool,
    message: Option<&str>,
    actions: &mut Vec<ParameterAction>,
) {
    let name = parameter_control_name(&parameter.name);
    let is_mesh = parameter.kind == ParameterKind::Mesh;
    let (mut color, metallic, roughness) = material_factors(&parameter.value);
    let heading = ParameterHeading {
        name: &parameter.name,
        kind: parameter.kind,
        text: &parameter.text,
        modified: overridden,
        overridden,
        default_text: is_mesh.then(|| mesh_name(&parameter.default_value).to_owned()),
    };
    let mut picked = PageEdit::default();
    heading.build(ui, actions, |ui| {
        if !is_mesh {
            picked = PageColor::new(&format!("{name}:picker"), &mut color, &[0.0; 4], &[1.0; 4]).show(ui, fields);
        }
    });
    if is_mesh {
        mesh_controls(ui, parameter, &name, message, actions);
        return;
    }

    ui.class("field-label").text("Base color · linear RGBA");
    let channels = PageComponents::rgba(&format!("{name}:color"), &mut color)
        .bounds(&[0.0; 4], &[1.0; 4])
        .step(0.01)
        .without_sliders()
        .show(ui, fields);
    let edit = picked.merge(channels);
    if edit.changed || edit.committed() {
        publish(parameter, with_material_color(&parameter.value, color), edit.committed(), actions);
    }
    for (factor, label, mut value) in [("metallic", "Metallic", metallic), ("roughness", "Roughness", roughness)] {
        let edit = PageNumber::new(&format!("{name}:{factor}"), &mut value)
            .range(0.0, 1.0)
            .step(0.01)
            .label(label)
            .show(ui, fields);
        if edit.changed || edit.committed() {
            publish(parameter, with_material_factor(&parameter.value, factor, value), edit.committed(), actions);
        }
    }
}

/// Apply a validated material edit to the displayed value and publish it as an override.
fn publish(
    parameter: &mut ResourceParameter,
    edited: Result<joy_engine::serde_json::Value, String>,
    commit: bool,
    actions: &mut Vec<ParameterAction>,
) {
    if let Ok(value) = edited {
        parameter.value = value.clone();
        actions.push(ParameterAction::Set {
            name: parameter.name.clone(),
            value,
            commit,
        });
    }
}

/// The mesh source menu, GLB import, and status line.
fn mesh_controls(
    ui: &mut PageUi<'_>,
    parameter: &mut ResourceParameter,
    name: &str,
    message: Option<&str>,
    actions: &mut Vec<ParameterAction>,
) {
    let presets = [MeshPreset::Box, MeshPreset::Sphere];
    let (_, chosen) = ui.class("field-row").id("source").element("div", |ui| {
        ui.class("field-label").text("Mesh source");
        let current = [(CURRENT_MESH, mesh_name(&parameter.value))];
        page::choice(
            ui,
            name,
            CURRENT_MESH,
            current.into_iter().chain(presets.map(|preset| (preset.label(), preset.label()))),
        )
    });
    if let Some(preset) = presets.into_iter().find(|preset| chosen == Some(preset.label())) {
        let value = preset.value();
        parameter.value = value.clone();
        actions.push(ParameterAction::SetMesh {
            name: parameter.name.clone(),
            value,
        });
    }
    let import = Action::new(&format!("{name}:import"), "Import GLB geometry")
        .tip(&format!("{} GLB geometry", parameter.name))
        .clicked(ui);
    if import {
        actions.push(ParameterAction::ImportMesh(parameter.name.clone()));
    }
    let status = message.map_or_else(|| mesh_summary(&parameter.value), str::to_owned);
    guidance(ui, &status);
}
