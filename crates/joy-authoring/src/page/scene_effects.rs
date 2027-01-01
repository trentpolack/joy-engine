// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The scene effects preview on the authoring page: a preset, a quality, and each effect, over the same
//! [`SceneEffectsControls`] the development tools use.

use joy_devtools::{
    EffectPreset,
    EffectQuality,
    SCENE_EFFECTS,
    SceneEffectsControls,
};
use joy_game_ui::PageUi;

use super::controls::{
    checkbox,
    choice,
    collapsible,
    label,
};

/// Build the collapsible controls. Their names start with `effects`.
pub fn scene_effects(ui: &mut PageUi<'_>, controls: &mut SceneEffectsControls) {
    let count = SCENE_EFFECTS.iter().filter(|(name, _)| controls.is_enabled(name)).count();
    let count = count + usize::from(controls.bloom());
    let summary = if count > 0 { format!("Effects · {count} requested") } else { "Effects · off".to_owned() };
    collapsible(ui, "effects", &format!("{summary}##effects"), false, |ui| {
        let (status, failed) = controls.status();
        label(ui, if failed { "error-text" } else { "hint" }, "effects-status", status);
        if !controls.is_ready() {
            return;
        }

        let preset = controls.preset().label();
        let presets = EffectPreset::ALL.map(|(_, label)| (label, label));
        let chosen = labeled(ui, "Preset", |ui| choice(ui, "effects-preset", preset, presets));
        if let Some((preset, _)) =
            chosen.and_then(|chosen| EffectPreset::ALL.into_iter().find(|(_, label)| *label == chosen))
        {
            controls.select_preset(preset);
        }

        let quality = controls.quality().label();
        let qualities = EffectQuality::ALL.map(|quality| (quality.label(), quality.label()));
        let chosen = labeled(ui, "Quality", |ui| choice(ui, "effects-quality", quality, qualities));
        if let Some(quality) =
            chosen.and_then(|chosen| EffectQuality::ALL.into_iter().find(|quality| quality.label() == chosen))
        {
            controls.select_quality(quality);
        }

        for (name, text) in SCENE_EFFECTS {
            let mut enabled = controls.is_enabled(name);
            if checkbox(ui, &format!("effects:{name}"), text, &mut enabled) {
                controls.toggle(name, enabled);
            }
        }
        let mut bloom = controls.bloom();
        if checkbox(ui, "effects:bloom", "HDR bloom", &mut bloom) {
            controls.toggle_bloom(bloom);
        }
    });
}

/// A row with `text` before its control.
fn labeled<Output>(ui: &mut PageUi<'_>, text: &str, control: impl FnOnce(&mut PageUi<'_>) -> Output) -> Output {
    let (_, output) = ui.class("field-row").id(text).element("div", |ui| {
        ui.class("field-label").text(text);
        control(ui)
    });
    output
}
