// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The preview panel: camera actions, the playback toolbar, the space the engine renders into, and below it the preview
//! options, the replay window, the emitter timeline, diagnostics, and the performance monitor. Camera input over the
//! viewport comes from egui; everything else is page controls.

use joy_engine::development::page::{
    self,
    Action,
    PageFields,
    PageNumber,
    PageUi,
    Tone,
    icons,
};
use joy_engine::development::{
    PaneSide,
    ViewportGesture,
    ViewportShortcut,
    viewport_input,
};
use joy_engine::egui;
use joy_engine::math::Vec2;
use joy_engine::particles::ParticleEmitterAsset;
use joy_engine::runtime::theme::{
    colors,
    layout,
};

use crate::constants::{
    DEFAULT_SEED,
    PerformanceMode,
    SPEEDS,
};
use crate::interface::{
    Request,
    in_slot,
};
use crate::session::{
    JoyfxEditor,
    PreviewState,
    ReplayWindow,
};
use crate::viewport::{
    CameraGesture,
    PREVIEW_BACKGROUNDS,
};

/// The space the engine renders the effect into.
const VIEWPORT_SLOT: &str = "preview-viewport";
/// Seconds between the timeline slider's stops.
const TIMELINE_STEP: f64 = 0.01;
/// Shortest timeline the lanes divide by, in seconds.
const MINIMUM_HORIZON: f64 = 0.001;
/// Headings of the detailed profiling table.
const PROFILE_HEADINGS: [&str; 8] =
    ["Emitter", "Live", "Spawn CPU", "Update CPU", "Lights", "Spawned Total", "Dropped Total", "Operations Total"];
/// Two upright bars.
const PAUSE_ICON: &str =
    r#"<svg viewBox="0 0 16 16" class="solid"><path d="M3.5 2.5h3v11h-3zM9.5 2.5h3v11h-3z"/></svg>"#;

/// The replay window menu choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReplayChoice {
    Full,
    Two,
    Five,
    Custom,
}

impl ReplayChoice {
    /// Every choice in menu order with its value and label.
    const ALL: [(Self, &'static str, &'static str); 4] = [
        (Self::Full, "full", "Full effect"),
        (Self::Two, "two", "2 seconds"),
        (Self::Five, "five", "5 seconds"),
        (Self::Custom, "custom", "Custom"),
    ];

    /// The window to replay, with `custom` seconds for the author's own.
    fn window(self, custom: f64) -> ReplayWindow {
        match self {
            Self::Full => ReplayWindow::Full,
            Self::Two => ReplayWindow::Seconds(2.0),
            Self::Five => ReplayWindow::Seconds(5.0),
            Self::Custom => ReplayWindow::Seconds(custom),
        }
    }
}

/// The preview panel's state that is not document data.
pub struct PreviewPanel {
    replay_choice: ReplayChoice,
    custom_replay: f64,
    seed_draft: f64,
    backend: String,
    /// The viewport's place on the page this frame.
    viewport: Option<egui::Rect>,
}

impl Default for PreviewPanel {
    fn default() -> Self {
        Self {
            replay_choice: ReplayChoice::Full,
            custom_replay: 2.0,
            seed_draft: DEFAULT_SEED as f64,
            backend: "GPU …".to_owned(),
            viewport: None,
        }
    }
}

/// What the panel shows that belongs to the rest of the interface.
pub struct PreviewContext<'a> {
    /// Which side panels are hidden: the compose and parameter panels.
    pub hidden: [bool; 2],
    /// The last render failure.
    pub render_error: Option<&'a str>,
}

impl PreviewPanel {
    /// Set the renderer label shown with the particle counts (`WEBGPU`, `WEBGL 2`, `VULKAN`, …).
    pub fn set_backend_label(&mut self, label: String) {
        self.backend = label;
    }

    /// Where the page left space for the preview when it was last laid out.
    pub fn viewport(&self) -> Option<egui::Rect> {
        self.viewport
    }

