// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Development overlay: frame rate, frame time, backend, viewport, renderer statistics and profiling, game-published
//! values, and the console.
//!
//! Disabled in production. The STATS launcher in the development dock opens the statistics panel; the backquote key
//! opens the [`Console`], whose `stat` commands show frame and per-phase timing overlays and whose `r.` variables the
//! shell applies to the renderer each frame ([`DevTools::apply_to_renderer`]).

use egui::RichText;
use indexmap::IndexMap;

use crate::console::{
    Console,
    LineKind,
};
use crate::console_variables::ConsoleVariables;
use crate::render_variables::{
    self,
    RenderVariables,
};
use crate::{
    dock,
    dock::DockTool,
};
use joy_renderer::{
    BUFFER_OVERVIEW_GAP,
    BUFFER_OVERVIEW_TILES,
    DebugView,
    FrameProfile,
    Renderer,
    RendererDiagnostics,
};
use joy_ui::Viewport;

/// Viewports at most this wide show only the launcher's label.
const COMPACT_WIDTH: f32 = 448.0;

/// Number of frame intervals averaged for the frame-rate readout.
const SAMPLE_COUNT: usize = 60;

/// Distance of the stat overlays from the screen's top-right corner, in logical pixels.
const STAT_MARGIN: f32 = 12.0;

/// Readings held together while the game continues. Console controls and runtime values remain live.
struct HeldSample {
    diagnostics: RendererDiagnostics,
    profile: Option<FrameProfile>,
    intervals: Vec<(&'static str, f64)>,
    milliseconds: f32,
}

/// Development diagnostics overlay owned by the shell.
pub struct DevTools {
    // Configuration.
    title: String,
    enabled: bool,

    // A backquote toggle waiting for the next UI pass.
    toggle_requested: bool,

    // Rolling frame samples in seconds.
    intervals: Vec<f32>,
    cursor: usize,
    cpu_intervals: Vec<(&'static str, f64)>,
    inspect_materials: bool,
    held: Option<HeldSample>,

    // App-published key/value diagnostics, in insertion order.
    values: IndexMap<String, String>,

    // The console, its variables, and the rendering settings they park.
    console: Console,
    render_variables: RenderVariables,
}

impl DevTools {
    /// Create an overlay; when `enabled` is false it never draws and ignores the toggle.
    pub fn new(title: &str, enabled: bool) -> Self {
        Self {
            title: title.to_owned(),
            enabled,
            toggle_requested: false,
            intervals: Vec::with_capacity(SAMPLE_COUNT),
            cursor: 0,
            cpu_intervals: Vec::new(),
            inspect_materials: false,
            held: None,
            values: IndexMap::new(),
            console: Console::new(),
            render_variables: RenderVariables::default(),
        }
    }

    /// Whether the overlay is enabled (development builds).
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Show or hide the statistics panel on the next UI pass.
    pub fn toggle(&mut self) {
        if self.enabled {
            self.toggle_requested = !self.toggle_requested;
        }
    }

    /// Show or hide the console (the shell's backquote key).
    pub fn toggle_console(&mut self) {
        if self.enabled {
            self.console.toggle();
        }
    }

    /// The console, for running commands and printing lines.
    pub fn console(&mut self) -> &mut Console {
        &mut self.console
    }

    /// The console variables, for registering a game's own variables and reading them each frame. They exist in
    /// production builds too, at their defaults, though only development builds open the console.
    pub fn console_variables(&mut self) -> &mut ConsoleVariables {
        self.console.variables_mut()
    }

    /// Apply changed `r.` console variables to `renderer`, then show its actual state in them. The shell calls this
    /// every frame before the game renders; refused changes print to the console.
    pub fn apply_to_renderer(&mut self, renderer: &mut Renderer) {
        if !self.enabled {
            return;
        }
        renderer.set_material_inspection(self.inspect_materials && self.held.is_none());
        let refusals = self.render_variables.apply(self.console.variables_mut(), renderer);
        for refusal in refusals {
            self.console.print(LineKind::Error, refusal);
        }
    }

