// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The development tools the shell hands every frame: statistics, the console, and the dock that games put their
//! editors in, all on one page over the game.
//!
//! Disabled in production. The STATS launcher in the development dock opens the statistics panel; the backquote key
//! opens the [`Console`], whose `stat` commands show frame and per-phase timing overlays and whose `r.` variables the
//! shell applies to the renderer each frame ([`DevTools::apply_to_renderer`]).

use indexmap::IndexMap;
use joy_core::math::Vec2;
use joy_game_ui::GamePage;
use joy_input::{
    KeyPress,
    key,
};
use joy_page_controls::{
    HistoryStep,
    PageFields,
    PageUi,
};
use joy_renderer::{
    FrameProfile,
    Renderer,
    RendererDiagnostics,
};
use joy_ui::Viewport;

use crate::console::{
    Console,
    LINE_NAME,
    LineKind,
};
use crate::console_variables::ConsoleVariables;
use crate::dev_page::{
    CONSOLE,
    DevPage,
    READOUTS,
};
use crate::dock::{
    DockTool,
    Launcher,
};
use crate::render_variables::{
    self,
    RenderVariables,
};
use crate::stats_panel::{
    StatsReadout,
    StatsSource,
    buffer_overview_labels,
};

/// Number of frame intervals averaged for the frame-rate readout.
const SAMPLE_COUNT: usize = 60;

/// Distance of the `stat` overlays from the top of the screen, or from the console, in logical pixels.
const OVERLAY_MARGIN: f32 = 12.0;

/// Name of the statistics launcher.
const STATS_LABEL: &str = "STATS";

/// Development diagnostics and the page that shows them, owned by the shell.
pub struct DevTools {
    title: String,
    /// The tools' page; `None` when they are disabled.
    page: Option<DevPage>,
    /// The shell's clock, in seconds.
    now: f64,

    // Rolling frame samples in seconds.
    intervals: Vec<f32>,
    cursor: usize,
    cpu_intervals: Vec<(&'static str, f64)>,

    // App-published key/value diagnostics, in insertion order, and the readouts made from them.
    values: IndexMap<String, String>,
    readout: StatsReadout,

    // The console, its variables, and the rendering settings they park.
    console: Console,
    render_variables: RenderVariables,
}

impl DevTools {
    /// Create the tools; when `enabled` is false they never draw and ignore every key.
    pub fn new(title: &str, enabled: bool) -> Self {
        Self {
            title: title.to_owned(),
            page: enabled.then(DevPage::new),
            now: 0.0,
            intervals: Vec::with_capacity(SAMPLE_COUNT),
            cursor: 0,
            cpu_intervals: Vec::new(),
            values: IndexMap::new(),
            readout: StatsReadout::default(),
            console: Console::new(),
            render_variables: RenderVariables::default(),
        }
    }

    /// Whether the tools are enabled (development builds).
    pub fn enabled(&self) -> bool {
        self.page.is_some()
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

    /// Write a development message to the log; disabled tools stay silent.
    pub fn log(&self, message: &str) {
        if self.enabled() {
            log::info!("[Joy Dev] {message}");
        }
    }

    /// Publish or replace a diagnostic value shown in the statistics panel.
    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        self.values.insert(key.to_owned(), value.into());
    }

    /// Average frame time in milliseconds over the sample window.
    pub fn frame_milliseconds(&self) -> f32 {
        if self.intervals.is_empty() {
            return 0.0;
        }
        (self.intervals.iter().sum::<f32>() / self.intervals.len() as f32) * 1000.0
    }

    /// Height in logical pixels the development dock occupies above the bottom edge, so HUD elements in the bottom-right
    /// corner can sit above it: zero when no launcher is showing, and always zero in builds without the development
    /// tools.
    pub fn dock_height(&self) -> f32 {
        self.page.as_ref().map_or(0.0, |page| page.dock.height())
    }

    /// Keep the dock above a bar `height` logical pixels tall at the bottom of the screen, such as a footer. Lasts until
    /// it is set again.
    pub fn set_bottom_inset(&mut self, height: f32) {
        if let Some(page) = &mut self.page {
            page.dock.set_bottom_inset(height);
        }
    }

    /// The tool whose panel is open, if any.
    pub fn open_panel(&self) -> Option<DockTool> {
        self.page.as_ref().and_then(|page| page.dock.open())
    }

    /// Open `tool`'s panel, closing any other, or close it when it is open.
    pub fn toggle_panel(&mut self, tool: DockTool) {
        if let Some(page) = &mut self.page {
            page.dock.toggle(tool);
        }
    }

    /// Whether the tools take the pointer at `point` (logical pixels), so the game should not react to it there.
    pub fn covers(&self, point: Vec2) -> bool {
        self.page.as_ref().is_some_and(|page| page.covers(point))
    }