    /// Build the panel.
    pub fn build(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        lab: &mut JoyfxEditor,
        context: &PreviewContext<'_>,
        requests: &mut Vec<Request>,
    ) {
        ui.class("joyfx-preview-bar bar").id("preview-bar").element("div", |ui| {
            page::panel_heading(ui, Some("02"), "Preview", |ui| {
                state_badge(ui, lab);
                self.camera_controls(ui, lab, context.hidden, requests);
            });
            self.playback(ui, fields, lab);
        });

        ui.class("joyfx-viewport").id("viewport").element("div", |ui| {
            self.viewport = page::slot(ui, VIEWPORT_SLOT);
            ui.class("joyfx-viewport-hint wide").text("DRAG TO ORBIT · SHIFT + DRAG TO PAN · SCROLL TO ZOOM");
            ui.class("joyfx-viewport-hint narrow").text("DRAG TO ORBIT · SCROLL TO ZOOM");
            if let Some(message) = context.render_error {
                let message = format!("GPU preview unavailable: {message}");
                page::label(ui, "joyfx-viewport-error", "render-error", &message);
            }
        });

        ui.class("joyfx-details bar").id("details").element("div", |ui| {
            options(ui, lab);
            self.replay(ui, fields, lab);
            emitter_lanes(ui, lab);
            timeline(ui, lab);
            self.diagnostics(ui, lab);
            if lab.performance_mode() != PerformanceMode::Disabled {
                performance(ui, lab);
            }
        });
    }

    /// Read camera input over the viewport and outline it while it has the keyboard.
    pub fn show_viewport(&self, context: &egui::Context, lab: &mut JoyfxEditor) {
        let Some(rect) = self.viewport.filter(egui::Rect::is_positive) else {
            return;
        };
        in_slot(context, "joyfx-editor-preview", rect, |ui| {
            let actions = viewport_input(ui, rect, egui::Id::new("joyfx-editor-viewport"));
            if let Some((gesture, delta)) = actions.drag {
                let gesture = if gesture == ViewportGesture::Pan { CameraGesture::Pan } else { CameraGesture::Orbit };
                lab.viewport.drag(gesture, Vec2::new(delta.x, delta.y), rect.height());
            }
            if actions.zoom != 0.0 {
                lab.viewport.zoom(actions.zoom);
            }
            for shortcut in actions.shortcuts {
                match shortcut {
                    ViewportShortcut::Frame => self.frame_effect(lab),
                    ViewportShortcut::Reset => lab.viewport.reset_camera(),
                    ViewportShortcut::Left => lab.viewport.nudge(-1.0, 0.0),
                    ViewportShortcut::Right => lab.viewport.nudge(1.0, 0.0),
                    ViewportShortcut::Up => lab.viewport.nudge(0.0, 1.0),
                    ViewportShortcut::Down => lab.viewport.nudge(0.0, -1.0),
                }
            }
            if actions.response.has_focus() {
                ui.painter().rect_stroke(
                    rect.shrink(1.0),
                    egui::CornerRadius::ZERO,
                    egui::Stroke::new(layout::BORDER_FOCUS, colors::accent()),
                    egui::StrokeKind::Inside,
                );
            }
        });
    }

    fn frame_effect(&self, lab: &mut JoyfxEditor) {
        if let Some(viewport) = self.viewport {
            lab.frame_current_effect(Vec2::new(viewport.width(), viewport.height()));
        }
    }

    fn camera_controls(
        &self,
        ui: &mut PageUi<'_>,
        lab: &mut JoyfxEditor,
        hidden: [bool; 2],
        requests: &mut Vec<Request>,
    ) {
        ui.class("code joyfx-axes").text("Y-UP / PERSPECTIVE");
        if Action::new("frame-effect", "Frame").shortcut("F").tip("Frame current particles").clicked(ui) {
            self.frame_effect(lab);
        }
        if Action::new("reset-camera", "Reset").shortcut("0").tip("Reset camera").clicked(ui) {
            lab.viewport.reset_camera();
        }
        for (side, label, hidden) in [(PaneSide::Left, "Script", hidden[0]), (PaneSide::Right, "Inspector", hidden[1])]
        {
            let verb = if hidden { "Show" } else { "Hide" };
            let (name, tip) = (format!("panel:{label}"), format!("{verb} {} panel", label.to_lowercase()));
            if Action::new(&name, label).pressed(!hidden).tip(&tip).clicked(ui) {
                requests.push(Request::TogglePane(side));
            }
        }
    }

