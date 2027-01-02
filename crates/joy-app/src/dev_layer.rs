// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The shell's side of the development tools: offers their page input before anything else hears it, and draws it over
//! everything.
//!
//! Without the `devtools` feature `DevLayer` is a stand-in that takes no input and draws nothing, so the shell has one
//! control path and production builds carry no development UI.

#[cfg(not(feature = "devtools"))]
pub(crate) use disabled::DevLayer;
#[cfg(feature = "devtools")]
pub(crate) use enabled::DevLayer;

#[cfg(feature = "devtools")]
mod enabled {
    use joy_devtools::DevKey;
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
    use winit::keyboard::{
        ModifiersState,
        PhysicalKey,
    };
    use winit::window::{
        CursorIcon,
        Window,
    };

    use crate::app::App;
    use crate::development::DevTools;
    use crate::game_ui::GameUi;
    use crate::page_host::{
        PagePainter,
        PageRouter,
    };

    /// Runs the development tools' page for a shell. Owns only GPU state and routing; [`DevTools`] owns the page.
    pub(crate) struct DevLayer {
        painter: PagePainter,
        router: PageRouter,
        modifiers: ModifiersState,
        /// Where the mouse is, in logical pixels, while it is over the window.
        pointer: Option<joy_core::math::Vec2>,
        /// The tools' page has the window's cursor and input method.
        holds_window: bool,
    }

    impl DevLayer {
        /// For presentation views of `output_format` carrying `display`'s signal.
        pub(crate) fn new(output_format: wgpu::TextureFormat, display: DisplayOutput) -> Self {
            Self {
                painter: PagePainter::new(output_format, display),
                router: PageRouter::default(),
                modifiers: ModifiersState::empty(),
                pointer: None,
                holds_window: false,
            }
        }

        /// Compile the page shaders now if the tools are enabled, rather than in their first frame.
        pub(crate) fn warm_up(&mut self, tools: &DevTools, gpu: &GpuContext) {
            if tools.enabled() {
                self.painter.warm_up(gpu);
            }
        }

        /// Follow a change in the display's SDR white level.
        pub(crate) fn set_display_output(&mut self, gpu: &GpuContext, display: DisplayOutput) {
            self.painter.set_display_output(gpu, display);
        }

        /// Offer `event` to the tools; returns whether they kept it, so nothing beneath should act on it. Keys coming up
        /// are never kept, so none stays held beneath.
        pub(crate) fn offer_event(
            &mut self,
            tools: &mut DevTools,
            app: &mut impl App,
            window: &Window,
            egui: &mut EguiLayer,
            event: &WindowEvent,
        ) -> bool {
            if !tools.enabled() {
                return false;
            }
            let beneath_typing = egui.wants_keyboard() || GameUi::is_typing(app);
            let keeps_keys = tools.keeps_keys();
            match event {
                WindowEvent::ModifiersChanged(held) => self.modifiers = held.state(),
                WindowEvent::CursorMoved {
                    position,
                    ..
                } => {
                    let position = position.to_logical::<f32>(window.scale_factor());
                    self.pointer = Some(joy_core::math::Vec2::new(position.x, position.y));
                }
                WindowEvent::CursorLeft {
                    ..
                } => self.pointer = None,
                WindowEvent::KeyboardInput {
                    event: input,
                    ..
                } if input.state == ElementState::Pressed => {
                    if let PhysicalKey::Code(code) = input.physical_key {
                        let press = DevKey {
                            code: &joy_input::key_code_name(code),
                            repeat: input.repeat,
                            shift: self.modifiers.shift_key(),
                            alt: self.modifiers.alt_key(),
                            command: self.modifiers.control_key() || self.modifiers.super_key(),
                        };
                        if tools.key(press, beneath_typing) {
                            return true;
                        }
                    }
                    if !tools.wants_keys() {
                        return false;
                    }
                }
                _ => {}
            }

            let pressed = is_press(event);
            if pressed {
                tools.pointer_pressed();
            }
            let Some(page) = tools.page() else {
                return false;
            };
            let kept = self.router.offer(page, window, event, beneath_typing);
            if kept && (pressed || matches!(event, WindowEvent::CursorMoved { .. })) {
                egui.pointer_covered(window);
                GameUi::pointer_covered(app, pressed);
                if pressed {
                    egui.stop_typing();
                }
            }
            match event {
                WindowEvent::KeyboardInput {
                    event: input,
                    ..
                } => (input.state == ElementState::Pressed) && (kept || keeps_keys),
                _ => kept,
            }
        }

