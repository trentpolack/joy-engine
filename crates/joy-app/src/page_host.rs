// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! What the shell does for any page drawn over other layers: gives it first claim on input, and draws it.
//!
//! The shell has two such pages: the development tools' (see `dev_layer`), over everything, and the page of an
//! application that asks to be over its egui areas (see `game_ui`).

use std::collections::HashSet;

use joy_game_ui::{
    GamePage,
    GameUiLayer,
};
#[cfg(not(target_arch = "wasm32"))]
use joy_game_ui::{
    PageButton,
    PageModifiers,
};
use joy_renderer::{
    DisplayOutput,
    GpuContext,
};
use joy_ui::Viewport;
use winit::event::{
    ElementState,
    TouchPhase,
    WindowEvent,
};
use winit::window::Window;

use crate::pointer_owner::{
    PointerLayer,
    PointerOwner,
};

/// Routes input between a page and everything beneath it. The layer a gesture starts on keeps it until it ends.
#[derive(Default)]
pub(crate) struct PageRouter {
    /// The layer a mouse gesture belongs to.
    pointer: PointerOwner,
    /// Touches that started beneath the page, which it never hears about.
    beneath: HashSet<u64>,
}

impl PageRouter {
    /// Offer `event` to `page`; returns whether the page kept it, so nothing beneath should act on it. The page hears
    /// everything first, except a gesture that began beneath it and keys while `beneath_typing`.
    pub(crate) fn offer(
        &mut self,
        page: &mut GamePage,
        window: &Window,
        event: &WindowEvent,
        beneath_typing: bool,
    ) -> bool {
        match event {
            WindowEvent::CursorMoved {
                ..
            }
            | WindowEvent::MouseWheel {
                ..
            } => {
                if self.pointer.owner() == Some(PointerLayer::Beneath) {
                    return false;
                }
                page.on_window_event(window, event) || self.pointer.owner() == Some(PointerLayer::Page)
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            } => {
                // A press the page leaves still reaches it, to end text entry in its fields.
                let taken = self.pointer.owner() != Some(PointerLayer::Beneath) && page.on_window_event(window, event);
                self.pointer.press(taken) == PointerLayer::Page
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                ..
            } => {
                let owned = self.pointer.release() == PointerLayer::Page;
                if owned {
                    page.on_window_event(window, event);
                }
                owned
            }
            WindowEvent::Touch(touch) => {
                if touch.phase == TouchPhase::Started {
                    self.beneath.remove(&touch.id);
                } else if self.beneath.contains(&touch.id) {
                    return false;
                }
                let taken = page.on_window_event(window, event);
                if touch.phase == TouchPhase::Started && !taken {
                    self.beneath.insert(touch.id);
                }
                taken || touch.phase != TouchPhase::Started
            }
            WindowEvent::KeyboardInput {
                event: key,
                ..
            } if beneath_typing && key.state == ElementState::Pressed => false,
            WindowEvent::Ime(_) if beneath_typing => false,
            _ => page.on_window_event(window, event),
        }
    }