    fn playback(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, lab: &mut JoyfxEditor) {
        ui.class("joyfx-toolbar").id("playback").element("div", |ui| {
            if Action::new("restart", "Restart").icon(icons::REFRESH).tip("Restart (R)").clicked(ui) {
                lab.restart();
            }
            let (icon, label) = if lab.playing() { (PAUSE_ICON, "Pause") } else { (icons::PLAY, "Play") };
            ui.class("joyfx-play");
            let play = Action::new("play", label).icon(icon).tone(Tone::Primary);
            if play.tip(&format!("{label} (Space)")).clicked(ui) {
                lab.toggle_play();
            }
            if Action::new("step", "Step").tip("Step one 60 Hz tick").clicked(ui) {
                lab.step();
            }

            labeled(ui, "Seed", "joyfx-seed", |ui| {
                let edit = PageNumber::new("seed", &mut self.seed_draft).step(1.0).show(ui, fields);
                let seed = self.seed_draft.trunc() as i64;
                if edit.committed() && seed != lab.seed() {
                    lab.set_seed(seed);
                }
            });
            labeled(ui, "Speed", "joyfx-speed", |ui| {
                let current = SPEEDS.iter().find(|(speed, _)| *speed == lab.speed).map_or("1×", |(_, label)| *label);
                let chosen = page::choice(ui, "speed", current, SPEEDS.map(|(_, label)| (label, label)));
                if let Some((speed, _)) = SPEEDS.iter().find(|(_, label)| Some(*label) == chosen) {
                    lab.speed = *speed;
                }
            });
            page::checkbox(ui, "loop", "Loop", &mut lab.looping);
        });
    }

    fn replay(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, lab: &mut JoyfxEditor) {
        ui.class("joyfx-options").id("replay").element("div", |ui| {
            let mut changed = false;
            labeled(ui, "Replay window", "joyfx-replay", |ui| {
                let current = ReplayChoice::ALL.iter().find(|(choice, ..)| *choice == self.replay_choice);
                let current = current.map_or("", |(_, value, _)| *value);
                let options = ReplayChoice::ALL.map(|(_, value, label)| (value, label));
                let chosen = page::choice(ui, "replay-window", current, options);
                if let Some((choice, ..)) = ReplayChoice::ALL.iter().find(|(_, value, _)| Some(*value) == chosen) {
                    self.replay_choice = *choice;
                    fields.discard("replay-custom");
                    changed = true;
                }
            });
            if self.replay_choice == ReplayChoice::Custom {
                ui.class("joyfx-custom-replay").id("custom").element("div", |ui| {
                    let seconds = PageNumber::new("replay-custom", &mut self.custom_replay).range(0.01, 30.0);
                    changed |= seconds.step(0.01).without_slider().show(ui, fields).committed();
                    ui.class("field-label").text("seconds");
                });
            }
            let window = self.replay_choice.window(self.custom_replay);
            if changed
                && window != lab.replay_window()
                && let Err(message) = lab.set_replay_window(window)
            {
                lab.show_error(message);
            }
            ui.class("hint").text("Editor only · restart on change · Loop repeats the window");
        });
    }

    /// Particle counts, the renderer, and how much the monitor shows.
    fn diagnostics(&self, ui: &mut PageUi<'_>, lab: &mut JoyfxEditor) {
        ui.class("joyfx-diagnostics").id("diagnostics").element("div", |ui| {
            let effect = lab.effect();
            let particles = effect.map_or(0, |effect| effect.particles().len());
            let dropped = effect.map_or(0, |effect| effect.dropped_particles());
            figure(ui, "particles", &group_thousands(particles as u64), "PARTICLES");
            figure(ui, "dropped", &dropped.to_string(), "DROPPED");
            page::label(ui, "joyfx-backend", "backend", &self.backend);
            labeled(ui, "MONITOR", "joyfx-monitor", |ui| {
                let mode = lab.performance_mode();
                let options = PerformanceMode::ALL.map(|mode| (mode.label(), mode.label()));
                let chosen = page::choice(ui, "performance-mode", mode.label(), options);
                if let Some(mode) = PerformanceMode::ALL.into_iter().find(|mode| Some(mode.label()) == chosen) {
                    lab.set_performance_mode(mode);
                }
            });
        });
    }
}