    /// Store the shell's completed frame intervals (milliseconds) for the next overlay.
    #[doc(hidden)]
    pub fn set_cpu_intervals(&mut self, intervals: Vec<(&'static str, f64)>) {
        self.cpu_intervals = intervals;
    }

    /// Keep the key called `code` (a DOM name such as `"KeyP"`) from gameplay this frame and the next; returns whether it
    /// went down since the last frame.
    pub fn claim_key(&mut self, code: &str) -> bool {
        self.page.as_mut().is_some_and(|page| page.dock.claim_key(code))
    }

    /// Put `text` on the clipboard. Browsers allow it only soon after the key press or click that asked for it.
    pub(crate) fn copy_text(&mut self, text: &str) {
        if let Some(page) = &mut self.page {
            page.page().page().copy_text(text);
        }
    }

    /// Show `tool`'s launcher and, while it is open, its panel under `title`, built by `build`.
    pub(crate) fn tool<Output>(
        &mut self,
        tool: DockTool,
        launcher: Launcher,
        title: &str,
        build: impl FnOnce(&mut PageUi<'_>, &mut PageFields, &[HistoryStep]) -> Output,
    ) -> Option<Output> {
        self.page.as_mut()?.tool(tool, launcher, title, build)
    }
}

/// The shell's side: the frame clock, input, and drawing.
#[doc(hidden)]
impl DevTools {
    /// The tools' page, while they are enabled.
    pub fn page(&mut self) -> Option<&mut GamePage> {
        self.page.as_mut().map(|page| page.page().page())
    }

    /// Start a frame at `time_seconds` on the shell's clock, before the app's input phase.
    pub fn begin_frame(&mut self, time_seconds: f64) {
        self.now = time_seconds;
        if let Some(page) = &mut self.page {
            page.page().page().begin_frame(time_seconds);
            page.begin_frame();
        }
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

    /// Hear a key going down before anything else does; returns whether the tools kept it. `beneath_typing` says that
    /// something under the page, such as the game's own page, is being typed in.
    pub fn key(&mut self, press: KeyPress<'_>, beneath_typing: bool) -> bool {
        let Some(page) = &mut self.page else {
            return false;
        };
        if beneath_typing {
            return false;
        }
        let in_console = page.page().page().focused().as_deref() == Some(LINE_NAME);
        if press.code == key::BACKQUOTE && (in_console || !page.is_typing()) {
            if !press.repeat {
                self.console.toggle();
            }
            return true;
        }
        if self.console.is_open() && (in_console || (press.code == key::ESCAPE && !page.is_typing())) {
            return self.console.key(press.code);
        }
        page.key(press)
    }

    /// Whether the tools' page should hear keys before the game does.
    pub fn wants_keys(&self) -> bool {
        self.page.as_ref().is_some_and(DevPage::wants_keys)
    }

    /// Whether the tools' page keeps every key from the game, used or not: someone types in it or chooses from a menu.
    pub fn keeps_keys(&self) -> bool {
        self.page.as_ref().is_some_and(DevPage::keeps_keys)
    }

    /// Whether someone is typing into the tools' page, so keys are not gameplay's.
    pub fn is_typing(&self) -> bool {
        self.page.as_ref().is_some_and(DevPage::is_typing)
    }

    /// The pointer went down somewhere.
    pub fn pointer_pressed(&mut self) {
        if let Some(page) = &mut self.page {
            page.pointer_pressed();
        }
    }

    /// Apply changed `r.` console variables to `renderer`, then show its actual state in them. The shell calls this
    /// every frame before the game renders; refused changes print to the console.
    pub fn apply_to_renderer(&mut self, renderer: &mut Renderer) {
        if !self.enabled() {
            return;
        }
        renderer.set_material_inspection(self.open_panel() == Some(DockTool::Stats) && !self.readout.held());
        let refusals = self.render_variables.apply(self.console.variables_mut(), renderer);
        for refusal in refusals {
            self.console.print(LineKind::Error, refusal);
        }
    }

    /// Build the launchers, the statistics panel when open, the readouts, and the console, with the renderer's latest
    /// diagnostics and profile. The shell calls this once a frame after the app's phases and then draws the page.
    pub fn show(&mut self, diagnostics: &RendererDiagnostics, profile: Option<&FrameProfile>, viewport: Viewport) {
        let source = StatsSource {
            milliseconds: self.frame_milliseconds(),
            values: &self.values,
            cpu_intervals: &self.cpu_intervals,
            diagnostics,
            profile,
            viewport,
        };
        let Some(page) = &mut self.page else {
            return;
        };
        let overlays = self.console.stats();
        self.readout.refresh(self.now, page.dock.open() == Some(DockTool::Stats), overlays, &source);

        let launcher = Launcher {
            label: STATS_LABEL.to_owned(),
            detail: self.readout.frame_rate(),
            unsaved: false,
        };
        let (readout, variables) = (&mut self.readout, self.console.variables_mut());
        page.tool(DockTool::Stats, launcher, &self.title, |ui, _, _| readout.show(ui, variables));

        // The overview's labels lie under the `stat` overlays, which stay below the console while it is open.
        let overview = variables.bool(render_variables::BUFFER_OVERVIEW).unwrap_or(false);
        if overview || overlays.any() {
            let (size, panel_open) = (viewport.logical_size, page.dock.open().is_some());
            let top = OVERLAY_MARGIN + self.console.covered_height(size.y);
            page.region(READOUTS, |ui, _| {
                if overview {
                    buffer_overview_labels(ui, size);
                }
                if overlays.any() {
                    readout.show_overlay(ui, top, panel_open);
                }
            });
        } else {
            page.clear(READOUTS);
        }

        if self.console.is_open() {
            let console = &mut self.console;
            page.region(CONSOLE, |ui, fields| console.show(ui, fields, viewport.logical_size.y));
        } else {
            page.clear(CONSOLE);
        }
        page.end_frame();
    }
}

#[cfg(test)]
#[path = "dev_tools.test.rs"]
mod tests;
