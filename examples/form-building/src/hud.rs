// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The example's sidebar: the preset, the program's numeric parameters, saving and baking, and statistics.
//!
//! The page itself is authored in `assets/ui/hud.html` and `hud.css`; this module publishes the values it reads, builds
//! a control for each parameter the FORM program declares, and returns the requested changes instead of mutating the
//! example.

use joy_engine::game_ui::{
    AuthoredPage,
    DragSpec,
    GamePage,
    GamePageError,
    PageUi,
    PageValue,
};

/// The interface page. It links its style sheet by name.
const PAGE_PATH: &str = "assets/ui/hud.html";
/// The page's region that holds the parameters' controls.
const PARAMETERS: &str = "parameters";

/// Names of the settings the page edits.
mod value {
    pub const PRESET: &str = "preset";
}

/// Sidebar width in logical pixels (as `hud.css` draws it), and on viewports at most [`NARROW_VIEWPORT`] wide.
const SIDEBAR_WIDTH: f32 = 330.0;
const SIDEBAR_WIDTH_NARROW: f32 = 260.0;
const NARROW_VIEWPORT: f32 = 760.0;

/// Digits a parameter's control shows after the point unless it steps by whole numbers, the scale that
/// rounds to them, and the smallest change dragging makes per pixel.
const PARAMETER_DECIMALS: u8 = 2;
const PARAMETER_ROUNDING: f64 = 100.0;
const MINIMUM_DRAG_SPEED: f64 = 0.01;

/// One numeric FORM parameter exposed as a control, with its declared bounds.
#[derive(Clone, Debug, PartialEq)]
pub struct NumericParameter {
    /// The name the program declares.
    pub name: String,
    /// The current value.
    pub value: f64,
    /// Smallest accepted value.
    pub minimum: f64,
    /// Largest accepted value.
    pub maximum: f64,
    /// Declared step; zero without one.
    pub step: f64,
}

/// A user request from the sidebar.
#[derive(Clone, Debug, PartialEq)]
pub enum BuildingCommand {
    /// Switch to a preset.
    Preset(String),
    /// Set one parameter.
    Parameter(String, f64),
    /// Fit the camera to the building.
    Frame,
    /// Save the editable recipe.
    SaveRecipe,
    /// Save the baked mesh.
    Bake,
}

/// Everything the sidebar shows, borrowed from the example for one frame.
pub struct HudView<'a> {
    /// Whether the FORM program can be edited (rather than showing a baked record).
    pub editable: bool,
    /// Preset names in order, and the chosen one.
    pub presets: Vec<&'a str>,
    pub preset: &'a str,
    pub parameters: &'a [NumericParameter],
    pub notice: &'a str,
    pub failure: &'a str,
    pub stats: String,
}

/// Owns the interface page.
pub struct Hud {
    page: AuthoredPage,
    /// Parameters edited since the last [`take_commands`](Self::take_commands).
    edited: Vec<BuildingCommand>,
}

impl Hud {
    /// Open the page. It shows nothing until the first [`publish`](Self::publish).
    pub fn new() -> Result<Self, GamePageError> {
        let assets = joy_engine::game_assets![in "examples/form-building": "assets/ui/hud.html", "assets/ui/hud.css"];
        Ok(Self {
            page: AuthoredPage::open(PAGE_PATH, assets)?,
            edited: Vec::new(),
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

    /// What the player asked for since the last call.
    pub fn take_commands(&mut self) -> Vec<BuildingCommand> {
        let mut commands = std::mem::take(&mut self.edited);
        for (name, edited) in self.page.take_edits() {
            if let (value::PRESET, Some(preset)) = (name.as_str(), edited.text()) {
                commands.push(BuildingCommand::Preset(preset.to_owned()));
            }
        }
        for action in self.page.take_actions() {
            match action.name.as_str() {
                "frame" => commands.push(BuildingCommand::Frame),
                "save_recipe" => commands.push(BuildingCommand::SaveRecipe),
                "bake" => commands.push(BuildingCommand::Bake),
                _ => {}
            }
        }
        commands
    }

    /// Publish this frame's values. `dock` is the height the development dock covers, in logical pixels.
    pub fn publish(&mut self, view: HudView<'_>, dock: f32) {
        let page = &mut self.page;
        page.set("dock", dock);
        page.set("editable", view.editable);
        page.set("presets", PageValue::list(view.presets));
        page.set(value::PRESET, view.preset);
        page.set("notice", view.notice);
        page.set("failure", view.failure);
        page.set("stats", view.stats);
        let edited = page.build(PARAMETERS, |ui| {
            view.parameters.iter().filter_map(|parameter| parameter_row(ui, parameter)).collect::<Vec<_>>()
        });
        self.edited.extend(edited.into_iter().flatten());
    }
}

/// Build one parameter's row; returns the change the player made to it.
fn parameter_row(ui: &mut PageUi<'_>, parameter: &NumericParameter) -> Option<BuildingCommand> {
    let speed = parameter.step.max(MINIMUM_DRAG_SPEED);
    let whole_steps = (parameter.step > 0.0) && (parameter.step.fract() == 0.0);
    let decimals = if whole_steps { 0 } else { PARAMETER_DECIMALS };
    let spec = DragSpec::default().range(parameter.minimum, parameter.maximum).speed(speed).decimals(decimals);
    let mut value = parameter.value as f32;
    let (_, changed) = ui.class("row").id(&parameter.name).element("div", |ui| {
        ui.element("span", |ui| ui.text(parameter.name.replace('_', " ")));
        ui.drag(&format!("##{}", parameter.name), &mut value, spec).changed()
    });
    changed.then(|| BuildingCommand::Parameter(parameter.name.clone(), round_decimals(value)))
}

/// The value as its control shows it, without the digits single precision adds.
fn round_decimals(value: f32) -> f64 {
    (f64::from(value) * PARAMETER_ROUNDING).round() / PARAMETER_ROUNDING
}

/// Sidebar width for a viewport width in logical pixels.
pub fn sidebar_width(viewport_width: f32) -> f32 {
    if viewport_width <= NARROW_VIEWPORT { SIDEBAR_WIDTH_NARROW } else { SIDEBAR_WIDTH }
}
