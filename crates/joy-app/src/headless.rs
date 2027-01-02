// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Windowless frame runner for tests, deterministic captures, and tooling.
//!
//! Runs the same phases as the windowed shell with a fixed elapsed time per frame and an offscreen target, so app
//! behavior and rendering can be verified without a display. [`HeadlessShell::step`] skips the UI phase;
//! [`HeadlessShell::step_with_ui`] runs it with synthetic egui input (pointer, keys, text) and paints the app's game page
//! and UI over the capture, so games and tools can be driven and screenshotted through their real interface. Native only.

use joy_input::{
    InputManager,
    InputMap,
    WHEEL_NOTCH_PIXELS,
};
use joy_renderer::{
    BackendPreference,
    DisplayOutput,
    GpuContext,
    OffscreenTarget,
    PresentationTime,
    RenderError,
    Renderer,
    RendererOptions,
};
use joy_ui::Viewport;

use crate::app::{
    App,
    AppResult,
    Frame,
    RenderTarget,
    ShellRequests,
    StartContext,
};
use crate::clock::FrameClock;
use crate::dev_layer::DevLayer;
use crate::development::DevTools;
use crate::fixed_tick::FixedTicker;
use crate::game_ui::GameUi;
use crate::shell::ShellError;

/// Headless runner configuration.
#[derive(Clone, Debug)]
pub struct HeadlessOptions {
    /// Target width in pixels.
    pub width: u32,
    /// Target height in pixels.
    pub height: u32,
    /// Elapsed seconds simulated per frame.
    pub frame_seconds: f32,
    /// Rate of [`App::fixed_update`](crate::App::fixed_update) calls in ticks per second; default 60.
    pub fixed_updates_per_second: f64,
    /// Renderer settings.
    pub renderer: RendererOptions,
    /// Player input actions and axes; drive them through [`HeadlessShell::input`].
    pub input: InputMap,
    /// Preferred graphics API.
    pub backend: BackendPreference,
    /// Run the development tools, which [`HeadlessShell::step_with_ui`] then draws and offers input first, as the
    /// windowed shell's option of the same name does. Off by default, so captures show the game alone.
    pub development: bool,
}

impl Default for HeadlessOptions {
    fn default() -> Self {
        Self {
            width: 640,
            height: 400,
            frame_seconds: 1.0 / 60.0,
            fixed_updates_per_second: joy_core::FixedStepLoop::DEFAULT_UPDATES_PER_SECOND,
            renderer: RendererOptions::default(),
            input: InputMap::new(),
            backend: BackendPreference::Auto,
            development: false,
        }
    }
}

/// DOM index of the primary mouse button.
#[cfg(feature = "game-ui")]
const PRIMARY_BUTTON: u16 = 0;

/// Environment variable naming the folder [`HeadlessShell::save_capture`] writes review captures to.
pub const CAPTURE_DIRECTORY_VARIABLE: &str = "JOY_CAPTURE_DIR";

/// Mean RGB (0–255) of the pixels in the `x` by `y` rectangle of a tightly packed RGBA8 capture `width` pixels wide,
/// such as [`HeadlessShell::capture`] returns. An empty rectangle averages to zero.
pub fn region_mean_color(pixels: &[u8], width: u32, x: std::ops::Range<u32>, y: std::ops::Range<u32>) -> [f32; 3] {
    let mut sum = [0.0_f32; 3];
    let mut count = 0.0_f32;
    for row in y {
        for column in x.clone() {
            let index = (((row * width) + column) * 4) as usize;
            for (channel, total) in sum.iter_mut().enumerate() {
                *total += f32::from(pixels[index + channel]);
            }
            count += 1.0;
        }
    }
    if count == 0.0 {
        return [0.0; 3];
    }
    sum.map(|value| value / count)
}

/// A windowless shell that steps an app one frame at a time and reads back its pixels.
pub struct HeadlessShell {
    renderer: Renderer,
    target: OffscreenTarget,
    gpu: GpuContext,
    input: InputManager,
    dev_tools: DevTools,
    clock: FrameClock,
    ticker: FixedTicker,
    requests: ShellRequests,
    frame_seconds: f64,
    time_seconds: f64,
    game_ui: GameUi,
    dev_layer: DevLayer,
    ui: Option<HeadlessUi>,
}

