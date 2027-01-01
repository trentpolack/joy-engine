// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The example's sidebar: what the two bins compare, live pile and contact diagnostics per bin, the colliders' build
//! costs, the benchmark result, and DROP MORE, PAUSE, and RESET.
//!
//! The page itself is authored in `assets/ui/hud.html` and `hud.css`; this module publishes the values it reads and
//! returns the requested changes instead of mutating the demo.

use joy_engine::core::LinearColor;
use joy_engine::game_ui::{
    AuthoredPage,
    GamePage,
    GamePageError,
    PageValue,
};

use super::config::sdf_collisions_config::PRESENTATION;
use super::pile_arena::ArenaSnapshot;
use super::prop_library::Prop;

/// The interface page. It links its style sheet by name.
const PAGE_PATH: &str = "assets/ui/hud.html";
/// Takes the keyboard focus back from a pressed button, so Space keeps dropping props.
const STAGE: &str = "stage";

/// Sidebar width in logical pixels (as `hud.css` draws it), and on viewports at most [`NARROW_VIEWPORT`] wide.
pub const SIDEBAR_WIDTH: f32 = 330.0;
const SIDEBAR_WIDTH_NARROW: f32 = 260.0;
const NARROW_VIEWPORT: f32 = 760.0;

/// Fields smaller than this are analytical: they store dimensions, not a grid.
const ANALYTICAL_FIELD_BYTES: usize = 4096;

/// A change requested from the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudCommand {
    /// Grow both piles by a burst of props.
    DropMore,
    /// Pause or resume both simulations.
    TogglePause,
    /// Empty both bins and start the drop sequence again.
    Reset,
}

/// Everything the sidebar shows, borrowed from the demo for one frame.
pub struct HudView<'a> {
    pub sdf: &'a ArenaSnapshot,
    pub boxes: &'a ArenaSnapshot,
    pub props: &'a [Prop],
    pub field_bytes: usize,
    pub paused: bool,
    pub backend: &'a str,
    pub render_milliseconds: f64,
    pub benchmark: Option<&'a str>,
}

/// Sidebar width for a viewport width in logical pixels.
pub fn sidebar_width(viewport_width: f32) -> f32 {
    if viewport_width <= NARROW_VIEWPORT { SIDEBAR_WIDTH_NARROW } else { SIDEBAR_WIDTH }
}

/// Owns the interface page.
pub struct Hud {
    page: AuthoredPage,
}

impl Hud {
    /// Open the page. It shows nothing until the first [`publish`](Self::publish).
    pub fn new() -> Result<Self, GamePageError> {
        let assets = joy_engine::game_assets![in "examples/sdf-collisions": "assets/ui/hud.html", "assets/ui/hud.css"];
        Ok(Self {
            page: AuthoredPage::open(PAGE_PATH, assets)?,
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
        let actions = self.page.take_actions();
        if !actions.is_empty() {
            self.page.focus(STAGE);
        }
        let commands = actions.iter().filter_map(|action| match action.name.as_str() {
            "drop_more" => Some(HudCommand::DropMore),
            "pause" => Some(HudCommand::TogglePause),
            "reset" => Some(HudCommand::Reset),
            _ => None,
        });
        commands.collect()
    }

    /// Publish this frame's values. `dock` is the height the development dock covers, in logical pixels.
    pub fn publish(&mut self, view: &HudView<'_>, dock: f32) {
        let statistics = view.sdf.statistics;
        let contacts = format!("{} pairs · {} contacts", statistics.pairs, statistics.contacts);
        let queries =
            format!("{} iterations · {} distance queries", statistics.iterations, statistics.distance_queries);
        let bins = [
            bin("SDF COLLIDERS", PRESENTATION.sdf_tint, view.sdf, &contacts, &queries),
            bin("BOUNDING-BOX COLLIDERS", PRESENTATION.box_tint, view.boxes, "", ""),
        ];

        let page = &mut self.page;
        page.set("dock", dock);
        page.set("bins", PageValue::list(bins));
        page.set("wall_tint", css_color(PRESENTATION.wall_tint));
        page.set("field_megabytes", format!("{:.1}", megabytes(view.field_bytes)));
        page.set("props", PageValue::list(view.props.iter().map(prop)));
        page.set("paused", view.paused);
        page.set("backend", view.backend);
        page.set("render_milliseconds", format!("{:.2}", view.render_milliseconds));
        page.set("benchmark", view.benchmark.unwrap_or_default());
    }
}

/// Pile size, escapes, and physics time for one bin, with its collision statistics when it has any.
fn bin(title: &str, tint: LinearColor, snapshot: &ArenaSnapshot, contacts: &str, queries: &str) -> PageValue {
    PageValue::record([
        ("title", title.into()),
        ("tint", css_color(tint).into()),
        ("bodies", snapshot.bodies.into()),
        ("target", snapshot.target.into()),
        ("mean", format!("{:.2}", snapshot.mean_step_milliseconds).into()),
        ("worst", format!("{:.2}", snapshot.worst_step_milliseconds).into()),
        ("escaped", snapshot.escaped.into()),
        ("contacts", contacts.into()),
        ("queries", queries.into()),
    ])
}

/// One prop's collider: its field, build time, and seeds.
fn prop(prop: &Prop) -> PageValue {
    let field = if prop.field_bytes >= ANALYTICAL_FIELD_BYTES {
        format!("{} triangles · {:.1} MB grid", prop.triangles, megabytes(prop.field_bytes))
    } else {
        "analytical torus".to_owned()
    };
    let detail = format!("{field} · {:.0} ms · {} seeds", prop.collider_milliseconds, prop.shape.seed_count());
    PageValue::record([("name", prop.name.to_string().into()), ("detail", detail.into())])
}

/// Bytes to megabytes for display.
fn megabytes(bytes: usize) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

/// A swatch color that shows a tint's channels as the viewport draws them (no output encode).
fn css_color(tint: LinearColor) -> String {
    let [red, green, blue, _] = tint.to_array().map(|channel| (channel.clamp(0.0, 1.0) * 255.0) as u8);
    format!("rgb({red} {green} {blue})")
}
