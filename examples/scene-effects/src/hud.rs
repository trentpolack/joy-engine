// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The lab's interface: the CONFIG, editor, and capabilities sections beside the room (or stacked beneath it), and the
//! title and statistics over it.
//!
//! The page itself is authored in `assets/ui/hud.html` and `hud.css`; this module publishes the values it reads and
//! returns the requested changes instead of mutating the lab.

use joy_engine::development::{
    EffectPreset,
    EffectQuality,
    SCENE_EFFECTS,
    SceneEffectsControls,
};
use joy_engine::game_ui::{
    AuthoredPage,
    DragSpec,
    GamePage,
    GamePageError,
    PageAction,
    PageValue,
};

use super::config::{
    EFFECT_NOTES,
    STEP_SECONDS,
};

/// The interface page. It links its style sheet by name.
const PAGE_PATH: &str = "assets/ui/hud.html";
/// The page's region that holds the clock's control.
const TIME: &str = "time";
/// The name the page's markup uses for bloom, which the scene effects don't list.
const BLOOM: &str = "bloom";

/// Names of the settings the page edits, and of its sections' open states.
mod value {
    pub const PRESET: &str = "preset";
    pub const QUALITY: &str = "quality";
    pub const OBJECT_MOTION: &str = "object_motion";
    pub const CAMERA_MOTION: &str = "camera_motion";
    pub const PAUSED: &str = "paused";
    /// Every section, and whether it starts open.
    pub const SECTIONS: [(&str, bool); 3] =
        [("config_open", true), ("editor_open", false), ("capabilities_open", false)];
}

/// A user request from the controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LabCommand {
    Preset(EffectPreset),
    Quality(EffectQuality),
    Effect(&'static str, bool),
    Bloom(bool),
    ObjectMotion(bool),
    CameraMotion(bool),
    Paused(bool),
    Time(f64),
    Step,
    CameraCut,
    ReplaceScene,
    ResetHistory,
}

/// Everything the page shows, borrowed from the lab for one frame.
pub struct HudView<'a> {
    pub controls: &'a SceneEffectsControls,
    pub object_motion: bool,
    pub camera_motion: bool,
    pub paused: bool,
    pub time_seconds: f64,
    pub stats: &'a str,
    pub capabilities: &'a str,
}

/// Owns the interface page.
pub struct Hud {
    page: AuthoredPage,
    /// The clock time set since the last [`take_commands`](Self::take_commands).
    edited_time: Option<f64>,
}

impl Hud {
    /// Open the page with CONFIG open. It shows nothing until the first [`publish`](Self::publish).
    pub fn new() -> Result<Self, GamePageError> {
        let assets = joy_engine::game_assets![in "examples/scene-effects": "assets/ui/hud.html", "assets/ui/hud.css"];
        let mut page = AuthoredPage::open(PAGE_PATH, assets)?;
        for (section, open) in value::SECTIONS {
            page.set(section, open);
        }
        page.set("presets", PageValue::list(EffectPreset::ALL.map(|(_, label)| label)));
        page.set("qualities", PageValue::list(EffectQuality::ALL.map(EffectQuality::label)));
        Ok(Self {
            page,
            edited_time: None,
        })
    }

    /// The page, for the shell to draw and for tests to press.
    pub fn page_mut(&mut self) -> &mut GamePage {
        &mut self.page
    }

    /// Advance the reload clock by `elapsed_seconds` and show edits to the page's files (native development builds only).
    pub fn poll_reload(&mut self, elapsed_seconds: f64) {
        self.page.poll_reload(elapsed_seconds);
    }

    /// What the player asked for since the last call. `controls` says which effects are on, to toggle them.
    pub fn take_commands(&mut self, controls: &SceneEffectsControls) -> Vec<LabCommand> {
        let time = self.edited_time.take().map(LabCommand::Time);
        let edits = self.page.take_edits();
        let edited = edits.iter().filter_map(|(name, edited)| edit(name, edited));
        let mut commands: Vec<LabCommand> = time.into_iter().chain(edited).collect();
        for action in self.page.take_actions() {
            if action.name == "toggle" {
                self.toggle_section(&action);
            } else {
                commands.extend(command(&action, controls));
            }
        }
        commands
    }

