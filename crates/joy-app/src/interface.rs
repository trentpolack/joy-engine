// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The interface layers a shell draws over the scene: the app's page, and the development tools' page over that. Input
//! goes the other way, from the top layer down, and reaches gameplay only when neither kept it. The windowed shell and
//! the headless one share this, so tests press what players press.
//!
//! Without the `game-ui` feature `Interface` is a stand-in that takes no input and draws nothing, so the shell has one
//! control path and games without a page pay no download cost for Ruin.

#[cfg(not(feature = "game-ui"))]
pub(crate) use disabled::Interface;
#[cfg(feature = "game-ui")]
pub(crate) use enabled::Interface;

#[cfg(feature = "game-ui")]
mod enabled {
    use joy_core::math::Vec2;
    use joy_game_ui::GamePage;
    use joy_input::{
        KeyModifiers,
        KeyPress,
        key_code_name,
    };
    use joy_renderer::{
        DisplayOutput,
        GpuContext,
    };
    use joy_ui::Viewport;
    use winit::event::{
        ElementState,
        WindowEvent,
    };
    use winit::keyboard::PhysicalKey;
    use winit::window::{
        CursorIcon,
        Window,
    };

    use crate::app::App;
    use crate::development::DevTools;
    use crate::page_host::{
        PageHost,
        PageInput,
    };

    /// Who decides the window's cursor and input method.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum CursorOwner {
        /// The app's page, or nothing when it has none.
        App,
        /// The development tools' page.
        Tools,
        /// Nobody: the app hides the cursor, or has locked it.
        Hidden,
    }

    /// Runs the interface pages for a shell. Owns only routing and GPU state; the app and [`DevTools`] own the pages.
    pub(crate) struct Interface {
        app_page: PageHost,
        tools_page: PageHost,
        /// Where the mouse is, in logical pixels, while it is over the window.
        pointer: Option<Vec2>,
        cursor: CursorOwner,
    }

    impl Interface {
        /// For presentation views of `output_format` carrying `display`'s signal.
        pub(crate) fn new(output_format: wgpu::TextureFormat, display: DisplayOutput) -> Self {
            Self {
                app_page: PageHost::new(output_format, display),
                tools_page: PageHost::new(output_format, display),
                pointer: None,
                cursor: CursorOwner::App,
            }
        }

        /// Compile the page shaders now for the pages that already show, rather than in their first frame.
        pub(crate) fn warm_up(&mut self, app: &mut impl App, tools: &mut DevTools, gpu: &GpuContext) {
            if app.game_page().is_some() {
                self.app_page.warm_up(gpu);
            }
            if tools.page().is_some() {
                self.tools_page.warm_up(gpu);
            }
        }

        /// Follow a change in the display's SDR white level.
        pub(crate) fn set_display_output(&mut self, gpu: &GpuContext, display: DisplayOutput) {
            self.app_page.set_display_output(gpu, display);
            self.tools_page.set_display_output(gpu, display);
        }

        /// Offer `input` to the pages from the top down, each hearing it through `deliver`; returns whether one kept it,
        /// so gameplay should not act on it.
        pub(crate) fn offer(
            &mut self,
            app: &mut impl App,
            tools: &mut DevTools,
            input: PageInput<'_>,
            deliver: impl Fn(&mut GamePage) -> bool,
        ) -> bool {
            let app_typing = app.game_page().is_some_and(|page| page.is_typing());
            if input.is_press() {
                tools.pointer_pressed();
            }

            // The tools act on some keys themselves. Their page hears the rest only while it has a use for the keyboard,
            // and then keeps what it is typing or choosing with from the layers beneath.
            let mut tools_keep = false;
            let mut tools_hear = true;
            if let PageInput::KeyDown(press) = input {
                if tools.key(press, app_typing) {
                    return true;
                }
                tools_keep = tools.keeps_keys();
                tools_hear = tools.wants_keys();
            }
            if tools_hear
                && let Some(page) = tools.page()
                && self.tools_page.offer(page, input, app_typing, &deliver)
            {
                // What lies beneath the tools no longer has the pointer, nor the keyboard after a press on them.
                if let Some(beneath) = app.game_page()
                    && (input.is_press() || matches!(input, PageInput::PointerMove))
                {
                    beneath.pointer_leave();
                    if input.is_press() {
                        beneath.blur();
                    }
                }
                return true;
            }
            tools_keep || app.game_page().is_some_and(|page| self.app_page.offer(page, input, false, &deliver))
        }

        /// [`offer`](Self::offer) for a window event, with the `modifiers` held.
        pub(crate) fn offer_window_event(
            &mut self,
            app: &mut impl App,
            tools: &mut DevTools,
            modifiers: KeyModifiers,
            window: &Window,
            event: &WindowEvent,
        ) -> bool {
            let code;
            let input = match event {
                WindowEvent::CursorMoved {
                    position,
                    ..
                } => {
                    let position = position.to_logical::<f32>(window.scale_factor());
                    self.pointer = Some(Vec2::new(position.x, position.y));
                    PageInput::PointerMove
                }
                WindowEvent::CursorLeft {
                    ..
                } => {
                    self.pointer = None;
                    PageInput::Shared
                }
                WindowEvent::MouseWheel {
                    ..
                }
                | WindowEvent::PinchGesture {
                    ..
                } => PageInput::Scroll,
                WindowEvent::MouseInput {
                    state,
                    ..
                } => match state {
                    ElementState::Pressed => PageInput::ButtonDown,
                    ElementState::Released => PageInput::ButtonUp,
                },
                WindowEvent::Touch(touch) => PageInput::Touch {
                    id: touch.id,
                    phase: touch.phase,
                },
                WindowEvent::KeyboardInput {
                    event: key,
                    ..
                } => {
                    code = match key.physical_key {
                        PhysicalKey::Code(code) => key_code_name(code),
                        PhysicalKey::Unidentified(_) => String::new(),
                    };
                    match key.state {
                        ElementState::Pressed => PageInput::KeyDown(KeyPress {
                            code: &code,
                            repeat: key.repeat,
                            modifiers,
                        }),
                        ElementState::Released => PageInput::KeyUp,
                    }
                }
                WindowEvent::Ime(_) => PageInput::Text,
                _ => PageInput::Shared,
            };
            self.offer(app, tools, input, |page| page.on_window_event(window, event))
        }

        /// Collect what the player did on the pages since the last frame, before the app's input phase reads it.
        pub(crate) fn begin_frame(app: &mut impl App, tools: &mut DevTools, time_seconds: f64) {
            if let Some(page) = app.game_page() {
                page.begin_frame(time_seconds);
            }
            tools.begin_frame(time_seconds);
        }

        /// Whether someone is typing into a page, so keys are not gameplay's.
        pub(crate) fn is_typing(app: &mut impl App, tools: &DevTools) -> bool {
            tools.is_typing() || app.game_page().is_some_and(|page| page.is_typing())
        }

        /// Draw the pages over `output`, the app's first.
        pub(crate) fn paint(
            &mut self,
            app: &mut impl App,
            tools: &mut DevTools,
            gpu: &GpuContext,
            viewport: Viewport,
            encoder: &mut wgpu::CommandEncoder,
            output: &wgpu::TextureView,
        ) {
            if let Some(page) = app.game_page() {
                self.app_page.paint(page, gpu, viewport, encoder, output);
            }
            if let Some(page) = tools.page() {
                self.tools_page.paint(page, gpu, viewport, encoder, output);
            }
        }

        /// Carry out what the pages want of their window: the cursor and text input, of whichever page has them, and
        /// links. While the pointer is not over the tools, the app can hide the cursor (`hidden`) or lock it (`locked`).
        pub(crate) fn apply_to_window(
            &mut self,
            app: &mut impl App,
            tools: &mut DevTools,
            window: &Window,
            locked: bool,
            hidden: bool,
        ) {
            let over_tools = !locked && self.pointer.is_some_and(|pointer| tools.covers(pointer));
            let owner = match (over_tools || tools.is_typing(), locked || hidden) {
                (true, _) => CursorOwner::Tools,
                (false, true) => CursorOwner::Hidden,
                (false, false) => CursorOwner::App,
            };
            let gained = std::mem::replace(&mut self.cursor, owner) != owner;
            if gained && !locked {
                window.set_cursor(CursorIcon::Default);
                window.set_cursor_visible(owner != CursorOwner::Hidden);
                window.set_ime_allowed(false);
            }
            let page = match owner {
                CursorOwner::App => app.game_page(),
                CursorOwner::Tools => tools.page(),
                CursorOwner::Hidden => None,
            };
            if let Some(page) = page {
                page.show_cursor(window, gained);
            }

            for address in app.game_page().map(GamePage::take_links).unwrap_or_default() {
                #[cfg(target_arch = "wasm32")]
                crate::web::open_link(&address);
                #[cfg(not(target_arch = "wasm32"))]
                log::info!("Pages follow links only in browsers; ignoring {address}.");
            }
        }
    }
}

