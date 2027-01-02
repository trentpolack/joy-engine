// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The shell's side of game UI: offers the app's page each window event before gameplay, and draws the page between the
//! scene and the app's egui areas, or over them for an application whose page asks for it.
//!
//! Without the `game-ui` feature `GameUi` is a stand-in that takes no input and draws nothing, so the shell has one
//! control path and games without a page pay no download cost for Ruin.

#[cfg(not(feature = "game-ui"))]
pub(crate) use disabled::GameUi;
#[cfg(feature = "game-ui")]
pub(crate) use enabled::GameUi;

#[cfg(feature = "game-ui")]
mod enabled {
    use std::collections::HashSet;

    use joy_game_ui::{
        GamePage,
        PageLayer,
    };
    use joy_renderer::{
        DisplayOutput,
        GpuContext,
    };
    use joy_ui::{
        EguiLayer,
        Viewport,
    };
    use winit::event::{
        ElementState,
        TouchPhase,
        WindowEvent,
    };
    use winit::window::Window;

    use crate::app::App;
    use crate::page_host::{
        PagePainter,
        PageRouter,
    };

    /// Runs the app's page for a shell. Owns only GPU state and pointer routing; the app owns the page.
    pub(crate) struct GameUi {
        painter: PagePainter,
        /// The mouse is over an egui area, which covers the page there.
        mouse_covered: bool,
        /// Touches that started on egui, which the page never hears about.
        covered_touches: HashSet<u64>,
        /// Input for pages over egui.
        router: PageRouter,
    }

    impl GameUi {
        /// Game UI for presentation views of `output_format` carrying `display`'s signal.
        pub(crate) fn new(output_format: wgpu::TextureFormat, display: DisplayOutput) -> Self {
            Self {
                painter: PagePainter::new(output_format, display),
                mouse_covered: false,
                covered_touches: HashSet::new(),
                router: PageRouter::default(),
            }
        }

        /// Compile the page shaders now if the app already shows a page, rather than in its first frame.
        pub(crate) fn warm_up(&mut self, app: &mut impl App, gpu: &GpuContext) {
            if app.game_page().is_some() {
                self.painter.warm_up(gpu);
            }
        }

        /// Follow a change in the display's SDR white level.
        pub(crate) fn set_display_output(&mut self, gpu: &GpuContext, display: DisplayOutput) {
            self.painter.set_display_output(gpu, display);
        }

        /// Something drawn over the page has the pointer. With `pressed`, it also took a press, which ends text entry in
        /// the page.
        #[cfg(feature = "devtools")]
        pub(crate) fn pointer_covered(app: &mut impl App, pressed: bool) {
            if let Some(page) = app.game_page() {
                page.pointer_leave();
                if pressed {
                    page.blur();
                }
            }
        }

        /// Whether the app shows a page that is drawn over its egui areas.
        pub(crate) fn is_over_interface(app: &mut impl App) -> bool {
            app.game_page().is_some_and(|page| page.layer() == PageLayer::OverInterface)
        }

        /// Offer `event` to the app's page; returns whether the page took it, so gameplay should not. When egui is
        /// drawn over the page, presses on its areas and keys it is typing with never reach the page; releases always
        /// do, so nothing stays held.
        pub(crate) fn offer_event(
            &mut self,
            app: &mut impl App,
            window: &Window,
            egui: &mut EguiLayer,
            event: &WindowEvent,
        ) -> bool {
            let Some(page) = app.game_page() else {
                return false;
            };
            if page.layer() == PageLayer::OverInterface {
                return self.offer_over(page, window, egui, event);
            }
            if self.covers(page, window, egui, event) {
                return false;
            }
            page.on_window_event(window, event)
        }

        /// [`offer_event`](Self::offer_event) for a page over egui.
        fn offer_over(
            &mut self,
            page: &mut GamePage,
            window: &Window,
            egui: &mut EguiLayer,
            event: &WindowEvent,
        ) -> bool {
            let kept = self.router.offer(page, window, event, egui.wants_keyboard());
            match event {
                WindowEvent::CursorMoved {
                    ..
                } if kept => egui.pointer_covered(window),
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    ..
                } if kept => egui.stop_typing(),
                _ => {}
            }
            kept
        }

        /// Whether egui keeps `event` from the page. Tests egui's areas at the event's own position, because its hover
        /// state still describes the previous one when a press arrives together with a jump.
        fn covers(&mut self, page: &mut GamePage, window: &Window, egui: &EguiLayer, event: &WindowEvent) -> bool {
            match event {
                WindowEvent::CursorMoved {
                    position,
                    ..
                } => {
                    let covered = egui.claims_press_at(window, position.x, position.y);
                    if covered && !self.mouse_covered {
                        page.pointer_leave();
                    }
                    self.mouse_covered = covered;
                    covered
                }
                WindowEvent::CursorLeft {
                    ..
                } => {
                    self.mouse_covered = false;
                    false
                }
                WindowEvent::MouseInput {
                    state,
                    ..
                } => self.mouse_covered && *state == ElementState::Pressed,
                WindowEvent::MouseWheel {
                    ..
                } => self.mouse_covered,
                WindowEvent::Touch(touch) => match touch.phase {
                    TouchPhase::Started => {
                        // A new touch is decided afresh, even when the platform reuses an identifier.
                        self.covered_touches.remove(&touch.id);
                        let covered = egui.claims_press_at(window, touch.location.x, touch.location.y);
                        if covered {
                            self.covered_touches.insert(touch.id);
                        }
                        covered
                    }
                    TouchPhase::Moved => self.covered_touches.contains(&touch.id),
                    TouchPhase::Ended | TouchPhase::Cancelled => self.covered_touches.remove(&touch.id),
                },
                WindowEvent::KeyboardInput {
                    event,
                    ..
                } => egui.wants_keyboard() && event.state == ElementState::Pressed,
                WindowEvent::Ime(_) => egui.wants_keyboard(),
                _ => false,
            }
        }

