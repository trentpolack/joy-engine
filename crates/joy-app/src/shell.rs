// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The windowed shell: one window (native) or canvas (browser), its GPU device and renderer, input, development UI, and the
//! frame loop that runs an [`App`]'s phases.
//!
//! Startup proceeds as: create the window or canvas, create the GPU device for its surface, create the renderer and UI
//! layer, call [`App::start`], then run frames. Each frame: tick the clock, update input, run the input, simulation,
//! and presentation phases, acquire the surface, run the render phase, paint the app's game page and then egui, present,
//! and run the after-frame phase. Input goes the other way, from the top layer down: egui, the game page, then gameplay.
//! A phase error stops the loop and is shown to the player. Hiding the window resets the clock; losing focus releases
//! held input. On HDR surfaces the shell re-reads the display's headroom about once a second (it follows the brightness
//! slider on Apple displays), and ten times a second for the first few seconds after startup, resizes, and moves, while
//! macOS raises the headroom it grants a newly presenting window; it hands changes to the renderer and UI.

use std::collections::HashSet;
use std::sync::Arc;

use crate::development::{
    DevTools,
    dock,
};
use joy_input::GamepadPoller;
use joy_input::{
    InputManager,
    InputMap,
    WHEEL_NOTCH_PIXELS,
    key,
    key_code_name,
};
use joy_renderer::{
    BackendPreference,
    DisplayOutput,
    GpuContext,
    MAX_DISPLAY_HEADROOM,
    PresentationTime,
    RenderError,
    Renderer,
    RendererOptions,
};
use joy_ui::EguiLayer;
use joy_ui::Viewport;
use joy_ui::display_scale;
use web_time::Instant;
use winit::application::ApplicationHandler;
use winit::event::{
    DeviceEvent,
    DeviceId,
    ElementState,
    MouseButton,
    MouseScrollDelta,
    TouchPhase,
    WindowEvent,
};
use winit::event_loop::{
    ActiveEventLoop,
    ControlFlow,
    EventLoop,
};
use winit::keyboard::PhysicalKey;
use winit::window::{
    CursorGrabMode,
    Window,
    WindowId,
};

use crate::app::{
    App,
    AppResult,
    Frame,
    RenderTarget,
    ShellRequests,
    StartContext,
};
use crate::clock::{
    DEFAULT_MAXIMUM_FRAME_SECONDS,
    FrameClock,
};
use crate::fixed_tick::FixedTicker;
use crate::game_ui::GameUi;
use crate::surface::ConfiguredSurface;

/// Seconds between reads of an HDR display's headroom and SDR white level.
const DISPLAY_POLL_SECONDS: f64 = 1.0;

/// Seconds after startup, a resize, or a move during which the display is read every [`DISPLAY_SETTLE_POLL_SECONDS`]:
/// macOS grants a window its extended-range headroom only after the window presents, and raises it over a moment, so
/// the first reads are low (about 1.2x on displays that settle at 4x).
const DISPLAY_SETTLE_SECONDS: f64 = 3.0;

/// Seconds between display reads while the headroom settles.
const DISPLAY_SETTLE_POLL_SECONDS: f64 = 0.1;

/// Shell configuration; copied at startup.
#[derive(Clone, Debug)]
pub struct ShellOptions {
    /// Window title and development overlay label.
    pub title: String,
    /// Enables the development overlay and console (backquote toggles the console). Disable for production builds;
    /// builds without the `devtools` feature have neither, whatever this says.
    pub development: bool,
    /// Renderer settings (shadows, sky, display processing, render scale).
    pub renderer: RendererOptions,
    /// Present highlights above SDR white on HDR displays when the platform offers an extended-range surface. Off keeps
    /// standard dynamic range output everywhere. The UI and normally lit content look the same either way.
    pub high_dynamic_range: bool,
    /// Preferred graphics API; browsers also honor `?backend=webgpu` or `?backend=webgl`.
    pub backend: BackendPreference,
    /// Player input actions and axes.
    pub input: InputMap,
    /// Initial native window size in logical pixels.
    pub window_size: (u32, u32),
    /// Browser canvas element ID; a full-window canvas is created when it does not exist.
    pub canvas_id: String,
    /// Upper bound on one frame's elapsed seconds.
    pub maximum_frame_seconds: f32,
    /// Rate of [`App::fixed_update`] calls in ticks per second; default 60.
    pub fixed_updates_per_second: f64,
}

