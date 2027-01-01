// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The Lighting inspector (UI module): direct light direction, linear
//! color, and intensity, studio environment intensity and rotation, shadow casting, and shadow quality. These settings
//! only redraw the preview; they never change a document, a save, or an export.

use joy_engine::development::page::{
    self,
    Action,
    PageColor,
    PageComponents,
    PageFields,
    PageNumber,
    PageUi,
};
use joy_engine::rendering::ShadowQuality;

use crate::page_controls::{
    choice_with_tip,
    guidance,
};
use crate::rendering::preview_lighting::{
    DEFAULT_PREVIEW_LIGHTING,
    PREVIEW_LIGHTING_FIELDS,
    PreviewLightingSettings,
    quality_name,
};

/// The validation message of the last rejected change.
#[derive(Clone, Debug, Default)]
pub struct PreviewLightingControls {
    /// Error from the last rejected setting.
    pub message: String,
}

impl PreviewLightingControls {
    /// Build the Lighting tab; returns new settings when the author changed one (already validated).
    pub fn build(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        current: PreviewLightingSettings,
    ) -> Option<PreviewLightingSettings> {
        page::caption(ui, "Preview lighting");
        guidance(
            ui,
            "Studio reflections and light settings affect this preview only. Exports retain authored materials.",
        );
        let mut next = current;
        let [direction_x, direction_y, direction_z, red, green, blue, scalar_fields @ ..] = PREVIEW_LIGHTING_FIELDS;

        // Directions and colors use the same grouped components as vector and color parameters.
        let axes = [direction_x, direction_y, direction_z];
        let mut direction = axes.map(|field| current.get(field.key));
        setting(ui, "Light direction", |ui| {
            PageComponents::xyz("light-direction", &mut direction)
                .bounds(&axes.map(|field| field.minimum), &axes.map(|field| field.maximum))
                .step(direction_x.step)
                .show(ui, fields);
        });
        for (field, value) in axes.into_iter().zip(direction) {
            next = next.with(field.key, value);
        }

        let channels = [red, green, blue];
        let mut color = channels.map(|field| current.get(field.key));
        let minimums = channels.map(|field| field.minimum);
        let maximums = channels.map(|field| field.maximum);
        ui.class("form-setting").id("light-color").element("section", |ui| {
            ui.class("form-parameter-heading").element("header", |ui| {
                ui.class("form-parameter-title").text("Light color");
                PageColor::new("light-color:picker", &mut color, &minimums, &maximums).show(ui, fields);
            });
            PageComponents::new("light-color", &mut color, &["R", "G", "B"])
                .bounds(&minimums, &maximums)
                .step(red.step)
                .show(ui, fields);
        });
        for (field, value) in channels.into_iter().zip(color) {
            next = next.with(field.key, value);
        }

        for field in scalar_fields {
            let mut value = current.get(field.key);
            setting(ui, field.title, |ui| {
                PageNumber::new(&format!("lighting:{}", field.title), &mut value)
                    .range(field.minimum, field.maximum)
                    .step(field.step)
                    .show(ui, fields);
            });
            next = next.with(field.key, value);
        }

        setting(ui, "Shadows", |ui| {
            page::checkbox(ui, "cast-shadows", "Cast shadows", &mut next.casts_shadow);
            ui.class("field-row").element("div", |ui| {
                ui.class("field-label").text("Shadow quality");
                let qualities = [ShadowQuality::Low, ShadowQuality::Balanced, ShadowQuality::Cinematic];
                let options =
                    qualities.map(|quality| (quality_name(quality).to_owned(), quality_name(quality).to_owned()));
                let current = quality_name(next.quality);
                let chosen = choice_with_tip(ui, "shadow-quality", current, &options, true, Some("Shadow quality"));
                if let Some(quality) = qualities.into_iter().find(|quality| chosen == Some(quality_name(*quality))) {
                    next.quality = quality;
                }
            });
        });
        if Action::new("reset-lighting", "Reset preview lighting").clicked(ui) {
            next = DEFAULT_PREVIEW_LIGHTING;
            fields.clear();
        }
        if !self.message.is_empty() {
            page::error(ui, "lighting-error", &self.message);
        }
        if next == current {
            return None;
        }
        match next.validate() {
            Ok(()) => {
                self.message.clear();
                Some(next)
            }
            Err(error) => {
                self.message = error;
                None
            }
        }
    }
}

/// One setting under its title, separated from the next like a parameter.
fn setting(ui: &mut PageUi<'_>, title: &str, build: impl FnOnce(&mut PageUi<'_>)) {
    ui.class("form-setting").id(title).element("section", |ui| {
        ui.class("form-parameter-title").text(title);
        build(ui);
    });
}