/// The UI context and painter, created on the first UI frame.
struct HeadlessUi {
    context: egui::Context,
    painter: joy_ui::UiPainter,
}

impl HeadlessShell {
    /// Create a device, renderer, and offscreen target. Fails when no GPU adapter (hardware or software) exists.
    pub fn new(options: HeadlessOptions) -> Result<Self, ShellError> {
        let gpu = pollster::block_on(GpuContext::headless(options.backend))?;
        let target = OffscreenTarget::new(&gpu, options.width, options.height)?;
        let mut renderer = Renderer::new(&gpu, joy_renderer::CAPTURE_FORMAT, options.renderer);
        renderer.resize(options.width, options.height, 1.0);
        Ok(Self {
            renderer,
            target,
            gpu,
            input: InputManager::new(options.input),
            dev_tools: DevTools::new("headless", options.development),
            clock: FrameClock::new(f32::MAX),
            ticker: FixedTicker::new(options.fixed_updates_per_second),
            requests: ShellRequests::default(),
            frame_seconds: f64::from(options.frame_seconds),
            time_seconds: 0.0,
            game_ui: GameUi::new(joy_renderer::CAPTURE_FORMAT, DisplayOutput::default()),
            dev_layer: DevLayer::new(joy_renderer::CAPTURE_FORMAT, DisplayOutput::default()),
            ui: None,
        })
    }

    /// [`new`](Self::new) for tests and captures that should skip, not fail, on machines without a GPU adapter: prints
    /// why to standard error and returns `None` when no shell can be created.
    pub fn new_or_skip(options: HeadlessOptions) -> Option<Self> {
        match Self::new(options) {
            Ok(shell) => Some(shell),
            Err(error) => {
                eprintln!("skipping render test: {error}");
                None
            }
        }
    }

    /// Write the latest frame as `name` (a file name such as `title.png`) into the folder named by the
    /// `JOY_CAPTURE_DIR` environment variable, for review, creating the folder if needed; does nothing when it is unset.
    /// Panics when the capture cannot be written, because a requested review capture that silently goes missing hides
    /// failures.
    pub fn save_capture(&self, name: &str) {
        let Ok(directory) = std::env::var(CAPTURE_DIRECTORY_VARIABLE) else {
            return;
        };
        std::fs::create_dir_all(&directory).expect("the capture folder can be created");
        let path = std::path::Path::new(&directory).join(name);
        self.save_png(&path).expect("captures are writable");
        eprintln!("wrote {}", path.display());
    }

    /// Call the app's start hook with this shell's renderer.
    pub fn start(&mut self, app: &mut impl App) -> AppResult {
        let viewport = self.viewport();
        let mut context = StartContext {
            capabilities: self.gpu.capabilities(),
            renderer: &mut self.renderer,
            viewport,
        };
        app.start(&mut context)?;
        self.renderer.warm_up_pipelines();
        Ok(())
    }

    /// Player input; set keys or virtual buttons before calling [`step`](Self::step).
    pub fn input(&mut self) -> &mut InputManager {
        &mut self.input
    }

    /// Press the primary mouse button at `position` (logical pixels) as the windowed shell does: the development tools
    /// hear it first, then the app's game page, and gameplay only when both leave it. Returns whether either took it. Call
    /// between frames; page layout is the last [`step_with_ui`](Self::step_with_ui) frame's.
    #[cfg(feature = "game-ui")]
    pub fn press_pointer(&mut self, app: &mut impl App, position: joy_core::math::Vec2) -> bool {
        let taken = self.offer_button_to_tools(app, position, true)
            || app.game_page().is_some_and(|page| {
                page.pointer_move(position);
                page.pointer_press(position)
            });
        self.input.handle_pointer_move(position);
        if !taken {
            self.input.handle_mouse_button(PRIMARY_BUTTON, true);
        }
        taken
    }