impl Default for ShellOptions {
    fn default() -> Self {
        Self {
            title: "Joy Engine".to_owned(),
            development: cfg!(debug_assertions),
            renderer: RendererOptions::default(),
            high_dynamic_range: true,
            backend: BackendPreference::Auto,
            input: InputMap::new(),
            window_size: (1280, 800),
            canvas_id: "joy-canvas".to_owned(),
            maximum_frame_seconds: DEFAULT_MAXIMUM_FRAME_SECONDS,
            fixed_updates_per_second: joy_core::FixedStepLoop::DEFAULT_UPDATES_PER_SECOND,
        }
    }
}

/// Failure starting or running the shell.
#[derive(Debug, thiserror::Error)]
pub enum ShellError {
    /// The windowing system could not create an event loop or window.
    #[error("Window setup failed: {0}")]
    Window(String),
    /// GPU, surface, or renderer startup failed.
    #[error("Graphics startup failed: {0}")]
    Graphics(#[from] RenderError),
    /// An app phase returned an error.
    #[error("The app stopped: {0}")]
    App(String),
}

/// Run `app` until the window closes (native) or indefinitely (browser).
///
/// Native builds block and return when the window closes or a phase fails. Browser builds return immediately after
/// handing the loop to the page.
pub fn run<A: App>(options: ShellOptions, app: A) -> Result<(), ShellError> {
    init_logging();
    let event_loop = EventLoop::new().map_err(|error| ShellError::Window(error.to_string()))?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let shell = WindowedShell {
        options,
        app,
        phase: Phase::Created,
        result: Ok(()),
    };

    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut shell = shell;
        event_loop.run_app(&mut shell).map_err(|error| ShellError::Window(error.to_string()))?;
        shell.result
    }
    #[cfg(target_arch = "wasm32")]
    {
        use winit::platform::web::EventLoopExtWebSys;
        event_loop.spawn_app(shell);
        Ok(())
    }
}

/// GPU objects created for the window's surface, before the renderer exists.
struct Startup {
    gpu: GpuContext,
    surface: ConfiguredSurface,
}

/// Browser startup completes asynchronously and hands its result to the event loop through this slot.
#[cfg(target_arch = "wasm32")]
type StartupSlot = std::rc::Rc<std::cell::RefCell<Option<Result<Startup, RenderError>>>>;

enum Phase {
    Created,
    #[cfg(target_arch = "wasm32")]
    Starting(Arc<Window>, StartupSlot),
    Running(Box<Running>),
    Failed,
}

/// Everything the frame loop owns once startup succeeds. Field order is drop order: UI and renderer before the surface.
struct Running {
    egui: EguiLayer,
    game_ui: GameUi,
    renderer: Renderer,
    surface: ConfiguredSurface,
    gpu: GpuContext,
    window: Arc<Window>,
    input: InputManager,
    gamepads: GamepadPoller,
    dev_tools: DevTools,
    clock: FrameClock,
    // Fixed simulation ticks owed to the app; reset whenever the clock is.
    ticker: FixedTicker,
    requests: ShellRequests,
    started: Instant,
    /// Seconds since `started` at which an HDR surface's display is read again; zero reads on the next frame.
    next_display_poll: f64,
    /// Seconds since `started` until which the display is read quickly while its headroom settles.
    display_settling_until: f64,
    /// The app asked for the pointer lock and the shell applied it.
    pointer_lock: bool,
    touches: TouchOwners,
    #[cfg(target_arch = "wasm32")]
    first_frame_presented: bool,
}

impl Running {
    /// Read the display on the next frame and quickly for a few seconds after, while its headroom settles (after a
    /// resize, a scale change, or a move to another display).
    fn settle_display(&mut self) {
        self.next_display_poll = 0.0;
        self.display_settling_until = self.started.elapsed().as_secs_f64() + DISPLAY_SETTLE_SECONDS;
    }
}

/// Which touches belong to the UI. A touch that starts on a widget stays with the UI until it ends, so dragging a slider
/// or scrolling a panel never turns into a gameplay touch (which would also hold the primary button underneath).
#[derive(Debug, Default)]
struct TouchOwners {
    interface: HashSet<u64>,
}

