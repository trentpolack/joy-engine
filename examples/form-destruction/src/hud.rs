// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The demo's HUD: title and view buttons, the brief with tool, seed, backend, chunk, failing, and debris readouts, the
//! integrity, support, or stress legend with the last chunk's resistance and load, the CONFIG panel, the notice line,
//! and the footer with the STRIKE and CHARGE tools and RESET.
//!
//! The page itself is authored in `assets/ui/hud.html` and `hud.css`; this module publishes the values it reads and
//! returns the requested changes instead of mutating the demo. Information panels let the pointer through, so clicks
//! reach the structure behind them.

use joy_engine::game_ui::{
    AuthoredPage,
    GamePage,
    GamePageError,
    PageAction,
    PageValue,
};

use super::config::destruction_config::{
    StructureView,
    Tool,
};

/// Configurable ranges and steps (minimum, maximum, step), starting with the impact radius.
pub const RADIUS_RANGE: (f64, f64, f64) = (0.6, 2.0, 0.05);
/// Damage-per-impact range and step.
pub const DAMAGE_RANGE: (f64, f64, f64) = (0.5, 3.0, 0.5);

/// The interface page. It links its style sheet by name.
const PAGE_PATH: &str = "assets/ui/hud.html";

/// Names of the settings the page edits.
mod value {
    pub const RADIUS: &str = "radius";
    pub const DAMAGE: &str = "damage";
    pub const IMPACT_DEBUG: &str = "impact_debug";
}

/// Everything the HUD shows, refreshed by the demo after changes and every few frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudState {
    /// Graphics backend label.
    pub backend: String,
    /// Structure seed.
    pub seed: i64,
    /// Active chunk readout.
    pub chunks: String,
    /// Overloaded chunk readout.
    pub failing: String,
    /// Current tool.
    pub tool: Tool,
    /// Retained debris readout.
    pub debris: String,
    /// Hits to break intact masonry and frame chunks at the current damage.
    pub baseline: String,
    /// The last chunk's support path.
    pub support: String,
    /// The last chunk's load over capacity, or the stress rule before any impact.
    pub stress: String,
    /// The last chunk's remaining and maximum resistance.
    pub meter: (f32, f32),
    /// The last chunk's resistance summary.
    pub target: String,
    /// The latest action's outcome.
    pub notice: String,
}

/// A HUD control's requested change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HudCommand {
    /// Show a view's colors, or the material again when it already shows.
    ToggleView(StructureView),
    /// Switch what a click does.
    SelectTool(Tool),
    /// Open or close CONFIG.
    ToggleConfig,
    /// Set the impact radius in meters.
    Radius(f64),
    /// Set the damage per impact.
    Damage(f64),
    /// Show or hide impact markers.
    ImpactDebug(bool),
    /// Restore the structure and clear debris.
    Reset,
}

/// The demo settings the HUD's controls edit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HudSettings {
    /// Current structure view.
    pub view: StructureView,
    /// Current tool.
    pub tool: Tool,
    /// Whether CONFIG is open.
    pub config_open: bool,
    /// Impact radius in meters.
    pub damage_radius: f64,
    /// Damage per impact.
    pub damage_per_hit: f64,
    /// Whether impact markers draw.
    pub impact_debug: bool,
}

/// Owns the interface page.
pub struct Hud {
    page: AuthoredPage,
}

