// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The app contract: what a game, tool, or example implements to run in a shell, with its ordered frame phases, frame
//! timing, and the render target handed to the render phase.
//!
//! The runtime shell owns the window or canvas, GPU,
//! renderer, input, and development tools; the app implements phases that run in input, fixed update (zero or more
//! times), simulation, presentation, render, UI, and after-frame order every frame. Time is in seconds.
//!
//! Simulations tuned per fixed tick implement [`App::fixed_update`]: the shell accumulates frame time and calls it once
//! per due tick (`ShellOptions::fixed_updates_per_second`, 60 by default), and presentation blends toward the next tick
//! by [`FrameTime::fixed_interpolation`]. Sample edge-triggered input (presses) in [`App::input`] into intent that the
//! next fixed update consumes, because a frame may run zero or several ticks.

use crate::development::DevTools;
use joy_input::InputManager;
use joy_renderer::{
    Camera,
    FrameInputs,
    GpuCapabilities,
    RenderError,
    RenderScene,
    Renderer,
};
use joy_ui::Viewport;

use crate::fixed_tick::FixedTick;

/// Error type for app phases; any error converts into it with `?`.
pub type AppError = Box<dyn std::error::Error>;

/// Result returned by fallible app phases. An error stops the frame loop and shows the failure to the player.
pub type AppResult<T = ()> = Result<T, AppError>;

/// Timing for one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameTime {
    /// Seconds since the previous frame, clamped to the shell's maximum (0.1 by default) and zero after a pause,
    /// visibility change, or clock reset.
    pub elapsed_seconds: f32,
    /// Seconds since the shell started.
    pub time_seconds: f64,
    /// Zero-based frame counter.
    pub frame_index: u64,
    /// Fixed ticks the shell runs this frame, before [`App::simulation`].
    pub fixed_ticks: u32,
    /// How far this frame is from the latest fixed tick toward the next, in `[0, 1)`: the fraction presentation blends
    /// simulated motion by.
    pub fixed_interpolation: f32,
}

/// Requests an app can make of its shell.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ShellRequests {
    pub exit: bool,
    pub reset_clock: bool,
    pub pointer_lock: Option<bool>,
    pub cursor_hidden: bool,
}

/// Borrowed per-frame context passed to every phase.
pub struct Frame<'a> {
    /// This frame's timing.
    pub time: FrameTime,
    /// Current viewport.
    pub viewport: Viewport,
    /// Player input, already updated for this frame.
    pub input: &'a mut InputManager,
    /// Development tools: publish diagnostic values with [`DevTools::set`], and keep a HUD clear of the dock with
    /// [`DevTools::dock_height`].
    pub dev_tools: &'a mut DevTools,
    pub(crate) requests: &'a mut ShellRequests,
}

impl Frame<'_> {
    /// Ask the shell to close (native) after this frame. Browsers keep running.
    pub fn request_exit(&mut self) {
        self.requests.exit = true;
    }

    /// Reset elapsed time before resuming after a pause, so the next frame does not catch up.
    pub fn reset_clock(&mut self) {
        self.requests.reset_clock = true;
    }

    /// Hide the mouse cursor over the game, for example while it turns the view, or show it again. Lasts until the next
    /// call. The development tools show it while it is over them.
    pub fn set_cursor_hidden(&mut self, hidden: bool) {
        self.requests.cursor_hidden = hidden;
    }

    /// Ask the shell to lock (hide and capture) or release the pointer after this frame, for mouse look. Locked
    /// pointers report movement through [`InputManager::pointer_motion`]; [`InputManager::pointer_locked`] reports
    /// whether the platform granted the lock. Browsers grant it only shortly after a click or key press and release it
    /// on Escape; native windows confine the cursor where locking is unsupported and release it when focus is lost.
    pub fn set_pointer_lock(&mut self, locked: bool) {
        self.requests.pointer_lock = Some(locked);
    }
}

/// The presentation target for the render phase. Draw the scene once per frame; an undrawn frame shows black.
pub struct RenderTarget<'a> {
    pub(crate) renderer: &'a mut Renderer,
    pub(crate) encoder: &'a mut wgpu::CommandEncoder,
    pub(crate) output: &'a wgpu::TextureView,
    pub(crate) drawn: bool,
}

