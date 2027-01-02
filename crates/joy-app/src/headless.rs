// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Windowless frame runner for tests, deterministic captures, and tooling.
//!
//! Runs the same phases as the windowed shell with a fixed elapsed time per frame and an offscreen target, so app
//! behavior and rendering can be verified without a display. [`HeadlessShell::step`] skips the UI phase;
//! [`HeadlessShell::step_with_ui`] runs it and draws the app's page and the development tools over the capture, and
//! [`HeadlessShell::press_pointer`], [`HeadlessShell::type_text`], and their like give it input, so games and tools can be
//! driven and screenshotted through their real interface (see `PageDriver`). Native only.

#[cfg(feature = "game-ui")]
use joy_core::math::Vec2;
#[cfg(feature = "game-ui")]
use joy_game_ui::{
    PageButton,
    PageModifiers,
};
use joy_input::{
    InputManager,
    InputMap,
};
#[cfg(feature = "game-ui")]
use joy_input::{
    KeyModifiers,
    KeyPress,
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
use crate::development::DevTools;
use crate::fixed_tick::FixedTicker;
use crate::interface::Interface;
#[cfg(feature = "game-ui")]
use crate::page_host::PageInput;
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
    interface: Interface,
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
            interface: Interface::new(joy_renderer::CAPTURE_FORMAT, DisplayOutput::default()),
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

    /// The development tools, which run when [`HeadlessOptions::development`] asks for them.
    pub fn dev_tools(&mut self) -> &mut DevTools {
        &mut self.dev_tools
    }

    /// The renderer, for diagnostics and display settings.
    pub fn renderer(&self) -> &Renderer {
        &self.renderer
    }

    /// Run one frame's phases and render it offscreen, without the interface: [`App::ui`] is skipped and no page is drawn.
    pub fn step(&mut self, app: &mut impl App) -> AppResult {
        self.run_frame(app, false)
    }

    /// Run one frame with its interface: [`App::ui`] runs, and the app's page and the development tools are drawn over the
    /// scene. Input given since the last frame ([`press_pointer`](Self::press_pointer), [`type_text`](Self::type_text), and
    /// the others) has reached the page, as in a window.
    pub fn step_with_ui(&mut self, app: &mut impl App) -> AppResult {
        self.run_frame(app, true)
    }

    fn run_frame(&mut self, app: &mut impl App, with_interface: bool) -> AppResult {
        let mut time = self.clock.tick(self.time_seconds);
        time.fixed_ticks = self.ticker.advance(time.elapsed_seconds);
        time.fixed_interpolation = self.ticker.interpolation();
        self.time_seconds += self.frame_seconds;
        Interface::begin_frame(app, &mut self.dev_tools, time.time_seconds);
        self.input.set_typing(Interface::is_typing(app, &self.dev_tools));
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

        if with_interface {
            app.ui(&mut frame);
            let diagnostics = self.renderer.diagnostics().clone();
            let profile = self.renderer.frame_profile().cloned();
            frame.dev_tools.show(&diagnostics, profile.as_ref(), viewport);
            self.interface.paint(app, frame.dev_tools, &self.gpu, viewport, &mut encoder, self.target.view());
        }
        self.gpu.queue().submit([encoder.finish()]);
        app.after_frame(&mut frame)?;
        frame.dev_tools.frame(time.elapsed_seconds);
        Ok(())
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

/// Player input, given as a window gives it: the development tools hear it first, then the app's page, and gameplay only
/// what neither kept. Call these between frames; the page's layout is the last [`HeadlessShell::step_with_ui`] frame's.
/// Each returns whether a page kept the input.
#[cfg(feature = "game-ui")]
impl HeadlessShell {
    /// Move the mouse to `position` (logical pixels).
    pub fn move_pointer(&mut self, app: &mut impl App, position: Vec2) -> bool {
        self.input.handle_pointer_move(position);
        self.offer(app, PageInput::PointerMove, |page| page.pointer_move(position))
    }

    /// Press the primary mouse button at `position`, moving the mouse there first.
    pub fn press_pointer(&mut self, app: &mut impl App, position: Vec2) -> bool {
        self.press_button(app, position, PageButton::Primary)
    }

    /// Release the primary mouse button at `position`.
    pub fn release_pointer(&mut self, app: &mut impl App, position: Vec2) -> bool {
        self.release_button(app, position, PageButton::Primary)
    }

    /// Press `button` at `position`, moving the mouse there first.
    pub fn press_button(&mut self, app: &mut impl App, position: Vec2, button: PageButton) -> bool {
        self.move_pointer(app, position);
        let kept = self.offer(app, PageInput::ButtonDown, |page| page.button_press(position, button));
        if !kept && let Some(index) = button_index(button) {
            self.input.handle_mouse_button(index, true);
        }
        kept
    }

    /// Release `button` at `position`, moving the mouse there first.
    pub fn release_button(&mut self, app: &mut impl App, position: Vec2, button: PageButton) -> bool {
        self.move_pointer(app, position);
        if let Some(index) = button_index(button) {
            self.input.handle_mouse_button(index, false);
        }
        self.offer(app, PageInput::ButtonUp, |page| page.button_release(position, button))
    }

    /// Turn the wheel at the mouse's place by `delta` logical pixels, positive scrolling down and right.
    pub fn scroll(&mut self, app: &mut impl App, delta: Vec2) -> bool {
        let kept = self.offer(app, PageInput::Scroll, |page| page.wheel(delta));
        if !kept {
            self.input.handle_scroll(delta);
        }
        kept
    }

    /// Pinch at the mouse's place, spreading the fingers by `scale` (above 1 zooms in).
    pub fn pinch(&mut self, app: &mut impl App, scale: f32) -> bool {
        self.offer(app, PageInput::Scroll, |page| page.pinch(scale))
    }

    /// Hold `modifiers` for the input that follows.
    pub fn hold_modifiers(&mut self, app: &mut impl App, modifiers: PageModifiers) {
        self.input.handle_modifiers(KeyModifiers {
            shift: modifiers.shift,
            ctrl: modifiers.ctrl,
            alt: modifiers.alt,
            meta: modifiers.meta,
        });
        self.offer(app, PageInput::Shared, |page| {
            page.set_modifiers(modifiers);
            false
        });
    }

    /// Press and release the key with DOM code name `code` (`"KeyS"`, `"Enter"`, or `"ArrowUp"`) on a US keyboard, with
    /// `modifiers` held. It types nothing; see [`type_text`](Self::type_text).
    pub fn press_key(&mut self, app: &mut impl App, code: &str, modifiers: PageModifiers) -> bool {
        self.hold_modifiers(app, modifiers);
        let key = key_on_us_keyboard(code, modifiers.shift);
        let press = KeyPress {
            code,
            repeat: false,
            modifiers: self.input.modifiers(),
        };
        let kept = self.offer(app, PageInput::KeyDown(press), |page| page.key(&key, code, true, modifiers));
        if !kept {
            self.input.handle_key(code, true);
        }
        self.input.handle_key(code, false);
        self.offer(app, PageInput::KeyUp, |page| page.key(&key, code, false, modifiers));
        self.hold_modifiers(app, PageModifiers::NONE);
        kept
    }

    /// Type `text` into the field with the keyboard, a character at a time as a keyboard sends it.
    pub fn type_text(&mut self, app: &mut impl App, text: &str) -> bool {
        text.chars().fold(false, |kept, character| {
            let typed = character.to_string();
            self.offer(app, PageInput::Text, |page| page.type_text(&typed)) || kept
        })
    }

    /// Paste `text` over the selection of the field with the keyboard.
    pub fn paste(&mut self, app: &mut impl App, text: &str) -> bool {
        self.offer(app, PageInput::Text, |page| page.paste(text))
    }

    /// Drop the file at `path` on the window.
    pub fn drop_file(&mut self, app: &mut impl App, path: &std::path::Path) {
        self.offer(app, PageInput::Shared, |page| {
            page.drop_file(path);
            false
        });
    }

    fn offer(
        &mut self,
        app: &mut impl App,
        input: PageInput<'_>,
        deliver: impl Fn(&mut joy_game_ui::GamePage) -> bool,
    ) -> bool {
        self.interface.offer(app, &mut self.dev_tools, input, deliver)
    }
}

/// The DOM index gameplay knows a mouse button by.
#[cfg(feature = "game-ui")]
fn button_index(button: PageButton) -> Option<u16> {
    match button {
        PageButton::Primary => Some(0),
        PageButton::Middle => Some(1),
        PageButton::Secondary => Some(2),
        _ => None,
    }
}

/// What the key at `code` is called on a US keyboard: `s` for `KeyS`, `1` for `Digit1`, and its own name for most others.
#[cfg(feature = "game-ui")]
fn key_on_us_keyboard(code: &str, shift: bool) -> String {
    match (code.strip_prefix("Key"), code.strip_prefix("Digit"), code) {
        (Some(letter), ..) if shift => letter.to_owned(),
        (Some(letter), ..) => letter.to_lowercase(),
        (_, Some(digit), _) => digit.to_owned(),
        (.., "Space") => " ".to_owned(),
        _ => code.to_owned(),
    }
}