        /// Route a headless frame's egui `input` as [`offer_event`](Self::offer_event) routes window events; what the
        /// tools keep is removed.
        #[cfg(not(target_arch = "wasm32"))]
        pub(crate) fn offer_synthetic_input(
            &mut self,
            tools: &mut DevTools,
            app: &mut impl App,
            context: &egui::Context,
            input: &mut egui::RawInput,
        ) {
            if !tools.enabled() {
                return;
            }
            let events = std::mem::take(&mut input.events);
            for event in events {
                let beneath_typing = context.egui_wants_keyboard_input() || GameUi::is_typing(app);
                let keeps_keys = tools.keeps_keys()
                    && matches!(
                        event,
                        egui::Event::Key {
                            pressed: true,
                            ..
                        }
                    );
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } = event
                {
                    let press = DevKey {
                        code: &synthetic_code(key),
                        repeat,
                        shift: modifiers.shift,
                        alt: modifiers.alt,
                        command: modifiers.ctrl || modifiers.command,
                    };
                    if tools.key(press, beneath_typing) {
                        continue;
                    }
                    if !tools.wants_keys() {
                        input.events.push(event);
                        continue;
                    }
                }
                let pressed = matches!(
                    event,
                    egui::Event::PointerButton {
                        pressed: true,
                        ..
                    }
                );
                if pressed {
                    tools.pointer_pressed();
                }
                let routed = tools.page().and_then(|page| self.router.offer_synthetic(page, &event, beneath_typing));
                match routed {
                    Some(replacement) => {
                        if pressed || matches!(event, egui::Event::PointerMoved(_)) {
                            GameUi::pointer_covered(app, pressed);
                        }
                        input.events.extend(replacement);
                    }
                    None if keeps_keys => {}
                    None => input.events.push(event),
                }
            }
        }

        /// Draw the tools' page over `output`.
        pub(crate) fn paint(
            &mut self,
            tools: &mut DevTools,
            gpu: &GpuContext,
            viewport: Viewport,
            encoder: &mut wgpu::CommandEncoder,
            output: &wgpu::TextureView,
            size_in_pixels: [u32; 2],
        ) {
            if let Some(page) = tools.page() {
                self.painter.paint(page, gpu, viewport, encoder, output, size_in_pixels);
            }
        }

        /// Give the window's cursor and input method to the tools' page while the pointer is over it or someone types in
        /// it, and to the app's page `game_ui` otherwise. Call it after egui's own platform output.
        pub(crate) fn apply_to_window(
            &mut self,
            tools: &mut DevTools,
            app: &mut impl App,
            game_ui: &mut GameUi,
            window: &Window,
            pointer_locked: bool,
        ) {
            let over = !pointer_locked && self.pointer.is_some_and(|pointer| tools.covers(pointer));
            let holds = over || tools.is_typing();
            let changed = std::mem::replace(&mut self.holds_window, holds) != holds;
            if let Some(page) = tools.page().filter(|_| holds) {
                page.show_cursor(window, changed);
            } else if changed {
                // Without a page of its own, the app gets the plain cursor back.
                window.set_cursor(CursorIcon::Default);
                window.set_ime_allowed(false);
            }
            game_ui.apply_to_window(app, window, pointer_locked, holds, changed);
        }
    }

    /// Whether `event` starts a gesture.
    fn is_press(event: &WindowEvent) -> bool {
        match event {
            WindowEvent::MouseInput {
                state,
                ..
            } => *state == ElementState::Pressed,
            WindowEvent::Touch(touch) => touch.phase == TouchPhase::Started,
            _ => false,
        }
    }

    /// The DOM `KeyboardEvent.code` name of `key` on a US keyboard, for synthetic input.
    #[cfg(not(target_arch = "wasm32"))]
    fn synthetic_code(key: egui::Key) -> String {
        let name = key.name();
        match key {
            egui::Key::ArrowDown => joy_input::key::ARROW_DOWN.to_owned(),
            egui::Key::ArrowLeft => joy_input::key::ARROW_LEFT.to_owned(),
            egui::Key::ArrowRight => joy_input::key::ARROW_RIGHT.to_owned(),
            egui::Key::ArrowUp => joy_input::key::ARROW_UP.to_owned(),
            _ if name.len() == 1 && name.starts_with(|letter: char| letter.is_ascii_alphabetic()) => {
                format!("Key{name}")
            }
            _ => name.to_owned(),
        }
    }
}

/// The development layer of builds without the tools: no page, no input, and nothing drawn.
#[cfg(not(feature = "devtools"))]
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
    use crate::development::DevTools;
    use crate::game_ui::GameUi;

    pub(crate) struct DevLayer;

    impl DevLayer {
        pub(crate) fn new(_output_format: wgpu::TextureFormat, _display: DisplayOutput) -> Self {
            Self
        }

        pub(crate) fn warm_up(&mut self, _tools: &DevTools, _gpu: &GpuContext) {}

        pub(crate) fn set_display_output(&mut self, _gpu: &GpuContext, _display: DisplayOutput) {}

        pub(crate) fn offer_event(
            &mut self,
            _tools: &mut DevTools,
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
            _tools: &mut DevTools,
            _app: &mut impl App,
            _context: &egui::Context,
            _input: &mut egui::RawInput,
        ) {
        }

        pub(crate) fn paint(
            &mut self,
            _tools: &mut DevTools,
            _gpu: &GpuContext,
            _viewport: Viewport,
            _encoder: &mut wgpu::CommandEncoder,
            _output: &wgpu::TextureView,
            _size_in_pixels: [u32; 2],
        ) {
        }

        pub(crate) fn apply_to_window(
            &mut self,
            _tools: &mut DevTools,
            app: &mut impl App,
            game_ui: &mut GameUi,
            window: &Window,
            pointer_locked: bool,
        ) {
            game_ui.apply_to_window(app, window, pointer_locked, false, false);
        }
    }
}