        /// Route a headless frame's egui `input` as [`offer_over`](Self::offer_over) routes window events: a page over
        /// egui hears each event first, and the ones it takes are removed.
        #[cfg(not(target_arch = "wasm32"))]
        pub(crate) fn offer_synthetic_input(
            &mut self,
            app: &mut impl App,
            context: &egui::Context,
            input: &mut egui::RawInput,
        ) {
            let Some(page) = app.game_page() else {
                return;
            };
            if page.layer() == PageLayer::UnderInterface {
                // Presses arrive through the shell's own calls; moves and scrolling come after egui.
                let over_egui = context.is_pointer_over_egui();
                input.events.retain(|event| match *event {
                    egui::Event::PointerMoved(position) => {
                        page.pointer_move(joy_core::math::Vec2::new(position.x, position.y));
                        true
                    }
                    egui::Event::MouseWheel {
                        delta,
                        ..
                    } => over_egui || !page.wheel(joy_core::math::Vec2::new(-delta.x, -delta.y)),
                    _ => true,
                });
                return;
            }
            let events = std::mem::take(&mut input.events);
            for event in events {
                let typing = context.egui_wants_keyboard_input();
                match self.router.offer_synthetic(page, &event, typing) {
                    Some(replacement) => {
                        if matches!(
                            event,
                            egui::Event::PointerButton {
                                pressed: true,
                                ..
                            }
                        ) {
                            context.memory_mut(egui::Memory::stop_text_input);
                        }
                        input.events.extend(replacement);
                    }
                    None => input.events.push(event),
                }
            }
        }

        /// Collect what the player did on the page since the last frame, before the app's input phase reads it.
        pub(crate) fn begin_frame(&mut self, app: &mut impl App, time_seconds: f64) {
            if let Some(page) = app.game_page() {
                page.begin_frame(time_seconds);
            }
        }

        /// Whether the player is typing into the page, so keys are not gameplay's.
        pub(crate) fn is_typing(app: &mut impl App) -> bool {
            app.game_page().is_some_and(|page| page.is_typing())
        }

        /// Draw the app's page over `output`.
        pub(crate) fn paint(
            &mut self,
            app: &mut impl App,
            gpu: &GpuContext,
            viewport: Viewport,
            encoder: &mut wgpu::CommandEncoder,
            output: &wgpu::TextureView,
            size_in_pixels: [u32; 2],
        ) {
            if let Some(page) = app.game_page() {
                self.painter.paint(page, gpu, viewport, encoder, output, size_in_pixels);
            }
        }

        /// Carry out what the page wants of its window: the cursor and text input, unless something over the page has them
        /// (`covered`), and links. `regained` says that it had them in the last frame. Call it after egui's own platform
        /// output.
        pub(crate) fn apply_to_window(
            &mut self,
            app: &mut impl App,
            window: &Window,
            pointer_locked: bool,
            covered: bool,
            regained: bool,
        ) {
            let Some(page) = app.game_page() else {
                return;
            };
            if !pointer_locked && !covered {
                page.show_cursor(window, regained);
            }
            for address in page.take_links() {
                #[cfg(target_arch = "wasm32")]
                crate::web::open_link(&address);
                #[cfg(not(target_arch = "wasm32"))]
                log::info!("Pages follow links only in browsers; ignoring {address}.");
            }
        }
    }
}

/// Game UI for builds without the feature: no page, no input, and nothing drawn.
#[cfg(not(feature = "game-ui"))]
mod disabled {
    use joy_renderer::{
        DisplayOutput,
        GpuContext,
    };
    use joy_ui::{
        EguiLayer,
        Viewport,
    };
    use winit::event::WindowEvent;
    use winit::window::Window;

    use crate::app::App;

    pub(crate) struct GameUi;

    impl GameUi {
        pub(crate) fn new(_output_format: wgpu::TextureFormat, _display: DisplayOutput) -> Self {
            Self
        }

        pub(crate) fn warm_up(&mut self, _app: &mut impl App, _gpu: &GpuContext) {}

        pub(crate) fn set_display_output(&mut self, _gpu: &GpuContext, _display: DisplayOutput) {}

        pub(crate) fn is_over_interface(_app: &mut impl App) -> bool {
            false
        }

        pub(crate) fn offer_event(
            &mut self,
            _app: &mut impl App,
            _window: &Window,
            _egui: &mut EguiLayer,
            _event: &WindowEvent,
        ) -> bool {
            false
        }

        #[cfg(not(target_arch = "wasm32"))]
        pub(crate) fn offer_synthetic_input(
            &mut self,
            _app: &mut impl App,
            _context: &egui::Context,
            _input: &mut egui::RawInput,
        ) {
        }

        pub(crate) fn begin_frame(&mut self, _app: &mut impl App, _time_seconds: f64) {}

        pub(crate) fn is_typing(_app: &mut impl App) -> bool {
            false
        }

        pub(crate) fn paint(
            &mut self,
            _app: &mut impl App,
            _gpu: &GpuContext,
            _viewport: Viewport,
            _encoder: &mut wgpu::CommandEncoder,
            _output: &wgpu::TextureView,
            _size_in_pixels: [u32; 2],
        ) {
        }

        pub(crate) fn apply_to_window(
            &mut self,
            _app: &mut impl App,
            _window: &Window,
            _pointer_locked: bool,
            _covered: bool,
            _regained: bool,
        ) {
        }
    }
}
