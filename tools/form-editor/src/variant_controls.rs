// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The Variants inspector (UI module): up to 16 named takes of explicit parameter
//! overrides (meshes and materials included). Apply replaces current overrides; the script and the document material
//! palette stay shared by every take, and script defaults stay live for parameters a take leaves out.

use joy_engine::development::page::{
    self,
    Action,
    PageUi,
    TextField,
    Tone,
};

use crate::document::ParameterVariant;
use crate::page_controls::{
    choice_with_tip,
    guidance,
    limit_length,
};

/// Longest variant name, in characters.
const NAME_LIMIT: usize = 64;

/// The name field's control name.
const NAME_CONTROL: &str = "variant-name";

/// What the author did in the Variants inspector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VariantAction {
    /// Save current overrides under a new name.
    Save(String),
    /// Apply the take at an index.
    Apply(usize),
    /// Rename the take at an index.
    Rename(usize, String),
    /// Delete the take at an index.
    Delete(usize),
}

/// The typed name, the selected take, and the status line.
#[derive(Clone, Debug, Default)]
pub struct VariantControls {
    /// NAME THIS TAKE.
    pub name: String,
    /// The selected take.
    pub selected: usize,
    /// Status of the last action.
    pub status: String,
}

impl VariantControls {
    /// Clear the name and status (a new document).
    pub fn reset(&mut self) {
        self.name.clear();
        self.status.clear();
        self.selected = 0;
    }

    /// Build the Variants tab and return the author's action.
    pub fn build(&mut self, ui: &mut PageUi<'_>, variants: &[ParameterVariant]) -> Option<VariantAction> {
        let mut action = None;
        guidance(
            ui,
            "Keep different takes on the same script. Variants store parameter overrides, including mesh and material \
             inputs; script defaults stay live.",
        );
        page::element(ui, "section", "stack", "new-variant", |ui| {
            page::caption(ui, "Name this take");
            TextField::live(NAME_CONTROL, &mut self.name, "Weathered, tall, winter…", ui);
            limit_length(ui, NAME_CONTROL, NAME_LIMIT);
            if Action::new("variant-save", "Save new variant +").clicked(ui) {
                action = Some(VariantAction::Save(self.name.clone()));
            }
        });

        self.selected = self.selected.min(variants.len().saturating_sub(1));
        let has_variants = !variants.is_empty();
        page::element(ui, "section", "stack", "saved-variants", |ui| {
            page::caption(ui, "Saved variants");
            let options: Vec<(String, String)> =
                variants.iter().enumerate().map(|(index, variant)| (index.to_string(), variant.name.clone())).collect();
            let current = if has_variants { self.selected.to_string() } else { "No variants saved yet".to_owned() };
            let chosen = choice_with_tip(ui, "variant-select", &current, &options, has_variants, None);
            if let Some(index) = chosen.and_then(|index| index.parse().ok()) {
                self.selected = index;
            }
            ui.class("form-button-row").element("div", |ui| {
                if Action::new("variant-apply", "Apply").enabled(has_variants).clicked(ui) {
                    action = Some(VariantAction::Apply(self.selected));
                }
                if Action::new("variant-rename", "Rename").enabled(has_variants).clicked(ui) {
                    action = Some(VariantAction::Rename(self.selected, self.name.clone()));
                }
                if Action::new("variant-delete", "Delete").tone(Tone::Danger).enabled(has_variants).clicked(ui) {
                    action = Some(VariantAction::Delete(self.selected));
                }
            });
        });
        if !self.status.is_empty() {
            page::label(ui, "form-message", "variant-status", &self.status);
        }
        guidance(
            ui,
            "Apply replaces current overrides. Rename uses the name above. Your script and global material palette are \
             shared by every variant. Save to keep them together.",
        );
        action
    }
}