/// Whether the preview shows the document as it is now.
fn state_badge(ui: &mut PageUi<'_>, lab: &JoyfxEditor) {
    let (text, tone) = match (lab.preview_state(), lab.error().is_some()) {
        (_, true) => ("LIVE · FIX ERROR", "problem"),
        (PreviewState::Pending, false) => ("PENDING CHANGES", "pending"),
        (PreviewState::Live, false) => ("LIVE", "good"),
    };
    page::label(ui, &format!("joyfx-state {tone}"), "preview-status", text);
}

/// What the preview shows besides the effect.
fn options(ui: &mut PageUi<'_>, lab: &mut JoyfxEditor) {
    ui.class("joyfx-options").id("options").element("div", |ui| {
        let (grid, ()) = ui.id("grid").element("div", |ui| {
            page::checkbox(ui, "grid-toggle", "Line grid", &mut lab.viewport.grid_visible);
        });
        ui.tooltip(
            &grid,
            "Editor-only lines; minor spacing follows 1/2/5 world units, major lines mark five divisions",
        );
        labeled(ui, "Editor background", "joyfx-background", |ui| {
            let current = PREVIEW_BACKGROUNDS[lab.viewport.background()].0;
            let options = PREVIEW_BACKGROUNDS.iter().map(|(key, label, _)| (*key, *label));
            if let Some(key) = page::choice(ui, "preview-background", current, options) {
                let _ = lab.viewport.set_background(key);
            }
        });
        page::checkbox(ui, "light-receiver", "Light receiver (editor only)", &mut lab.viewport.receiver_visible);
    });
}

/// One lane per emitter across the replay window: its continuous emission as a bar (fading over the particles' lifetime
/// after emission stops), each burst as a diamond, and the playhead across every lane.
fn emitter_lanes(ui: &mut PageUi<'_>, lab: &JoyfxEditor) {
    let horizon = lab.timeline_seconds().max(MINIMUM_HORIZON);
    let percent = |seconds: f64| (seconds / horizon).clamp(0.0, 1.0) * 100.0;
    let emitters = &lab.asset().emitters;
    ui.class("joyfx-lanes").id("lanes").element("div", |ui| {
        ui.class("joyfx-lane-names").id("names").element("div", |ui| {
            for (index, emitter) in emitters.iter().enumerate() {
                ui.class("joyfx-lane-name").id(index).text(&emitter.id);
            }
        });
        ui.class("joyfx-lane-tracks").id("tracks").element("div", |ui| {
            for (index, emitter) in emitters.iter().enumerate() {
                ui.class(if emitter.enabled { "joyfx-lane" } else { "joyfx-lane off" });
                ui.id(index).element("div", |ui| lane(ui, emitter, percent));
            }
            ui.style(&format!("left: {:.3}%", percent(lab.time())));
            ui.class("joyfx-playhead").id("playhead").element("i", |_| {});
        });
    });
}

/// One emitter's emission and bursts, placed by `percent` of the window.
fn lane(ui: &mut PageUi<'_>, emitter: &ParticleEmitterAsset, percent: impl Fn(f64) -> f64) {
    let span = |ui: &mut PageUi<'_>, classes: &str, id: (&str, usize), from: f64, to: f64| {
        let (left, width) = (percent(from), percent(to) - percent(from));
        ui.style(&format!("left: {left:.3}%; width: {width:.3}%"));
        ui.class(classes).id(id).element("i", |_| {});
    };
    if emitter.rate > 0.0 && emitter.duration > 0.0 {
        let end = emitter.duration;
        span(ui, "joyfx-emitting", ("emitting", 0), 0.0, end);
        span(ui, "joyfx-fading", ("fading", 0), end, end + emitter.lifetime);
    }
    for (index, burst) in emitter.bursts.iter().enumerate() {
        span(ui, "joyfx-fading burst", ("tail", index), burst.time, burst.time + emitter.lifetime);
        span(ui, "joyfx-burst-mark", ("mark", index), burst.time, burst.time);
    }
}

/// The playhead's slider between the time and the window's length.
fn timeline(ui: &mut PageUi<'_>, lab: &mut JoyfxEditor) {
    ui.class("joyfx-timeline").id("timeline-row").element("div", |ui| {
        let (time, duration) = (lab.time(), lab.timeline_seconds());
        page::label(ui, "joyfx-time", "timeline-time", &format!("{time:.2} s"));
        let shown = time.min(duration) as f32;
        let mut value = shown;
        let (slider, ()) = page::element(ui, "div", "joyfx-timeline-slider", "timeline", |ui| {
            let slider = ui.class("lab-range").id("slider").slider("Timeline", &mut value, 0.0..=(duration as f32));
            lab.scrubbing = slider.held();
            if slider.changed() && value != shown {
                let stepped = (f64::from(value) / TIMELINE_STEP).round() * TIMELINE_STEP;
                lab.seek(stepped.clamp(0.0, duration));
            }
        });
        ui.tooltip(&slider, "Timeline");
        page::label(ui, "joyfx-time", "timeline-duration", &format!("{duration:.2} s"));
    });
}