impl TouchOwners {
    /// Whether gameplay receives this touch event; `ui_claimed` says whether the UI claimed a starting touch.
    fn route_to_gameplay(&mut self, id: u64, phase: TouchPhase, ui_claimed: bool) -> bool {
        match phase {
            // A new touch is decided afresh, even when the platform reuses an identifier.
            TouchPhase::Started if ui_claimed => {
                self.interface.insert(id);
                false
            }
            TouchPhase::Started => {
                self.interface.remove(&id);
                true
            }
            TouchPhase::Moved => !self.interface.contains(&id),
            TouchPhase::Ended | TouchPhase::Cancelled => !self.interface.remove(&id),
        }
    }
}

/// The winit application handler that owns one window and drives an [`App`] through it.
struct WindowedShell<A: App> {
    options: ShellOptions,
    app: A,
    phase: Phase,
    result: Result<(), ShellError>,
}

impl<A: App> ApplicationHandler for WindowedShell<A> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if !matches!(self.phase, Phase::Created) {
            return;
        }
        let window = match event_loop.create_window(window_attributes(&self.options)) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                self.fail(event_loop, ShellError::Window(error.to_string()));
                return;
            }
        };
        let backend = resolve_backend(self.options.backend);

        #[cfg(not(target_arch = "wasm32"))]
        {
            match pollster::block_on(start_gpu(window.clone(), backend, self.options.high_dynamic_range)) {
                Ok(startup) => self.finish_startup(event_loop, window, startup),
                Err(error) => self.fail(event_loop, ShellError::Graphics(error)),
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let slot: StartupSlot = Default::default();
            let task_slot = slot.clone();
            let task_window = window.clone();
            let high_dynamic_range = self.options.high_dynamic_range;
            wasm_bindgen_futures::spawn_local(async move {
                let result = start_gpu(task_window.clone(), backend, high_dynamic_range).await;
                *task_slot.borrow_mut() = Some(result);
                task_window.request_redraw();
            });
            self.phase = Phase::Starting(window, slot);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _window_id: WindowId, event: WindowEvent) {
        #[cfg(target_arch = "wasm32")]
        self.poll_startup(event_loop);

        let Phase::Running(running) = &mut self.phase else {
            if matches!(event, WindowEvent::CloseRequested) {
                event_loop.exit();
            }
            return;
        };
        // The page checks for egui areas and text entry above it, so it can hear events first. A key it acts on (Tab to a
        // button, Enter to press it) stays with it; egui would otherwise move its own focus with the same key. A page
        // over egui keeps everything it takes.
        let page_over = GameUi::is_over_interface(&mut self.app);
        let page_took = running.game_ui.offer_event(&mut self.app, &running.window, &mut running.egui, &event);
        let page_kept = page_took && (page_over || matches!(event, WindowEvent::KeyboardInput { .. }));
        let egui_took = !page_kept && running.egui.on_window_event(&running.window, &event);
        let consumed = page_took || egui_took;

        match event {
            WindowEvent::CloseRequested if self.app.close_requested() => {
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                running.surface.resize(&running.gpu, size.width, size.height);
                running.renderer.resize(size.width, size.height, display_scale(&running.window));
                running.settle_display();
            }
            WindowEvent::ScaleFactorChanged {
                ..
            } => {
                let size = running.window.inner_size();
                running.renderer.resize(size.width, size.height, display_scale(&running.window));
                running.settle_display();
            }
            // A window moved to another display may have different headroom.
            WindowEvent::Moved(_) => running.settle_display(),
            WindowEvent::KeyboardInput {
                event,
                ..
            } => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                let name = key_code_name(code);
                let pressed = event.state == ElementState::Pressed;
                if pressed && !event.repeat && name == key::BACKQUOTE {
                    running.dev_tools.toggle_console();
                }
                // Escape closes an open development panel instead of reaching gameplay, and keys a development tool
                // claims (such as the post-processing pause shortcut) stay with that tool.
                let context = running.egui.context();
                if pressed && !event.repeat && name == key::ESCAPE && dock::close_open_panel(context) {
                    return;
                }
                let claimed = dock::key_claimed(context, &name);
                // Releases always reach gameplay so no key sticks; presses only when the UI is not typing.
                if !pressed || (!consumed && !claimed && !running.egui.wants_keyboard()) {
                    running.input.handle_key(&name, pressed);
                }
            }
            WindowEvent::MouseInput {
                state,
                button,
                ..
            } => {
                let pressed = state == ElementState::Pressed;
                if !pressed || !consumed {
                    running.input.handle_mouse_button(mouse_button_index(button), pressed);
                }
            }
            WindowEvent::MouseWheel {
                delta,
                ..
            } if !consumed => {
                // Windowing deltas move the content; the input manager's move the view, as browsers report them.
                let delta = match delta {
                    MouseScrollDelta::LineDelta(x, y) => joy_core::math::Vec2::new(x, y) * WHEEL_NOTCH_PIXELS,
                    MouseScrollDelta::PixelDelta(pixels) => {
                        let pixels = pixels.to_logical::<f32>(running.window.scale_factor());
                        joy_core::math::Vec2::new(pixels.x, pixels.y)
                    }
                };
                running.input.handle_scroll(-delta);
            }
            WindowEvent::CursorMoved {
                position,
                ..
            } => {
                let scale = running.window.scale_factor();
                running.input.handle_pointer_move(joy_core::math::Vec2::new(
                    (position.x / scale) as f32,
                    (position.y / scale) as f32,
                ));
            }
            WindowEvent::CursorLeft {
                ..
            } => running.input.handle_pointer_leave(),
            WindowEvent::Touch(touch) => {
                let scale = running.window.scale_factor();
                let position =
                    joy_core::math::Vec2::new((touch.location.x / scale) as f32, (touch.location.y / scale) as f32);
                // Touches that start on a UI widget belong to the UI until they end.
                if running.touches.route_to_gameplay(touch.id, touch.phase, consumed) {
                    match touch.phase {
                        TouchPhase::Started | TouchPhase::Moved => running.input.handle_touch(touch.id, Some(position)),
                        TouchPhase::Ended | TouchPhase::Cancelled => running.input.handle_touch(touch.id, None),
                    }
                }
            }
            WindowEvent::Focused(focused) => {
                running.input.set_focused(focused);
                // Losing focus releases a native pointer lock, like a browser does.
                if !focused && running.pointer_lock {
                    apply_pointer_lock(&running.window, false);
                    running.pointer_lock = false;
                }
            }
            WindowEvent::Occluded(occluded) => {
                // Hidden pages and minimized windows lose held input and must not catch up when shown again.
                running.clock.reset();
                running.ticker.reset();
                running.input.set_visible(!occluded);
                self.app.visibility_changed(!occluded);
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.frame(event_loop) {
                    self.fail(event_loop, ShellError::App(error.to_string()));
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _event_loop: &ActiveEventLoop, _device_id: DeviceId, event: DeviceEvent) {
        let Phase::Running(running) = &mut self.phase else {
            return;
        };
        // Raw motion keeps arriving at the screen edge, so locked pointers read it for mouse look.
        if let DeviceEvent::MouseMotion {
            delta,
        } = event
            && running.pointer_lock
        {
            let scale = running.window.scale_factor();
            running
                .input
                .handle_pointer_motion(joy_core::math::Vec2::new((delta.0 / scale) as f32, (delta.1 / scale) as f32));
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(target_arch = "wasm32")]
        self.poll_startup(event_loop);

        // Render continuously; presentation is paced by the display's vertical sync.
        if let Phase::Running(running) = &self.phase {
            running.window.request_redraw();
        }
        let _ = event_loop;
    }
}

impl<A: App> WindowedShell<A> {
    /// Create the renderer and UI for a started device, then call the app's start hook.
    fn finish_startup(&mut self, event_loop: &ActiveEventLoop, window: Arc<Window>, startup: Startup) {
        let Startup {
            gpu,
            mut surface,
        } = startup;
        // Browser canvases can be laid out while the device starts; adopt the current size.
        let size = window.inner_size();
        surface.resize(&gpu, size.width, size.height);
        let scale_factor = display_scale(&window);
        let display = surface.display_output(&gpu);
        let mut renderer = Renderer::new(&gpu, surface.view_format, self.options.renderer.clone());
        renderer.resize(size.width, size.height, scale_factor);
        renderer.set_display_output(display);
        let egui = EguiLayer::new(&gpu, &window, surface.view_format, display);
        let mut game_ui = GameUi::new(surface.view_format, display);
        // Before the first present, macOS reports only the headroom it grants windows without extended-range content;
        // say where it is headed so the startup line is not mistaken for the display's limit.
        match surface.potential_headroom(&gpu).filter(|potential| *potential > display.effective_headroom() + 0.05) {
            Some(potential) => log::info!(
                "{}: presenting {display}, rising toward {:.1}x as the display grants headroom",
                self.options.title,
                potential.min(MAX_DISPLAY_HEADROOM)
            ),
            None => log::info!("{}: presenting {display}", self.options.title),
        }

        let viewport = Viewport {
            logical_size: renderer.logical_size(),
            scale_factor,
        };
        let mut context = StartContext {
            capabilities: gpu.capabilities(),
            renderer: &mut renderer,
            viewport,
        };
        if let Err(error) = self.app.start(&mut context) {
            self.fail(event_loop, ShellError::App(error.to_string()));
            return;
        }
        // Compile the shading models' pipelines now, behind the loading screen, rather than in the first frames.
        renderer.warm_up_pipelines();
        game_ui.warm_up(&mut self.app, &gpu);

        self.phase = Phase::Running(Box::new(Running {
            egui,
            game_ui,
            renderer,
            surface,
            gpu,
            window: window.clone(),
            input: InputManager::new(self.options.input.clone()),
            gamepads: GamepadPoller::new(),
            dev_tools: DevTools::new(&self.options.title, self.options.development),
            clock: FrameClock::new(self.options.maximum_frame_seconds),
            ticker: FixedTicker::new(self.options.fixed_updates_per_second),
            requests: ShellRequests::default(),
            started: Instant::now(),
            next_display_poll: 0.0,
            display_settling_until: DISPLAY_SETTLE_SECONDS,
            pointer_lock: false,
            touches: TouchOwners::default(),
            #[cfg(target_arch = "wasm32")]
            first_frame_presented: false,
        }));
        window.request_redraw();
    }

    /// Move a finished browser startup into the running phase.
    #[cfg(target_arch = "wasm32")]
    fn poll_startup(&mut self, event_loop: &ActiveEventLoop) {
        let Phase::Starting(window, slot) = &self.phase else {
            return;
        };
        let Some(result) = slot.borrow_mut().take() else {
            return;
        };
        let window = window.clone();
        match result {
            Ok(startup) => self.finish_startup(event_loop, window, startup),
            Err(error) => self.fail(event_loop, ShellError::Graphics(error)),
        }
    }

    /// Run one frame's phases, render, UI, and presentation.
    fn frame(&mut self, event_loop: &ActiveEventLoop) -> AppResult {
        let Phase::Running(running) = &mut self.phase else {
            return Ok(());
        };
        let Running {
            egui,
            game_ui,
            renderer,
            surface,
            gpu,
            window,
            input,
            gamepads,
            dev_tools,
            clock,
            ticker,
            requests,
            started,
            next_display_poll,
            display_settling_until,
            pointer_lock,
            touches: _,
            #[cfg(target_arch = "wasm32")]
            first_frame_presented,
        } = &mut **running;
        let app = &mut self.app;

        if std::mem::take(&mut requests.reset_clock) {
            clock.reset();
            ticker.reset();
        }
        let (width, height) = renderer.physical_size();
        if width == 0 || height == 0 {
            // A minimized window, or a canvas the page has not laid out yet: nothing to draw and no time passes.
            clock.reset();
            ticker.reset();
            return Ok(());
        }
        // Measure the entire displayed frame separately from the renderer's potentially delayed GPU profile.
        // Nothing reads a clock or allocates for these intervals when profiling is off.
        let mut previous = renderer.profiling().then(Instant::now);
        let mut intervals = Vec::new();
        let mut completed = |label: &'static str| {
            if let Some(start) = &mut previous {
                let now = Instant::now();
                intervals.push((label, now.saturating_duration_since(*start).as_secs_f64() * 1000.0));
                *start = now;
            }
        };
        let mut time = clock.tick(started.elapsed().as_secs_f64());
        time.fixed_ticks = ticker.advance(time.elapsed_seconds);
        time.fixed_interpolation = ticker.interpolation();
        let display_poll = DisplayPoll {
            now_seconds: started.elapsed().as_secs_f64(),
            settling_until: *display_settling_until,
        };
        if let Some(display) = follow_display(surface, gpu, renderer, display_poll, next_display_poll) {
            egui.set_display_output(gpu, display);
            game_ui.set_display_output(gpu, display);
        }
        game_ui.begin_frame(app, time.time_seconds);
        // UI text entry suspends gameplay input, so typing into a field never drives the game.
        input.set_typing(egui.wants_keyboard() || game_ui.is_typing(app));
        input.set_gamepads(gamepads.poll());
        let lock_held = *pointer_lock && pointer_lock_held(window);
        input.set_pointer_locked(lock_held);
        input.update(f64::from(time.elapsed_seconds));
        let viewport = Viewport {
            logical_size: renderer.logical_size(),
            scale_factor: display_scale(window),
        };
        let mut frame = Frame {
            time,
            viewport,
            input,
            dev_tools,
            requests,
        };

        // Simulation-facing phases: intent, the fixed ticks this frame owes, then variable-rate simulation.
        app.input(&mut frame)?;
        completed("Display and input");
        for _ in 0..frame.time.fixed_ticks {
            app.fixed_update(&mut frame, ticker.next_tick())?;
        }
        completed("Fixed updates");
        app.simulation(&mut frame)?;
        completed("Simulation");
        app.presentation(&mut frame)?;

        completed("Presentation");
        // Acquire the presentation texture; transient surface states skip this frame's drawing.
        let texture = match surface.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture) | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                surface.reconfigure(gpu);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => return Ok(()),
            wgpu::CurrentSurfaceTexture::Validation => return Err("the presentation surface failed validation".into()),
        };
        let view = texture.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(surface.view_format),
            ..Default::default()
        });
        let mut encoder = gpu.device().create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("joy-engine frame"),
        });

        completed("Acquire and setup");
        // Render phase, on the shell's presentation clock.
        renderer.set_presentation_time(PresentationTime {
            time_seconds: time.time_seconds,
            elapsed_seconds: time.elapsed_seconds,
        });
        frame.dev_tools.apply_to_renderer(renderer);
        let mut target = RenderTarget {
            renderer,
            encoder: &mut encoder,
            output: &view,
            drawn: false,
        };
        app.render(&mut frame, &mut target)?;
        target.finish();
        completed("App render incl. renderer");
        let diagnostics = renderer.diagnostics();
        let profile = renderer.frame_profile();

        // The app's page over the scene, then immediate-mode UI over both, unless the page asks to be on top.
        let size = [surface.config.width, surface.config.height];
        let page_over = GameUi::is_over_interface(app);
        if !page_over {
            game_ui.paint(app, gpu, viewport, &mut encoder, &view, size);
        }
        egui.paint(gpu, window, &mut encoder, &view, size, |context| {
            app.ui(context, &mut frame);
            frame.dev_tools.ui(context, diagnostics, profile, viewport);
        });
        if page_over {
            game_ui.paint(app, gpu, viewport, &mut encoder, &view, size);
        }
        game_ui.apply_to_window(app, window, *pointer_lock);

        completed("HUD and dev tools");
        gpu.queue().submit([encoder.finish()]);
        window.pre_present_notify();
        gpu.queue().present(texture);

        #[cfg(target_arch = "wasm32")]
        if !*first_frame_presented {
            crate::web::mark_canvas_ready(window, gpu.capabilities().backend.label());
            *first_frame_presented = true;
        }

        completed("Submit and present");
        app.after_frame(&mut frame)?;
        completed("After frame");
        #[cfg(feature = "devtools")]
        frame.dev_tools.set_cpu_intervals(intervals);
        frame.dev_tools.frame(time.elapsed_seconds);
        // A browser may release the lock on its own (Escape), so a new request locks again even if the shell still
        // thinks it holds one.
        if let Some(locked) = frame.requests.pointer_lock.take()
            && (locked != *pointer_lock || (locked && !lock_held))
        {
            apply_pointer_lock(window, locked);
            *pointer_lock = locked;
        }
        if frame.requests.exit {
            event_loop.exit();
        }
        Ok(())
    }

    /// Stop the loop and make the failure visible.
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: ShellError) {
        log::error!("{}: {error}", self.options.title);
        #[cfg(target_arch = "wasm32")]
        crate::web::report_failure(&self.options.title, &error.to_string());
        self.phase = Phase::Failed;
        self.result = Err(error);
        if cfg!(not(target_arch = "wasm32")) {
            event_loop.exit();
        }
    }
}

