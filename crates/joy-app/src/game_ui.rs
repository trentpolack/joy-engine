// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The shell's side of game UI: offers the app's page each window event before gameplay, and draws the page between the
//! scene and the egui development tools.
//!
//! Without the `game-ui` feature `GameUi` is a stand-in that takes no input and draws nothing, so the shell has one
//! control path and games that keep their HUDs on egui pay no download cost for Ruin.

#[cfg(not(feature = "game-ui"))]
pub(crate) use disabled::GameUi;
#[cfg(feature = "game-ui")]
pub(crate) use enabled::GameUi;

#[cfg(feature = "game-ui")]
mod enabled {
    use std::collections::HashSet;

    use joy_game_ui::{
        GamePage,
        GameUiLayer,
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

    /// Runs the app's page for a shell. Owns only GPU state and pointer routing; the app owns the page.
    pub(crate) struct GameUi {
        output_format: wgpu::TextureFormat,
        display: DisplayOutput,
        /// Created for the first page the app shows, so an app without one compiles no page shaders.
        layer: Option<GameUiLayer>,
        /// The mouse is over an egui area, which covers the page there.
        mouse_covered: bool,
        /// Touches that started on egui, which the page never hears about.
        covered_touches: HashSet<u64>,
    }

    impl GameUi {
        /// Game UI for presentation views of `output_format` carrying `display`'s signal.
        pub(crate) fn new(output_format: wgpu::TextureFormat, display: DisplayOutput) -> Self {
            Self {
                output_format,
                display,
                layer: None,
                mouse_covered: false,
                covered_touches: HashSet::new(),
            }
        }

        /// Compile the page shaders now if the app already shows a page, rather than in its first frame.
        pub(crate) fn warm_up(&mut self, app: &mut impl App, gpu: &GpuContext) {
            if app.game_page().is_some() {
                self.ensure_layer(gpu);
            }
        }

        fn ensure_layer(&mut self, gpu: &GpuContext) -> &mut GameUiLayer {
            self.layer.get_or_insert_with(|| GameUiLayer::new(gpu, self.output_format, self.display))
        }

        /// Follow a change in the display's SDR white level.
        pub(crate) fn set_display_output(&mut self, gpu: &GpuContext, display: DisplayOutput) {
            self.display = display;
            if let Some(layer) = &mut self.layer {
                layer.set_display_output(gpu, display);
            }
        }

        /// Offer `event` to the app's page; returns whether the page took it, so gameplay should not. egui is drawn
        /// over the page, so presses on its areas and keys it is typing with never reach the page; releases always do,
        /// so nothing stays held.
        pub(crate) fn offer_event(
            &mut self,
            app: &mut impl App,
            window: &Window,
            egui: &EguiLayer,
            event: &WindowEvent,
        ) -> bool {
            let Some(page) = app.game_page() else {
                return false;
            };
            if self.covers(page, window, egui, event) {
                return false;
            }
            page.on_window_event(window, event)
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

        /// Collect what the player did on the page since the last frame, before the app's input phase reads it.
        pub(crate) fn begin_frame(&mut self, app: &mut impl App, time_seconds: f64) {
            if let Some(page) = app.game_page() {
                page.begin_frame(time_seconds);
            }
        }

        /// Whether the player is typing into the page, so keys are not gameplay's.
        pub(crate) fn is_typing(&self, app: &mut impl App) -> bool {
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
                self.ensure_layer(gpu).paint(gpu, page, viewport, encoder, output, size_in_pixels);
            }
        }

        /// Carry out what the page wants of its window: the cursor, text input, and links. Call it after egui's own
        /// platform output.
        pub(crate) fn apply_to_window(&mut self, app: &mut impl App, window: &Window, pointer_locked: bool) {
            let Some(page) = app.game_page() else {
                return;
            };
            if !pointer_locked {
                page.show_cursor(window);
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

        pub(crate) fn offer_event(
            &mut self,
            _app: &mut impl App,
            _window: &Window,
            _egui: &EguiLayer,
            _event: &WindowEvent,
        ) -> bool {
            false
        }

        pub(crate) fn begin_frame(&mut self, _app: &mut impl App, _time_seconds: f64) {}

        pub(crate) fn is_typing(&self, _app: &mut impl App) -> bool {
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

        pub(crate) fn apply_to_window(&mut self, _app: &mut impl App, _window: &Window, _pointer_locked: bool) {}
    }
}