    /// Open or close the section an action names.
    fn toggle_section(&mut self, action: &PageAction) {
        let named = action.arguments.first().and_then(PageValue::text);
        if let Some((section, _)) = value::SECTIONS.iter().find(|(section, _)| named == Some(*section)) {
            let open = self.page.value(section).is_some_and(PageValue::is_on);
            self.page.set(section, !open);
        }
    }

    /// Publish this frame's values. `dock` is the height the development dock covers, in logical pixels.
    pub fn publish(&mut self, view: &HudView<'_>, dock: f32) {
        let controls = view.controls;
        let (status, failed) = controls.status();
        let page = &mut self.page;
        page.set("dock", dock);
        page.set("stats", view.stats);
        page.set("capabilities", view.capabilities);
        page.set("effects_status", status);
        page.set("effects_failed", failed);
        page.set(value::PRESET, controls.preset().label());
        page.set(value::QUALITY, controls.quality().label());
        page.set("effects", PageValue::list(effects(controls)));
        page.set(value::OBJECT_MOTION, view.object_motion);
        page.set(value::CAMERA_MOTION, view.camera_motion);
        page.set(value::PAUSED, view.paused);

        let spec = DragSpec::default().range(0.0, f64::from(f32::MAX)).speed(STEP_SECONDS).decimals(4);
        let mut seconds = view.time_seconds as f32;
        if page.build(TIME, |ui| ui.drag("##time", &mut seconds, spec).changed()) == Some(true) {
            self.edited_time = Some(f64::from(seconds));
        }
    }
}

/// Every effect with its note and whether it is on, bloom last.
fn effects(controls: &SceneEffectsControls) -> Vec<PageValue> {
    let scene = SCENE_EFFECTS.iter().map(|(name, label)| (*name, *label, controls.is_enabled(name)));
    let all = scene.chain([(BLOOM, "HDR bloom", controls.bloom())]);
    let records = all.zip(EFFECT_NOTES).map(|((name, label, on), note)| {
        PageValue::record([("name", name.into()), ("label", label.into()), ("note", note.into()), ("on", on.into())])
    });
    records.collect()
}

/// The change a field edited by the player stands for.
fn edit(name: &str, edited: &PageValue) -> Option<LabCommand> {
    match name {
        value::PRESET => {
            let chosen = edited.text()?;
            EffectPreset::ALL
                .into_iter()
                .find(|(_, label)| *label == chosen)
                .map(|(preset, _)| LabCommand::Preset(preset))
        }
        value::QUALITY => {
            let chosen = edited.text()?;
            EffectQuality::ALL.into_iter().find(|quality| quality.label() == chosen).map(LabCommand::Quality)
        }
        value::OBJECT_MOTION => Some(LabCommand::ObjectMotion(edited.is_on())),
        value::CAMERA_MOTION => Some(LabCommand::CameraMotion(edited.is_on())),
        value::PAUSED => Some(LabCommand::Paused(edited.is_on())),
        _ => None,
    }
}

/// The change an action in the page's markup stands for.
fn command(action: &PageAction, controls: &SceneEffectsControls) -> Option<LabCommand> {
    match action.name.as_str() {
        "effect" => match action.arguments.first().and_then(PageValue::text)? {
            BLOOM => Some(LabCommand::Bloom(!controls.bloom())),
            chosen => {
                let (name, _) = SCENE_EFFECTS.iter().find(|(name, _)| *name == chosen)?;
                Some(LabCommand::Effect(name, !controls.is_enabled(name)))
            }
        },
        "baseline" => Some(LabCommand::Preset(EffectPreset::Off)),
        "combined" => Some(LabCommand::Preset(EffectPreset::Combined)),
        "step" => Some(LabCommand::Step),
        "cut" => Some(LabCommand::CameraCut),
        "replace" => Some(LabCommand::ReplaceScene),
        "reset_history" => Some(LabCommand::ResetHistory),
        _ => None,
    }
}
