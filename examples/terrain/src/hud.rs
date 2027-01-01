// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The lab's interface: the title, the CONFIG, JOY-EDITOR, and SOURCE panels, and the help and statistics footer.
//!
//! The page itself is authored in `assets/ui/hud.html` and `hud.css`; this module publishes the values it reads and
//! returns the requested changes instead of mutating the lab.

use joy_engine::game_ui::{
    AuthoredPage,
    GamePage,
    GamePageError,
    PageAction,
    PageValue,
};
use joy_engine::terrain::TerrainDiagnostic;

use super::terrain_config::TERRAIN_CONFIG;

/// The interface page. It links its style sheet by name.
const PAGE_PATH: &str = "assets/ui/hud.html";

/// The MIT notice for the source height data, which ships inside the binary.
const SOURCE_LICENSE: &str = include_str!("../assets/dragon-pit/LICENSE-source.txt");
const SOURCE_URL: &str = "https://github.com/trentpolack/worldcreator/blob/main/dragon_pit_01/HeightMap.exr";

const HELP_TEXT: &str = "Left-drag orbits · scroll zooms · hold right-click to fly: WASD move, Q/E down/up · \
                         Cmd or Alt + scroll pans · G near ground · O overview · C crater · P props";
const EXTENT_NOTE: &str = "Demo extent 2048 × 2048; source height × 1000. Physical dimensions are unspecified.";

/// Names of the settings the page edits.
mod value {
    pub const TOLERANCE: &str = "tolerance";
    pub const DIAGNOSTIC: &str = "diagnostic";
    pub const DETAIL: &str = "detail";
    pub const PIN: &str = "pin";
    pub const TOUR: &str = "tour";
    /// The open panel's name; empty while all are closed.
    pub const OPEN: &str = "open";
}

/// Each visualization and the name the page's markup uses for it.
const DIAGNOSTICS: [(TerrainDiagnostic, &str); 3] = [
    (TerrainDiagnostic::Material, "material"),
    (TerrainDiagnostic::LodColors, "lod"),
    (TerrainDiagnostic::GridOverlay, "grid"),
];

/// A change requested from the interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HudCommand {
    /// Set the error tolerance in physical pixels.
    Tolerance(f32),
    /// Color the terrain another way.
    Diagnostic(TerrainDiagnostic),
    /// Turn synthesized detail on or off.
    Detail(bool),
    /// Turn the stable detail region on or off.
    Pin(bool),
    /// Start or stop the camera tour.
    Tour(bool),
    /// Move to the grazing view.
    Ground,
    /// Restore the overview.
    Overview,
    /// Blast a crater at the view's center.
    Crater,
    /// Drop props near the focus.
    Props,
}

/// The lab settings the page's controls show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HudSettings {
    /// Error tolerance in physical pixels.
    pub tolerance: f32,
    /// Terrain coloring.
    pub diagnostic: TerrainDiagnostic,
    /// Whether synthesized detail is on.
    pub detail: bool,
    /// Whether the stable detail region is on.
    pub pin: bool,
    /// Whether the camera tour runs.
    pub tour: bool,
}

/// Owns the interface page.
pub struct Hud {
    page: AuthoredPage,
}

impl Hud {
    /// Open the page with every panel closed. It shows nothing until the first [`publish`](Self::publish).
    pub fn new() -> Result<Self, GamePageError> {
        let assets = joy_engine::game_assets![in "examples/terrain": "assets/ui/hud.html", "assets/ui/hud.css"];
        let mut page = AuthoredPage::open(PAGE_PATH, assets)?;
        let (minimum, maximum, step) = TERRAIN_CONFIG.tolerance_range;
        let range = [("minimum", minimum.into()), ("maximum", maximum.into()), ("step", step.into())];
        page.set("tolerance_range", PageValue::record(range));
        page.set("source_url", SOURCE_URL);
        page.set("source_license", SOURCE_LICENSE);
        page.set("help", HELP_TEXT);
        page.set("extent", EXTENT_NOTE);
        page.set(value::OPEN, "");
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

    /// What the player asked for since the last call.
    pub fn take_commands(&mut self) -> Vec<HudCommand> {
        let edits = self.page.take_edits();
        let mut commands: Vec<HudCommand> = edits.iter().filter_map(|(name, edited)| edit(name, edited)).collect();
        for action in self.page.take_actions() {
            match action.name.as_str() {
                "toggle" => self.toggle_panel(&action),
                "ground" => commands.push(HudCommand::Ground),
                "overview" => commands.push(HudCommand::Overview),
                "crater" => commands.push(HudCommand::Crater),
                "props" => commands.push(HudCommand::Props),
                _ => {}
            }
        }
        commands
    }

    /// Open the panel an action names, or close it again.
    fn toggle_panel(&mut self, action: &PageAction) {
        let panel = action.arguments.first().and_then(PageValue::text).unwrap_or_default();
        let open = self.page.value(value::OPEN).and_then(PageValue::text) == Some(panel);
        self.page.set(value::OPEN, if open { "" } else { panel });
    }

    /// Publish this frame's values. `dock` is the height the development dock covers, in logical pixels.
    pub fn publish(&mut self, settings: HudSettings, stats: &str, dock: f32) {
        let page = &mut self.page;
        page.set("dock", dock);
        page.set("stats", stats);
        page.set(value::TOLERANCE, settings.tolerance);
        page.set(value::DIAGNOSTIC, diagnostic_name(settings.diagnostic));
        page.set(value::DETAIL, settings.detail);
        page.set(value::PIN, settings.pin);
        page.set(value::TOUR, settings.tour);
    }
}

/// The change a field edited by the player stands for.
fn edit(name: &str, edited: &PageValue) -> Option<HudCommand> {
    match name {
        value::TOLERANCE => edited.number().map(|tolerance| HudCommand::Tolerance(tolerance as f32)),
        value::DIAGNOSTIC => {
            let name = edited.text()?;
            DIAGNOSTICS.iter().find(|(_, known)| *known == name).map(|(choice, _)| HudCommand::Diagnostic(*choice))
        }
        value::DETAIL => Some(HudCommand::Detail(edited.is_on())),
        value::PIN => Some(HudCommand::Pin(edited.is_on())),
        value::TOUR => Some(HudCommand::Tour(edited.is_on())),
        _ => None,
    }
}

/// The name the page's markup uses for a visualization.
fn diagnostic_name(diagnostic: TerrainDiagnostic) -> &'static str {
    DIAGNOSTICS.iter().find(|(choice, _)| *choice == diagnostic).map_or("", |(_, name)| name)
}