impl RenderTarget<'_> {
    /// Clear a frame the app left undrawn to black, so it never shows an earlier one. The shells call it after the
    /// render phase.
    pub(crate) fn finish(self) {
        if self.drawn {
            return;
        }
        self.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("clear"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: self.output,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            ..Default::default()
        });
    }

    /// Render `scene` from `camera` with this frame's lighting and transient geometry.
    pub fn draw(
        &mut self,
        scene: &RenderScene,
        camera: &impl Camera,
        inputs: &FrameInputs<'_>,
    ) -> Result<(), RenderError> {
        self.renderer.encode(self.encoder, scene, camera, inputs, self.output)?;
        self.drawn = true;
        Ok(())
    }

    /// Draw independent left and right views, each with its own frame inputs, before a shared UI pass.
    /// See [Renderer::encode_pair] for sizing, resource lifetime, and errors.
    pub fn draw_pair(
        &mut self,
        scene: &RenderScene,
        cameras: [&impl Camera; 2],
        inputs: [&FrameInputs<'_>; 2],
    ) -> Result<(), RenderError> {
        self.renderer.encode_pair(self.encoder, scene, cameras, inputs, self.output)?;
        self.drawn = true;
        Ok(())
    }

    /// The renderer, for display settings, picking, and diagnostics.
    pub fn renderer(&mut self) -> &mut Renderer {
        self.renderer
    }
}

/// Information available once the GPU is ready, before the first frame.
pub struct StartContext<'a> {
    /// Capabilities of the created device.
    pub capabilities: &'a GpuCapabilities,
    /// The renderer; adjust display settings here.
    pub renderer: &'a mut Renderer,
    /// Current viewport.
    pub viewport: Viewport,
}

/// A game, tool, or example driven by a shell ([`run`](crate::run) or [`HeadlessShell`](crate::HeadlessShell)). Every
/// phase has a default no-op except [`App::render`].
pub trait App: 'static {
    /// Called once when the GPU and renderer are ready.
    fn start(&mut self, _context: &mut StartContext<'_>) -> AppResult {
        Ok(())
    }

    /// Sample controls into player intent. Input has already been updated for this frame.
    fn input(&mut self, _frame: &mut Frame<'_>) -> AppResult {
        Ok(())
    }

    /// Advance simulation by one fixed tick of `tick.step_seconds`. Called `frame.time.fixed_ticks` times per frame,
    /// after [`App::input`] and before [`App::simulation`].
    fn fixed_update(&mut self, _frame: &mut Frame<'_>, _tick: FixedTick) -> AppResult {
        Ok(())
    }

    /// Advance variable-rate simulation by `frame.time.elapsed_seconds`, after this frame's fixed updates.
    fn simulation(&mut self, _frame: &mut Frame<'_>) -> AppResult {
        Ok(())
    }

    /// Synchronize presentation (scene instances, camera, audio) from simulation state.
    fn presentation(&mut self, _frame: &mut Frame<'_>) -> AppResult {
        Ok(())
    }

    /// Draw the frame into `target`.
    fn render(&mut self, frame: &mut Frame<'_>, target: &mut RenderTarget<'_>) -> AppResult;

    /// Called when the window or page is hidden (`false`) or shown again (`true`). The shell has already reset the
    /// clock and released held input; games typically pause here.
    fn visibility_changed(&mut self, _visible: bool) {}

    /// The player asked to close the native window. Return `false` to keep running, for example to ask about unsaved
    /// work first and call [`Frame::request_exit`] once answered. Browsers never ask.
    fn close_requested(&mut self) -> bool {
        true
    }

    /// The HTML and CSS page to draw over the scene, when the app has one. The app keeps ownership and publishes the
    /// page's values in any phase; the shell offers the page input before gameplay and draws it under the development
    /// tools. Return the same page every frame: a different one is laid out and uploaded from scratch.
    #[cfg(feature = "game-ui")]
    fn game_page(&mut self) -> Option<&mut joy_game_ui::GamePage> {
        None
    }

    /// Build the app's page from code, as editors do, and act on its shortcuts. Runs after rendering, so the page reports
    /// this frame's results, and right before the page is drawn. Games that only publish values do so in
    /// [`presentation`](Self::presentation).
    fn ui(&mut self, _frame: &mut Frame<'_>) {}

    /// Work after the frame is submitted (diagnostics, captures).
    fn after_frame(&mut self, _frame: &mut Frame<'_>) -> AppResult {
        Ok(())
    }
}
