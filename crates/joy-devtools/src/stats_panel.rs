// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The statistics panel, the `stat` overlays, and the buffer overview's labels on the development page.
//!
//! Readouts refresh a few times a second rather than every frame: numbers stay readable, and measuring a frame costs
//! little of it.

use indexmap::IndexMap;
use joy_core::math::Vec2;
use joy_page_controls::{
    PageUi,
    checkbox,
    choose,
    collapsible,
    element,
    field_row,
};
use joy_renderer::{
    BUFFER_OVERVIEW_GAP,
    BUFFER_OVERVIEW_TILES,
    DebugView,
    FrameProfile,
    RendererDiagnostics,
};
use joy_ui::Viewport;

use crate::console::StatOverlays;
use crate::console_variables::ConsoleVariables;
use crate::render_variables;
use crate::statistics::{
    Resources,
    Row,
    Timing,
    row,
    rows,
};

/// Seconds between refreshes of the readouts.
const REFRESH_SECONDS: f64 = 0.25;

/// What an overlay says before the first profiled frame is back.
const WAITING: &str = "Waiting for profiling…";

/// What the readouts show, as of the last refresh.
#[derive(Debug, Default)]
pub(crate) struct StatsReadout {
    /// When it is due again, in the shell's seconds.
    next: f64,
    /// What it was last made for: the open panel and overlays.
    shown: (bool, StatOverlays),
    /// Average frame interval in milliseconds; zero before the first frame.
    milliseconds: f32,
    runtime: Vec<Row>,
    timing: Vec<Row>,
    phases: Option<Timing>,
    resources: Resources,
    held: bool,
    /// The `stat` overlays' rows.
    overlay: Vec<Row>,
}

/// What a refresh reads.
pub(crate) struct StatsSource<'a> {
    /// Average frame interval in milliseconds.
    pub milliseconds: f32,
    /// Values the app published.
    pub values: &'a IndexMap<String, String>,
    pub cpu_intervals: &'a [(&'static str, f64)],
    pub diagnostics: &'a RendererDiagnostics,
    pub profile: Option<&'a FrameProfile>,
    pub viewport: Viewport,
}

impl StatsReadout {
    /// Read `source` when the readouts are due at `now` (the shell's seconds), or at once when the panel opened or the
    /// `overlays` changed.
    pub fn refresh(&mut self, now: f64, panel_open: bool, overlays: StatOverlays, source: &StatsSource<'_>) {
        let shown = (panel_open, overlays);
        if (now < self.next) && (shown == self.shown) {
            return;
        }
        self.next = now + REFRESH_SECONDS;
        self.shown = shown;
        self.milliseconds = source.milliseconds;
        self.overlay = overlay_rows(overlays, source);
        if !panel_open {
            self.held = false;
            return;
        }
        self.runtime = runtime_rows(source);
        // Hold only the sampled sections. The launcher, overlays, and game-published values stay live.
        if !self.held {
            self.timing = timing_rows(source);
            self.phases = source.profile.map(|profile| Timing::sample(profile, source.cpu_intervals));
            self.resources = Resources::sample(source.diagnostics);
        }
    }

    /// The renderer can skip collecting material details while these readings are frozen.
    pub fn held(&self) -> bool {
        self.held
    }

    /// The launcher's readout.
    pub fn frame_rate(&self) -> String {
        if self.milliseconds > 0.0 { format!("{:.0} FPS", 1000.0 / self.milliseconds) } else { "-- FPS".to_owned() }
    }

    /// The panel under its heading.
    pub fn show(&mut self, ui: &mut PageUi<'_>, variables: &mut ConsoleVariables) {
        element(ui, "div", "scroll dev-body", "stats-body", |ui| {
            let (response, ()) = element(ui, "div", "dev-figure", "stats-interval", |ui| {
                ui.class("dev-figure-value").text(format!("{:.1}", self.milliseconds));
                ui.class("dev-figure-unit").text("ms");
            });
            ui.tooltip(&response, "Frame interval, including waits; not CPU or GPU execution time");
            ui.class("hint").text("Press ` for the console; stat unit and stat gpu show timing overlays.");

            if checkbox(ui, "stats-hold", "Hold readings", &mut self.held) && !self.held {
                self.next = 0.0;
            }
            collapsible(ui, "stats-runtime", "Runtime", true, |ui| rows(ui, "runtime", &self.runtime));
            collapsible(ui, "stats-timing", "Timing", true, |ui| {
                rows(ui, "timing", &self.timing);
                if let Some(phases) = &self.phases {
                    phases.show(ui);
                }
            });
            collapsible(ui, "stats-rendering", "Rendering", false, |ui| rendering_controls(ui, variables));
            collapsible(ui, "stats-resources", "GPU Resources", false, |ui| self.resources.show(ui));
        });
    }