impl Hud {
    /// Open the page. It shows nothing until the first [`publish`](Self::publish).
    pub fn new() -> Result<Self, GamePageError> {
        let assets =
            joy_engine::game_assets![in "examples/form-destruction": "assets/ui/hud.html", "assets/ui/hud.css"];
        let mut page = AuthoredPage::open(PAGE_PATH, assets)?;
        page.set("radius_range", range(RADIUS_RANGE));
        page.set("damage_range", range(DAMAGE_RANGE));
        Ok(Self {
            page,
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

    /// What the player asked for since the last call, oldest first.
    pub fn take_commands(&mut self) -> Vec<HudCommand> {
        let edits = self.page.take_edits();
        let edited = edits.into_iter().filter_map(|(name, value)| match name.as_str() {
            value::RADIUS => value.number().map(HudCommand::Radius),
            value::DAMAGE => value.number().map(HudCommand::Damage),
            value::IMPACT_DEBUG => Some(HudCommand::ImpactDebug(value.is_on())),
            _ => None,
        });
        let actions = self.page.take_actions();
        edited.chain(actions.iter().filter_map(command)).collect()
    }

    /// Publish this frame's values. `dock` is the height the development dock covers, in logical pixels.
    pub fn publish(&mut self, state: &HudState, settings: HudSettings, dock: f32) {
        let page = &mut self.page;
        page.set("dock", dock);
        page.set("view", view_name(settings.view));
        page.set("tool", tool_name(settings.tool));
        page.set("config_open", settings.config_open);
        page.set(value::RADIUS, settings.damage_radius);
        page.set("radius_text", format!("{:.2} m", settings.damage_radius));
        page.set(value::DAMAGE, settings.damage_per_hit);
        page.set("damage_text", format!("{:.1}", settings.damage_per_hit));
        page.set(value::IMPACT_DEBUG, settings.impact_debug);

        page.set("seed", state.seed.to_string());
        for (name, text) in [
            ("backend", &state.backend),
            ("chunks", &state.chunks),
            ("failing", &state.failing),
            ("debris", &state.debris),
            ("baseline", &state.baseline),
            ("support", &state.support),
            ("stress", &state.stress),
            ("target", &state.target),
            ("notice", &state.notice),
        ] {
            page.set(name, text.as_str());
        }
        let (remaining, maximum) = state.meter;
        let resistance = if maximum > 0.0 { (remaining / maximum).clamp(0.0, 1.0) } else { 0.0 };
        page.set("resistance", resistance * 100.0);

        let (title, labels): (&str, &[&str]) = match settings.view {
            StructureView::Support => ("SUPPORT / GROUND CONNECTION", &["ANCHORED", "VERTICAL", "BRACED"]),
            StructureView::Stress => ("STRESS / LOAD OVER CAPACITY", &["STABLE", "STRAINED", "FAILING"]),
            _ => ("INTEGRITY / IMPACT RESISTANCE", &["CRITICAL", "WEAK", "SOLID", "FRAME"]),
        };
        page.set("view_title", title);
        page.set("view_labels", PageValue::list(labels.iter().copied()));
    }
}

/// The change an action in the page's markup stands for.
fn command(action: &PageAction) -> Option<HudCommand> {
    let choice = action.arguments.first().and_then(PageValue::text);
    match (action.name.as_str(), choice) {
        ("view", Some(name)) => {
            let views = [StructureView::Integrity, StructureView::Support, StructureView::Stress];
            views.into_iter().find(|view| view_name(*view) == name).map(HudCommand::ToggleView)
        }
        ("tool", Some(name)) => {
            [Tool::Strike, Tool::Charge].into_iter().find(|tool| tool_name(*tool) == name).map(HudCommand::SelectTool)
        }
        ("config", _) => Some(HudCommand::ToggleConfig),
        ("reset", _) => Some(HudCommand::Reset),
        _ => None,
    }
}

/// The name the page's markup uses for a view.
fn view_name(view: StructureView) -> &'static str {
    match view {
        StructureView::Material => "material",
        StructureView::Integrity => "integrity",
        StructureView::Support => "support",
        StructureView::Stress => "stress",
    }
}

/// The name the page's markup uses for a tool.
fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Strike => "strike",
        Tool::Charge => "charge",
    }
}

fn range((minimum, maximum, step): (f64, f64, f64)) -> PageValue {
    PageValue::record([("minimum", minimum.into()), ("maximum", maximum.into()), ("step", step.into())])
}
