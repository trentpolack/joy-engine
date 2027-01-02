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
    choice,
    collapsible,
    element,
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

/// Seconds between refreshes of the readouts.
const REFRESH_SECONDS: f64 = 0.25;

/// What an overlay says before the first profiled frame is back.
const WAITING: &str = "Waiting for profiling…";

/// A label and its value.
type Row = (String, String);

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
    phases: Vec<Row>,
    resources: Vec<Row>,
    /// The `stat` overlays' rows.
    overlay: Vec<Row>,
}

/// What a refresh reads.
pub(crate) struct StatsSource<'a> {
    /// Average frame interval in milliseconds.
    pub milliseconds: f32,
    /// Values the app published.
    pub values: &'a IndexMap<String, String>,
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
            return;
        }
        self.runtime = runtime_rows(source);
        self.timing = timing_rows(source);
        self.phases = source.profile.map(phase_rows).unwrap_or_default();
        self.resources = resource_rows(source.diagnostics);
    }

    /// The launcher's readout.
    pub fn frame_rate(&self) -> String {
        if self.milliseconds > 0.0 { format!("{:.0} FPS", 1000.0 / self.milliseconds) } else { "-- FPS".to_owned() }
    }

    /// The panel under its heading.
    pub fn show(&self, ui: &mut PageUi<'_>, variables: &mut ConsoleVariables) {
        element(ui, "div", "scroll dev-body", "stats-body", |ui| {
            let (response, ()) = element(ui, "div", "dev-figure", "stats-interval", |ui| {
                ui.class("dev-figure-value").text(format!("{:.1}", self.milliseconds));
                ui.class("dev-figure-unit").text("ms");
            });
            ui.tooltip(&response, "Frame interval, including waits; not CPU or GPU execution time");
            ui.class("hint").text("Press ` for the console; stat unit and stat gpu show timing overlays.");

            collapsible(ui, "stats-runtime", "Runtime", true, |ui| rows(ui, "runtime", &self.runtime));
            collapsible(ui, "stats-timing", "Timing", true, |ui| {
                rows(ui, "timing", &self.timing);
                rows(ui, "phases", &self.phases);
            });
            collapsible(ui, "stats-rendering", "Rendering", false, |ui| rendering_controls(ui, variables));
            collapsible(ui, "stats-resources", "GPU Resources", false, |ui| rows(ui, "resources", &self.resources));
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
    let (_, chosen) = ui.class("field-row").id("debug-view-row").element("div", |ui| {
        ui.class("field-label").text("Debug view");
        choice(ui, "stats-debug-view", view.name(), DebugView::ALL.map(|view| (view.name(), view.label())))
    });
    if let Some(name) = chosen {
        let _ = variables.set(render_variables::DEBUG_VIEW, name);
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

/// Labels with their values beside them.
fn rows(ui: &mut PageUi<'_>, name: &str, rows: &[Row]) {
    if rows.is_empty() {
        return;
    }
    ui.class("dev-rows").id(name).element("div", |ui| {
        for (index, (label, value)) in rows.iter().enumerate() {
            ui.class("dev-row-label").id(("label", index)).text(label);
            ui.class("dev-row-value").id(("value", index)).text(value);
        }
    });
}

fn row(label: &str, value: impl Into<String>) -> Row {
    (label.to_owned(), value.into())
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
    rows.extend(source.values.iter().map(|(key, value)| (key.clone(), value.clone())));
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

fn phase_rows(profile: &FrameProfile) -> Vec<Row> {
    let phases = profile.phases.iter().map(|timing| {
        let gpu = timing.gpu_milliseconds.map_or_else(|| "--".to_owned(), |gpu| format!("{gpu:.2}"));
        row(timing.phase.label(), format!("{gpu} GPU · {:.2} CPU ms", timing.cpu_milliseconds))
    });
    phases.collect()
}

fn resource_rows(diagnostics: &RendererDiagnostics) -> Vec<Row> {
    let shadows = if diagnostics.shadows_active || diagnostics.shadow_point_lights > 0 {
        format!(
            "{} casters, {} point lights, {} views ({} rendered)",
            diagnostics.shadow_casters,
            diagnostics.shadow_point_lights,
            diagnostics.shadow_views,
            diagnostics.shadow_maps_rendered
        )
    } else {
        "off".to_owned()
    };
    let lighting = if diagnostics.deferred {
        format!(
            "deferred, {} lighting passes, {} forward batches",
            diagnostics.lighting_passes, diagnostics.forward_opaque_batches
        )
    } else {
        "forward".to_owned()
    };
    let lights = format!(
        "{} drawn, {} omitted, {} cluster references ({} dropped)",
        diagnostics.point_lights,
        diagnostics.point_lights_omitted,
        diagnostics.cluster_light_references,
        diagnostics.cluster_references_dropped
    );
    vec![
        row("HDR scene", diagnostics.hdr.to_string()),
        row("visible / culled", format!("{} / {}", diagnostics.visible, diagnostics.culled)),
        row("draw calls", diagnostics.draw_calls.to_string()),
        row("triangles", diagnostics.triangles.to_string()),
        row("lighting", lighting),
        row("point lights", lights),
        row("shadows", shadows),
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