/// When a frame reads the display: now, and until when its headroom is still settling (both seconds since startup).
#[derive(Clone, Copy, Debug)]
struct DisplayPoll {
    now_seconds: f64,
    settling_until: f64,
}

/// Read an HDR surface's display when its poll is due and hand a changed headroom or SDR white level to the renderer,
/// returning it for the UI layers: every [`DISPLAY_SETTLE_POLL_SECONDS`] while the headroom settles, then every
/// [`DISPLAY_POLL_SECONDS`]. Standard surfaces never change.
fn follow_display(
    surface: &ConfiguredSurface,
    gpu: &GpuContext,
    renderer: &mut Renderer,
    poll: DisplayPoll,
    next_poll: &mut f64,
) -> Option<DisplayOutput> {
    if !surface.encoding.is_extended() || poll.now_seconds < *next_poll {
        return None;
    }
    let interval =
        if poll.now_seconds < poll.settling_until { DISPLAY_SETTLE_POLL_SECONDS } else { DISPLAY_POLL_SECONDS };
    *next_poll = poll.now_seconds + interval;
    let display = surface.display_output(gpu);
    if display == renderer.display_output() {
        return None;
    }
    renderer.set_display_output(display);
    Some(display)
}

/// Create the GPU device for a window's surface.
async fn start_gpu(
    window: Arc<Window>,
    backend: BackendPreference,
    high_dynamic_range: bool,
) -> Result<Startup, RenderError> {
    let instance = GpuContext::create_instance(backend).await;
    let surface = instance.create_surface(window.clone()).map_err(|error| RenderError::Surface(error.to_string()))?;
    let gpu = GpuContext::new(instance, Some(&surface)).await?;
    let size = window.inner_size();
    let surface = ConfiguredSurface::new(&gpu, surface, size.width, size.height, high_dynamic_range)?;

    // Browsers without HDR canvases accept the extended configuration but present it clamped; standard output keeps
    // their highlights from clipping early.
    #[cfg(target_arch = "wasm32")]
    let surface = {
        let mut surface = surface;
        if surface.encoding.is_extended() && !crate::web::canvas_presents_extended_range(&window) {
            log::info!("This browser does not present HDR canvases; using standard dynamic range.");
            surface.fall_back_to_standard_range(&gpu)?;
        }
        surface
    };
    Ok(Startup {
        gpu,
        surface,
    })
}