    /// Release the primary mouse button at `position` (logical pixels). Releases reach whichever layer took the press, and
    /// gameplay.
    #[cfg(feature = "game-ui")]
    pub fn release_pointer(&mut self, app: &mut impl App, position: joy_core::math::Vec2) {
        if !self.offer_button_to_tools(app, position, false)
            && let Some(page) = app.game_page()
        {
            page.pointer_release(position);
        }
        self.input.handle_pointer_move(position);
        self.input.handle_mouse_button(PRIMARY_BUTTON, false);
    }

    /// Offer the primary button to the development tools; returns whether they took it.
    #[cfg(feature = "game-ui")]
    fn offer_button_to_tools(&mut self, app: &mut impl App, at: joy_core::math::Vec2, pressed: bool) -> bool {
        let pos = egui::pos2(at.x, at.y);
        let button = egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut input = egui::RawInput {
            events: vec![egui::Event::PointerMoved(pos), button],
            ..egui::RawInput::default()
        };
        let context = self.ensure_ui().context.clone();
        self.dev_layer.offer_synthetic_input(&mut self.dev_tools, app, &context, &mut input);
        !input.events.iter().any(|event| matches!(event, egui::Event::PointerButton { .. }))
    }

    /// The development tools, which run when [`HeadlessOptions::development`] asks for them.
    pub fn dev_tools(&mut self) -> &mut DevTools {
        &mut self.dev_tools
    }

    /// The renderer, for diagnostics and display settings.
    pub fn renderer(&self) -> &Renderer {
        &self.renderer
    }

    /// Run one frame's phases and render it offscreen. The UI phase is skipped.
    pub fn step(&mut self, app: &mut impl App) -> AppResult {
        self.run_frame(app, None).map(|_| ())
    }

    /// Run one frame including the UI phase with synthetic `input` (logical points; a missing `screen_rect` covers
    /// the whole target) and paint the app's game page and UI over the capture, as the windowed shell does. Returns
    /// egui's platform output (copied text, cursor, opened URLs). UI text entry suspends gameplay input, as in the
    /// windowed shell. A page drawn over egui hears the input first and keeps what it takes.
    pub fn step_with_ui(&mut self, app: &mut impl App, input: egui::RawInput) -> AppResult<egui::PlatformOutput> {
        self.run_frame(app, Some(input)).map(Option::unwrap_or_default)
    }

    /// The UI context [`step_with_ui`](Self::step_with_ui) runs (created on first use with the engine theme), for
    /// inspecting focus, memory, and layout in tests.
    pub fn ui_context(&mut self) -> &egui::Context {
        &self.ensure_ui().context
    }

    fn ensure_ui(&mut self) -> &mut HeadlessUi {
        let gpu = &self.gpu;
        self.ui.get_or_insert_with(|| {
            let context = egui::Context::default();
            joy_ui::theme::apply(&context);
            let painter = joy_ui::UiPainter::new(gpu.device(), joy_renderer::CAPTURE_FORMAT);
            HeadlessUi {
                context,
                painter,
            }
        })
    }