    /// [`offer`](Self::offer) for a headless frame's egui `event`: `None` leaves it to the layers beneath, and `Some`
    /// holds what they hear instead.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn offer_synthetic(
        &mut self,
        page: &mut GamePage,
        event: &egui::Event,
        beneath_typing: bool,
    ) -> Option<Option<egui::Event>> {
        let logical = |position: egui::Pos2| joy_core::math::Vec2::new(position.x, position.y);
        let held = |modifiers: egui::Modifiers| {
            PageModifiers::NONE
                .with_shift(modifiers.shift)
                .with_alt(modifiers.alt)
                .with_ctrl(modifiers.ctrl || modifiers.command)
        };
        match *event {
            egui::Event::PointerMoved(position) => {
                let beneath = self.pointer.owner() == Some(PointerLayer::Beneath);
                let taken = !beneath && page.pointer_move(logical(position));
                (taken || self.pointer.owner() == Some(PointerLayer::Page)).then_some(Some(egui::Event::PointerGone))
            }
            egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            } => {
                page.set_modifiers(held(modifiers));
                let button = match button {
                    egui::PointerButton::Secondary => PageButton::Secondary,
                    egui::PointerButton::Middle => PageButton::Middle,
                    _ => PageButton::Primary,
                };
                let layer = if pressed {
                    let beneath = self.pointer.owner() == Some(PointerLayer::Beneath);
                    let taken = !beneath && page.button_press(logical(pos), button);
                    self.pointer.press(taken)
                } else {
                    self.pointer.release()
                };
                if layer == PointerLayer::Beneath {
                    return None;
                }
                if !pressed {
                    page.button_release(logical(pos), button);
                }
                Some(None)
            }
            egui::Event::MouseWheel {
                delta,
                modifiers,
                ..
            } => {
                page.set_modifiers(held(modifiers));
                let beneath = self.pointer.owner() == Some(PointerLayer::Beneath);
                // egui's wheel deltas move the content; the page's move the view.
                (!beneath && page.wheel(joy_core::math::Vec2::new(-delta.x, -delta.y))).then_some(None)
            }
            egui::Event::Text(ref text) if !beneath_typing => page.type_text(text).then_some(None),
            egui::Event::Paste(ref text) if !beneath_typing => page.paste(text).then_some(None),
            egui::Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } if !beneath_typing => {
                page.key(&browser_key_name(key, modifiers.shift), pressed, held(modifiers)).then_some(None)
            }
            egui::Event::ModifiersChanged(modifiers) => {
                page.set_modifiers(held(modifiers));
                None
            }
            egui::Event::Zoom(scale) => {
                let beneath = self.pointer.owner() == Some(PointerLayer::Beneath);
                (!beneath && page.pinch(scale)).then_some(None)
            }
            _ => None,
        }
    }
}

/// Draws one page. Owns only GPU state.
pub(crate) struct PagePainter {
    output_format: wgpu::TextureFormat,
    display: DisplayOutput,
    /// Created for the first page shown, so an app without one compiles no page shaders.
    layer: Option<GameUiLayer>,
}

impl PagePainter {
    /// For presentation views of `output_format` carrying `display`'s signal.
    pub(crate) fn new(output_format: wgpu::TextureFormat, display: DisplayOutput) -> Self {
        Self {
            output_format,
            display,
            layer: None,
        }
    }

    /// Compile the page shaders, unless that is done.
    pub(crate) fn warm_up(&mut self, gpu: &GpuContext) -> &mut GameUiLayer {
        self.layer.get_or_insert_with(|| GameUiLayer::new(gpu, self.output_format, self.display))
    }

    /// Follow a change in the display's SDR white level.
    pub(crate) fn set_display_output(&mut self, gpu: &GpuContext, display: DisplayOutput) {
        self.display = display;
        if let Some(layer) = &mut self.layer {
            layer.set_display_output(gpu, display);
        }
    }

    /// Draw `page` over `output`.
    pub(crate) fn paint(
        &mut self,
        page: &mut GamePage,
        gpu: &GpuContext,
        viewport: Viewport,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        size_in_pixels: [u32; 2],
    ) {
        self.warm_up(gpu).paint(gpu, page, viewport, encoder, output, size_in_pixels);
    }
}

/// The name browsers give `key`: `ArrowLeft`, `Enter`, or the letter it types.
#[cfg(not(target_arch = "wasm32"))]
fn browser_key_name(key: egui::Key, shift: bool) -> String {
    match key {
        egui::Key::ArrowDown => "ArrowDown".to_owned(),
        egui::Key::ArrowLeft => "ArrowLeft".to_owned(),
        egui::Key::ArrowRight => "ArrowRight".to_owned(),
        egui::Key::ArrowUp => "ArrowUp".to_owned(),
        egui::Key::Space => " ".to_owned(),
        _ if key.name().len() == 1 && !shift => key.name().to_lowercase(),
        _ => key.name().to_owned(),
    }
}