/// Native window or browser canvas attributes.
fn window_attributes(options: &ShellOptions) -> winit::window::WindowAttributes {
    let attributes = Window::default_attributes().with_title(options.title.clone());

    // Browser canvases keep the size the page's CSS gives them; only native windows take the configured size.
    #[cfg(target_arch = "wasm32")]
    let attributes = {
        use winit::platform::web::WindowAttributesExtWebSys;
        attributes
            .with_canvas(crate::web::game_canvas(&options.canvas_id))
            .with_prevent_default(true)
            .with_focusable(true)
    };
    #[cfg(not(target_arch = "wasm32"))]
    let attributes =
        attributes.with_inner_size(winit::dpi::LogicalSize::new(options.window_size.0, options.window_size.1));
    attributes
}

/// Apply the browser's `?backend=` override.
fn resolve_backend(preference: BackendPreference) -> BackendPreference {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(value) = crate::web::query_parameter("backend") {
            return BackendPreference::from_query_value(Some(&value));
        }
    }
    preference
}

/// Lock (hide and capture) or release the pointer. Native platforms without a true lock confine the cursor to the window
/// instead; raw motion still arrives either way.
fn apply_pointer_lock(window: &Window, locked: bool) {
    if locked {
        let grabbed = window
            .set_cursor_grab(CursorGrabMode::Locked)
            .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined));
        if let Err(error) = grabbed {
            log::warn!("Pointer lock unavailable: {error}");
        }
    } else {
        let _ = window.set_cursor_grab(CursorGrabMode::None);
    }
    window.set_cursor_visible(!locked);
}

/// Whether the platform still holds a requested pointer lock: the page's lock element in browsers (which release it on
/// Escape), and always natively (focus loss releases it through the shell).
fn pointer_lock_held(window: &Window) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        crate::web::pointer_locked(window)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = window;
        true
    }
}

/// DOM-style mouse button index: 0 primary, 1 middle, 2 secondary.
fn mouse_button_index(button: MouseButton) -> u16 {
    match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
        MouseButton::Back => 3,
        MouseButton::Forward => 4,
        MouseButton::Other(index) => index,
    }
}

/// Route logs to stderr (native) or the console (browser).
fn init_logging() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = env_logger::Builder::from_env(
            env_logger::Env::default().default_filter_or("info,wgpu_core=warn,wgpu_hal=warn,naga=warn"),
        )
        .try_init();
    }
    #[cfg(target_arch = "wasm32")]
    crate::web::init_logging();
}

#[cfg(test)]
#[path = "shell.test.rs"]
mod tests;