    /// Store the shell's completed frame intervals (milliseconds) for the next overlay.
    #[doc(hidden)]
    pub fn set_cpu_intervals(&mut self, intervals: Vec<(&'static str, f64)>) {
        self.cpu_intervals = intervals;
    }

    /// Write a development message to the log; disabled overlays stay silent.
    pub fn log(&self, message: &str) {
        if self.enabled {
            log::info!("[Joy Dev] {message}");
        }
    }

    /// Publish or replace a diagnostic value shown in the detail panel.
    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        self.values.insert(key.to_owned(), value.into());
    }

    /// Record one frame interval in seconds.
    pub fn frame(&mut self, elapsed_seconds: f32) {
        if elapsed_seconds <= 0.0 {
            return;
        }
        if self.intervals.len() < SAMPLE_COUNT {
            self.intervals.push(elapsed_seconds);
        } else {
            self.intervals[self.cursor] = elapsed_seconds;
        }
        self.cursor = (self.cursor + 1) % SAMPLE_COUNT;
    }

    /// Average frame time in milliseconds over the sample window.
    pub fn frame_milliseconds(&self) -> f32 {
        if self.intervals.is_empty() {
            return 0.0;
        }
        (self.intervals.iter().sum::<f32>() / self.intervals.len() as f32) * 1000.0
    }