/// The monitor's summary and, in detailed profiling, the per-emitter table.
fn performance(ui: &mut PageUi<'_>, lab: &JoyfxEditor) {
    let stats = lab.viewport.stats();
    let view = lab.performance();
    let preview_fps = if lab.playing() {
        view.preview_fps.map_or("—".to_owned(), |fps| format!("{fps:.0}"))
    } else {
        "Paused".to_owned()
    };
    let lights = if stats.omitted_lights > 0 {
        format!("{} · {} omitted (preview light cap)", stats.lights, stats.omitted_lights)
    } else {
        stats.lights.to_string()
    };
    ui.class("joyfx-performance").id("performance").element("div", |ui| {
        ui.class("joyfx-statistics").id("statistics").element("div", |ui| {
            for (label, value) in [
                ("Range", stats.range.clone()),
                ("Preview FPS", preview_fps),
                ("Simulation CPU", format!("{:.2} ms", view.simulation_ms)),
                ("Instance CPU", format!("{:.2} ms", stats.instance_ms)),
                ("Submit CPU", format!("{:.2} ms", stats.submission_ms)),
                ("Scene batches", stats.scene_batches.to_string()),
                ("Particles drawn", group_thousands(stats.particles_drawn as u64)),
                ("Lights", lights),
            ] {
                ui.class("joyfx-statistic").id(label).element("div", |ui| {
                    ui.text(label);
                    ui.element("b", |ui| ui.text(value));
                });
            }
        });
        if lab.performance_mode() == PerformanceMode::Detailed {
            ui.class("joyfx-payload").text(format!(
                "Instances {} · Instance and vertex payload {:.1} KiB (excludes uniforms and textures)",
                group_thousands(stats.particles as u64),
                stats.upload_bytes as f64 / 1024.0
            ));
            ui.class("hint").text("CPU timings only; GPU time unavailable. Spawn/update: ms per simulation step; instance and submit: last render (submit includes culling and sorting). Totals start when detailed profiling is enabled and reset on restart, seek or loop. Detailed profiling adds per-particle timing overhead.");
            profile_table(ui, lab);
        }
    });
}

/// What each emitter costs.
fn profile_table(ui: &mut PageUi<'_>, lab: &JoyfxEditor) {
    page::element(ui, "div", "joyfx-profile", "emitter-performance", |ui| {
        ui.class("joyfx-profile-row heading").id("headings").element("div", |ui| {
            for heading in PROFILE_HEADINGS {
                ui.id(heading).text(heading);
            }
        });
        for (index, row) in lab.performance().emitters.iter().enumerate() {
            ui.class("joyfx-profile-row").id(index).element("div", |ui| {
                for cell in [
                    row.id.clone(),
                    row.live.to_string(),
                    format!("{:.3}", row.spawn_ms),
                    format!("{:.3}", row.update_ms),
                    row.lights.to_string(),
                    row.spawned.to_string(),
                    row.dropped.to_string(),
                    group_thousands(row.operations.max(0) as u64),
                ] {
                    ui.text(cell);
                }
            });
        }
    });
}

/// A control with its label before it; `classes` style the pair.
fn labeled(ui: &mut PageUi<'_>, label: &str, classes: &str, contents: impl FnOnce(&mut PageUi<'_>)) {
    ui.class("joyfx-labeled").class(classes).id(label).element("div", |ui| {
        ui.class("field-label").text(label);
        contents(ui);
    });
}

/// A count and what it counts.
fn figure(ui: &mut PageUi<'_>, name: &str, value: &str, label: &str) {
    ui.class("joyfx-figure").id(name).element("div", |ui| {
        ui.element("b", |ui| ui.text(value));
        ui.text(label);
    });
}

/// `1033` as `1,033`.
fn group_thousands(value: u64) -> String {
    let digits = value.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}
