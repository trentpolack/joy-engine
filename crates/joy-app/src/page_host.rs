// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! What the shell does for each page it shows: gives it first claim on input over everything beneath it, and draws it.

use std::collections::HashSet;

use joy_game_ui::{
    GamePage,
    GameUiLayer,
};
use joy_input::KeyPress;
use joy_renderer::{
    DisplayOutput,
    GpuContext,
};
use joy_ui::Viewport;
use winit::event::TouchPhase;

use crate::pointer_owner::{
    PointerLayer,
    PointerOwner,
};

/// The kinds of input that layers compete for.
#[derive(Clone, Copy, Debug)]
pub(crate) enum PageInput<'a> {
    /// The mouse moved.
    PointerMove,
    /// The wheel turned, or the fingers on a trackpad pinched.
    Scroll,
    /// A mouse button went down.
    ButtonDown,
    /// A mouse button came up.
    ButtonUp,
    /// A finger did something.
    Touch {
        /// Which finger, while it is down.
        id: u64,
        /// What it did.
        phase: TouchPhase,
    },
    /// A key went down.
    KeyDown(KeyPress<'a>),
    /// A key came up.
    KeyUp,
    /// Text arrived from an input method, a test, or the clipboard.
    Text,
    /// What every layer hears, such as the window losing the keyboard.
    Shared,
}

impl PageInput<'_> {
    /// Whether it starts a gesture.
    pub(crate) fn is_press(self) -> bool {
        matches!(
            self,
            Self::ButtonDown
                | Self::Touch {
                    phase: TouchPhase::Started,
                    ..
                }
        )
    }
}

/// Runs one page for a shell: routes input between it and everything beneath it, and draws it. Owns only routing and GPU
/// state.
pub(crate) struct PageHost {
    /// The layer a mouse gesture belongs to, which keeps it until the gesture ends.
    pointer: PointerOwner,
    /// Touches that started beneath the page, which it never hears about.
    beneath: HashSet<u64>,
    output_format: wgpu::TextureFormat,
    display: DisplayOutput,
    /// Created for the first page shown, so an app without one compiles no page shaders.
    layer: Option<GameUiLayer>,
}

impl PageHost {
    /// For presentation views of `output_format` carrying `display`'s signal.
    pub(crate) fn new(output_format: wgpu::TextureFormat, display: DisplayOutput) -> Self {
        Self {
            pointer: PointerOwner::default(),
            beneath: HashSet::new(),
            output_format,
            display,
            layer: None,
        }
    }

    /// Offer `input` to `page`, which hears it through `deliver`; returns whether the page kept it, so nothing beneath
    /// should act on it. The page hears everything first, except a gesture that began beneath it and keys while something
    /// beneath is being typed in (`beneath_typing`).
    pub(crate) fn offer(
        &mut self,
        page: &mut GamePage,
        input: PageInput<'_>,
        beneath_typing: bool,
        deliver: impl FnOnce(&mut GamePage) -> bool,
    ) -> bool {
        let is_beneath = self.pointer.owner() == Some(PointerLayer::Beneath);
        match input {
            PageInput::PointerMove | PageInput::Scroll => {
                !is_beneath && (deliver(page) || (self.pointer.owner() == Some(PointerLayer::Page)))
            }
            PageInput::ButtonDown => {
                // A press the page leaves still reaches it, to end text entry in its fields.
                let taken = !is_beneath && deliver(page);
                self.pointer.press(taken) == PointerLayer::Page
            }
            PageInput::ButtonUp => {
                let owned = self.pointer.release() == PointerLayer::Page;
                if owned {
                    deliver(page);
                }
                owned
            }
            PageInput::Touch {
                id,
                phase,
            } => {
                let starts = phase == TouchPhase::Started;
                if starts {
                    // A new touch is decided afresh, even when the platform reuses an identifier.
                    self.beneath.remove(&id);
                } else if self.beneath.contains(&id) {
                    return false;
                }
                let taken = deliver(page);
                if starts && !taken {
                    self.beneath.insert(id);
                }
                taken || !starts
            }
            PageInput::KeyDown(_) | PageInput::Text if beneath_typing => false,
            PageInput::KeyDown(_) | PageInput::Text => deliver(page),
            // No key stays held beneath because a page heard it come up.
            PageInput::KeyUp | PageInput::Shared => {
                deliver(page);
                false
            }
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
    ) {
        let size = output.texture().size();
        self.warm_up(gpu).paint(gpu, page, viewport, encoder, output, [size.width, size.height]);
    }
}