    /// The `stat` overlays in the top-right corner, `top` logical pixels down, or beside an open panel.
    pub fn show_overlay(&self, ui: &mut PageUi<'_>, top: f32, panel_open: bool) {
        ui.style(&format!("top: {top}px"));
        let classes = if panel_open { "dev-overlay beside-panel" } else { "dev-overlay" };
        element(ui, "div", classes, "stat-overlay", |ui| rows(ui, "overlay", &self.overlay));
    }
}

/// The debug view, profiling, and deferred lighting switches, written through their console variables so the console and
/// panel agree.
fn rendering_controls(ui: &mut PageUi<'_>, variables: &mut ConsoleVariables) {
    let view = variables.text(render_variables::DEBUG_VIEW).and_then(DebugView::from_name).unwrap_or_default();
    let mut chosen = view;
    if field_row(ui, "Debug view", |ui| choose(ui, "stats-debug-view", &mut chosen, &DebugView::ALL, DebugView::label))
    {
        let _ = variables.set(render_variables::DEBUG_VIEW, chosen.name());
    }

    let switches = [
        (render_variables::BUFFER_OVERVIEW, "Buffer overview", false),
        (render_variables::PROFILE, "Profile frame phases", false),
        (render_variables::DEFERRED, "Deferred lighting (where supported)", true),
    ];
    for (variable, label, default) in switches {
        let mut on = variables.bool(variable).unwrap_or(default);
        if checkbox(ui, &format!("stats-{variable}"), label, &mut on) {
            let _ = variables.set(variable, if on { "1" } else { "0" });
        }
    }
}

/// Each Buffer Overview tile's name in its top-left corner, on a screen of `size` logical pixels.
pub(crate) fn buffer_overview_labels(ui: &mut PageUi<'_>, size: Vec2) {
    for (index, tile) in BUFFER_OVERVIEW_TILES.iter().enumerate() {
        let [x, y, ..] = joy_renderer::buffer_overview_tile_rect(index, size.x, size.y, BUFFER_OVERVIEW_GAP);
        ui.class("dev-tile").id(("tile", index)).style(&format!("left: {x}px; top: {y}px"));
        ui.text(tile.label());
    }
}

fn runtime_rows(source: &StatsSource<'_>) -> Vec<Row> {
    let (diagnostics, viewport) = (source.diagnostics, source.viewport);
    let size = viewport.logical_size;
    let mut rows = vec![
        row("mode", "development"),
        row("backend", diagnostics.backend.to_string()),
        row("adapter", diagnostics.adapter.clone()),
        row("viewport", format!("{:.0} × {:.0} @{:.2}", size.x, size.y, viewport.scale_factor)),
        row("display output", diagnostics.display.to_string()),
    ];
    // Scene frames report the size they rendered at; below the drawing buffer when the render scale is.
    let (render_width, render_height) = diagnostics.render_size;
    if render_width > 0 && render_height > 0 {
        rows.push(row("scene render size", format!("{render_width} × {render_height}")));
    }
    rows.extend(source.values.iter().map(|(key, value)| row(key, value)));
    rows
}

fn timing_rows(source: &StatsSource<'_>) -> Vec<Row> {
    let milliseconds = source.milliseconds;
    let rate = if milliseconds > 0.0 { 1000.0 / milliseconds } else { 0.0 };
    let (cpu, gpu) = match source.profile {
        Some(profile) => (format!("{:.2} ms recording", profile.cpu_milliseconds), gpu_label(profile)),
        None => ("Profiling off".to_owned(), "Profiling off".to_owned()),
    };
    vec![
        row("FPS", format!("{rate:.0}")),
        row("frame interval", format!("{milliseconds:.1} ms")),
        row("CPU time", cpu),
        row("GPU time", gpu),
    ]
}

fn overlay_rows(overlays: StatOverlays, source: &StatsSource<'_>) -> Vec<Row> {
    let mut rows = Vec::new();
    if overlays.unit {
        rows.push(row("Frame", format!("{:.2} ms", source.milliseconds)));
        if let Some(profile) = source.profile {
            rows.push(row("CPU", format!("{:.2} ms", profile.cpu_milliseconds)));
            rows.push(row("GPU", gpu_label(profile)));
        }
    }
    if let Some(profile) = source.profile.filter(|_| overlays.gpu) {
        rows.extend(profile.phases.iter().map(|timing| {
            let gpu = timing.gpu_milliseconds.map_or_else(|| "--".to_owned(), |gpu| format!("{gpu:.2} ms"));
            row(timing.phase.label(), gpu)
        }));
    }
    if source.profile.is_none() && (overlays.unit || overlays.gpu) {
        rows.push(row(WAITING, ""));
    }
    rows
}

/// A profile's GPU total, or why there is none.
fn gpu_label(profile: &FrameProfile) -> String {
    profile.gpu_milliseconds.map_or_else(|| "no timestamp queries".to_owned(), |gpu| format!("{gpu:.2} ms"))
}