    fn run_frame(
        &mut self,
        app: &mut impl App,
        mut ui_input: Option<egui::RawInput>,
    ) -> AppResult<Option<egui::PlatformOutput>> {
        if let Some(input) = &mut ui_input {
            let context = self.ensure_ui().context.clone();
            self.dev_layer.offer_synthetic_input(&mut self.dev_tools, app, &context, input);
            self.game_ui.offer_synthetic_input(app, &context, input);
            if !context.is_pointer_over_egui() {
                self.scroll(&input.events);
            }
        }
        let mut time = self.clock.tick(self.time_seconds);
        time.fixed_ticks = self.ticker.advance(time.elapsed_seconds);
        time.fixed_interpolation = self.ticker.interpolation();
        self.time_seconds += self.frame_seconds;
        self.game_ui.begin_frame(app, time.time_seconds);
        self.dev_tools.begin_frame(time.time_seconds);
        let egui_typing = self.ui.as_ref().is_some_and(|ui| ui.context.egui_wants_keyboard_input());
        self.input.set_typing(egui_typing || GameUi::is_typing(app) || self.dev_tools.is_typing());
        self.input.update(f64::from(time.elapsed_seconds));
        let viewport = self.viewport();
        let mut frame = Frame {
            time,
            viewport,
            input: &mut self.input,
            dev_tools: &mut self.dev_tools,
            requests: &mut self.requests,
        };

        app.input(&mut frame)?;
        for _ in 0..frame.time.fixed_ticks {
            app.fixed_update(&mut frame, self.ticker.next_tick())?;
        }
        app.simulation(&mut frame)?;
        app.presentation(&mut frame)?;

        // The fixed headless clock is also the presentation clock, so captures are repeatable.
        self.renderer.set_presentation_time(PresentationTime {
            time_seconds: time.time_seconds,
            elapsed_seconds: time.elapsed_seconds,
        });
        let mut encoder = self.gpu.device().create_command_encoder(&Default::default());
        frame.dev_tools.apply_to_renderer(&mut self.renderer);
        let mut target = RenderTarget {
            renderer: &mut self.renderer,
            encoder: &mut encoder,
            output: self.target.view(),
            drawn: false,
        };
        app.render(&mut frame, &mut target)?;
        target.finish();

        let mut platform_output = None;
        if let (Some(mut input), Some(ui)) = (ui_input, self.ui.as_mut()) {
            let (width, height) = self.target.size();
            let size = [width, height];
            let page_over = GameUi::is_over_interface(app);
            if !page_over {
                self.game_ui.paint(app, &self.gpu, viewport, &mut encoder, self.target.view(), size);
            }
            input
                .screen_rect
                .get_or_insert(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width as f32, height as f32)));
            input.time.get_or_insert(time.time_seconds);
            input.predicted_dt = time.elapsed_seconds.max(1.0 / 60.0);
            let mut full_output = ui.context.run_ui(input, |root| app.ui(root.ctx(), &mut frame));
            platform_output = Some(std::mem::take(&mut full_output.platform_output));
            ui.painter.paint(&self.gpu, &ui.context, &mut encoder, self.target.view(), size, full_output);
            if page_over {
                self.game_ui.paint(app, &self.gpu, viewport, &mut encoder, self.target.view(), size);
            }
            let diagnostics = self.renderer.diagnostics().clone();
            let profile = self.renderer.frame_profile().cloned();
            frame.dev_tools.show(&diagnostics, profile.as_ref(), viewport);
            self.dev_layer.paint(frame.dev_tools, &self.gpu, viewport, &mut encoder, self.target.view(), size);
        }
        self.gpu.queue().submit([encoder.finish()]);
        app.after_frame(&mut frame)?;
        frame.dev_tools.frame(time.elapsed_seconds);
        Ok(platform_output)
    }

    /// Pass wheel events that no page took to gameplay.
    fn scroll(&mut self, events: &[egui::Event]) {
        for event in events {
            if let egui::Event::MouseWheel {
                unit,
                delta,
                ..
            } = event
            {
                let pixels = match unit {
                    egui::MouseWheelUnit::Point => 1.0,
                    egui::MouseWheelUnit::Line => WHEEL_NOTCH_PIXELS,
                    egui::MouseWheelUnit::Page => self.target.size().1 as f32,
                };
                self.input.handle_scroll(-joy_core::math::Vec2::new(delta.x, delta.y) * pixels);
            }
        }
    }

    /// Run `count` frames.
    pub fn run_frames(&mut self, app: &mut impl App, count: u32) -> AppResult {
        for _ in 0..count {
            self.step(app)?;
        }
        Ok(())
    }

    /// Read back the latest frame as tightly packed RGBA8 rows.
    pub fn capture(&self) -> Result<Vec<u8>, RenderError> {
        self.target.read_rgba(&self.gpu)
    }

    /// Write the latest frame to a PNG file.
    pub fn save_png(&self, path: &std::path::Path) -> Result<(), ShellError> {
        let pixels = self.capture()?;
        let (width, height) = self.target.size();
        image::save_buffer(path, &pixels, width, height, image::ColorType::Rgba8)
            .map_err(|error| ShellError::Graphics(RenderError::Capture(error.to_string())))
    }

    fn viewport(&self) -> Viewport {
        Viewport {
            logical_size: self.renderer.logical_size(),
            scale_factor: 1.0,
        }
    }
}