/// The interface of builds without the feature: no pages, no input, and nothing drawn but the cursor.
#[cfg(not(feature = "game-ui"))]
mod disabled {
    use joy_input::KeyModifiers;
    use joy_renderer::{
        DisplayOutput,
        GpuContext,
    };
    use joy_ui::Viewport;
    use winit::event::WindowEvent;
    use winit::window::Window;

    use crate::app::App;
    use crate::development::DevTools;

    pub(crate) struct Interface {
        cursor_hidden: bool,
    }

    impl Interface {
        pub(crate) fn new(_output_format: wgpu::TextureFormat, _display: DisplayOutput) -> Self {
            Self {
                cursor_hidden: false,
            }
        }

        pub(crate) fn warm_up(&mut self, _app: &mut impl App, _tools: &mut DevTools, _gpu: &GpuContext) {}

        pub(crate) fn set_display_output(&mut self, _gpu: &GpuContext, _display: DisplayOutput) {}

        pub(crate) fn offer_window_event(
            &mut self,
            _app: &mut impl App,
            _tools: &mut DevTools,
            _modifiers: KeyModifiers,
            _window: &Window,
            _event: &WindowEvent,
        ) -> bool {
            false
        }

        pub(crate) fn begin_frame(_app: &mut impl App, _tools: &mut DevTools, _time_seconds: f64) {}

        pub(crate) fn is_typing(_app: &mut impl App, _tools: &DevTools) -> bool {
            false
        }

        pub(crate) fn paint(
            &mut self,
            _app: &mut impl App,
            _tools: &mut DevTools,
            _gpu: &GpuContext,
            _viewport: Viewport,
            _encoder: &mut wgpu::CommandEncoder,
            _output: &wgpu::TextureView,
        ) {
        }

        pub(crate) fn apply_to_window(
            &mut self,
            _app: &mut impl App,
            _tools: &mut DevTools,
            window: &Window,
            locked: bool,
            hidden: bool,
        ) {
            if !locked && (std::mem::replace(&mut self.cursor_hidden, hidden) != hidden) {
                window.set_cursor_visible(!hidden);
            }
        }
    }
}