    /// Draw the launcher, the statistics panel when open, the stat overlays, and the console. The shell calls this
    /// after the game's UI with the renderer's latest diagnostics and profile.
    #[doc(hidden)]
    pub fn ui(
        &mut self,
        context: &egui::Context,
        diagnostics: &RendererDiagnostics,
        profile: Option<&FrameProfile>,
        viewport: Viewport,
    ) {
        if !self.enabled {
            return;
        }
        self.stat_overlays(context, profile);
        self.buffer_overview_labels(context);
        self.console.ui(context);
        if std::mem::take(&mut self.toggle_requested) {
            let open = dock::open_tool(context) == Some(DockTool::Stats);
            dock::set_open(context, DockTool::Stats, !open);
        }
        let milliseconds = self.frame_milliseconds();
        let label = if context.content_rect().width() <= COMPACT_WIDTH {
            "STATS".to_owned()
        } else if milliseconds > 0.0 {
            format!("STATS | {:.0} FPS", 1000.0 / milliseconds)
        } else {
            "STATS | -- FPS".to_owned()
        };
        dock::launcher(context, DockTool::Stats, RichText::new(label));
        let open = dock::open_tool(context) == Some(DockTool::Stats);
        if !open {
            self.held = None;
        }
        let has_sample = self.inspect_materials;
        self.inspect_materials = open;
        let title = self.title.clone();
        dock::panel(context, DockTool::Stats, &title, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{milliseconds:.1} MS")).color(dock::ACCENT))
                    .on_hover_text("Live frame interval including waits");
                let mut hold = self.held.is_some();
                if ui
                    .add_enabled(has_sample, egui::Checkbox::new(&mut hold, "Hold readings"))
                    .on_hover_text("Freeze Timing and GPU Resources while the game continues")
                    .changed()
                {
                    self.held = hold.then(|| HeldSample {
                        diagnostics: diagnostics.clone(),
                        profile: profile.cloned(),
                        intervals: self.cpu_intervals.clone(),
                        milliseconds,
                    });
                }
            });
            dock::note(ui, "Press ` for the console. Try stat unit or stat gpu.");
            let rows = |ui: &mut egui::Ui, id: &str, rows: Vec<(String, String)>| {
                // Long values (adapter names) wrap inside the dock's panel width instead of widening it.
                let value_width = (ui.available_width() * 0.6).max(120.0);
                egui::Grid::new(id).num_columns(2).spacing([12.0, 2.0]).show(ui, |ui| {
                    for (label, value) in rows {
                        ui.label(RichText::new(label).color(dock::MUTED));
                        ui.scope(|ui| {
                            ui.set_max_width(value_width);
                            ui.add(egui::Label::new(value).wrap());
                        });
                        ui.end_row();
                    }
                });
            };
            egui::CollapsingHeader::new("Runtime").default_open(false).show(ui, |ui| {
                let mut values = vec![
                    ("mode".to_owned(), "development".to_owned()),
                    ("backend".to_owned(), diagnostics.backend.to_string()),
                    ("adapter".to_owned(), diagnostics.adapter.clone()),
                    (
                        "viewport".to_owned(),
                        format!(
                            "{:.0} × {:.0} @{:.2}",
                            viewport.logical_size.x, viewport.logical_size.y, viewport.scale_factor
                        ),
                    ),
                    ("display output".to_owned(), diagnostics.display.to_string()),
                ];
                // Scene frames report the size they rendered at; below the drawing buffer when the render scale is.
                let (render_width, render_height) = diagnostics.render_size;
                if render_width > 0 && render_height > 0 {
                    values.push(("scene render size".to_owned(), format!("{render_width} × {render_height}")));
                }
                values.extend(self.values.iter().map(|(key, value)| (key.clone(), value.clone())));
                rows(ui, "joy-dev-runtime", values);
            });
            egui::CollapsingHeader::new("Rendering").default_open(false).show(ui, |ui| {
                self.rendering_controls(ui);
            });
            let (diagnostics, profile, intervals, milliseconds) = match &self.held {
                Some(sample) => (&sample.diagnostics, sample.profile.as_ref(), &sample.intervals, sample.milliseconds),
                None => (diagnostics, profile, &self.cpu_intervals, milliseconds),
            };
            let fps = if milliseconds > 0.0 { 1000.0 / milliseconds } else { 0.0 };
            egui::CollapsingHeader::new("Timing").default_open(true).show(ui, |ui| {
                let (cpu, gpu) = match profile {
                    Some(profile) => (format!("{:.2} ms recording", profile.cpu_milliseconds), gpu_label(profile)),
                    None => ("Profiling off".to_owned(), "Profiling off".to_owned()),
                };
                rows(
                    ui,
                    "joy-dev-timing",
                    vec![
                        ("FPS".to_owned(), format!("{fps:.0}")),
                        ("Frame interval".to_owned(), format!("{milliseconds:.1} ms")),
                        ("Renderer CPU".to_owned(), cpu),
                        ("Renderer GPU".to_owned(), gpu),
                    ],
                );
                if let Some(profile) = profile {
                    crate::statistics::timing(ui, profile, intervals);
                }
            });
            egui::CollapsingHeader::new("GPU Resources").default_open(true).show(ui, |ui| {
                crate::statistics::resources(ui, diagnostics);
            });
        });
    }

    /// The debug view, profiling, and deferred lighting switches, written through their console variables so the console
    /// and panel agree.
    fn rendering_controls(&mut self, ui: &mut egui::Ui) {
        let variables = self.console.variables_mut();
        let current = variables.text(render_variables::DEBUG_VIEW).and_then(DebugView::from_name).unwrap_or_default();
        let mut selected = current;
        egui::ComboBox::from_label("Debug view").selected_text(selected.label()).show_ui(ui, |ui| {
            for view in DebugView::ALL {
                ui.selectable_value(&mut selected, view, view.label());
            }
        });
        if selected != current {
            let _ = variables.set(render_variables::DEBUG_VIEW, selected.name());
        }
        let mut overview = variables.bool(render_variables::BUFFER_OVERVIEW).unwrap_or(false);
        if ui.checkbox(&mut overview, "Buffer overview").on_hover_text("Every frame buffer in one grid").changed() {
            let _ = variables.set(render_variables::BUFFER_OVERVIEW, if overview { "1" } else { "0" });
        }
        let mut profiling = variables.bool(render_variables::PROFILE).unwrap_or(false);
        if ui.checkbox(&mut profiling, "Profile frame phases").changed() {
            let _ = variables.set(render_variables::PROFILE, if profiling { "1" } else { "0" });
        }
        let mut deferred = variables.bool(render_variables::DEFERRED).unwrap_or(true);
        if ui.checkbox(&mut deferred, "Deferred lighting (where supported)").changed() {
            let _ = variables.set(render_variables::DEFERRED, if deferred { "1" } else { "0" });
        }
    }

    /// Each Buffer Overview tile's name in its top-left corner, while the overview shows.
    fn buffer_overview_labels(&mut self, context: &egui::Context) {
        if !self.console.variables_mut().bool(render_variables::BUFFER_OVERVIEW).unwrap_or(false) {
            return;
        }
        let screen = context.content_rect();
        let painter =
            context.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("buffer-overview")));
        let font = egui::FontId::new(12.0, joy_ui::theme::text_styles::code_family());
        for (index, tile) in BUFFER_OVERVIEW_TILES.iter().enumerate() {
            let [x, y, _, _] =
                joy_renderer::buffer_overview_tile_rect(index, screen.width(), screen.height(), BUFFER_OVERVIEW_GAP);
            let anchor = screen.min + egui::vec2(x + 6.0, y + 4.0);
            let text = painter.layout_no_wrap(tile.label().to_owned(), font.clone(), egui::Color32::WHITE);
            let backing = egui::Rect::from_min_size(anchor, text.size()).expand2(egui::vec2(5.0, 2.0));
            painter.rect_filled(backing, 2.0, egui::Color32::from_black_alpha(170));
            painter.galley(anchor, text, egui::Color32::WHITE);
        }
    }

    /// The `stat unit` and `stat gpu` overlays in the top-right corner.
    fn stat_overlays(&self, context: &egui::Context, profile: Option<&FrameProfile>) {
        let stats = self.console.stats();
        if !stats.unit && !stats.gpu {
            return;
        }
        let mut lines = Vec::new();
        if stats.unit {
            lines.push(format!("Frame {:>7.2} ms", self.frame_milliseconds()));
            match profile {
                Some(profile) => {
                    lines.push(format!("CPU   {:>7.2} ms", profile.cpu_milliseconds));
                    lines.push(format!("GPU   {:>10}", gpu_label(profile)));
                }
                None => lines.push("Waiting for profiling…".to_owned()),
            }
        }
        if stats.gpu {
            match profile {
                Some(profile) => lines.extend(profile.phases.iter().map(|timing| {
                    let gpu = timing.gpu_milliseconds.map_or_else(|| "     --".to_owned(), |gpu| format!("{gpu:>7.2}"));
                    format!("{:<18}{gpu} ms", timing.phase.label())
                })),
                None => lines.push("Waiting for profiling…".to_owned()),
            }
        }
        // Below the console while it is open, so neither hides the other.
        let screen = context.content_rect();
        let corner = screen.right_top() + egui::vec2(-STAT_MARGIN, STAT_MARGIN + self.console.covered_height(screen));
        egui::Area::new(egui::Id::new("joy-stat-overlays"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_TOP)
            .fixed_pos(corner)
            .interactable(false)
            .show(context, |ui| {
                egui::Frame::new().fill(dock::BACKGROUND).inner_margin(6.0).show(ui, |ui| {
                    for line in lines {
                        ui.label(RichText::new(line).monospace().color(dock::TEXT));
                    }
                });
            });
    }
}

/// A profile's GPU total, or why there is none.
fn gpu_label(profile: &FrameProfile) -> String {
    profile.gpu_milliseconds.map_or_else(|| "no timestamp queries".to_owned(), |gpu| format!("{gpu:.2} ms"))
}
