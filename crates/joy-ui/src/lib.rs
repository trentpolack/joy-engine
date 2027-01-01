// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Joy Engine UI: the egui layer drawn over the rendered scene on native windows and browser canvases, the Joy visual
//! [`theme`], [`hud_text`] for in-game text, [`hud_paint`] for the shapes game HUDs and menus share, and the display metrics ([`Viewport`], [`display_scale`]) that layout,
//! picking, and painting share. Browsers translate DOM input into egui events themselves, because egui-winit's pinned
//! release does not build for WebAssembly.
//! [`fonts`] holds the bundled typefaces. [`ui_layout`] connects native Taffy layout trees to measured text and stably
//! identified, clipped egui regions.

mod display;
mod egui_layer;
pub mod fonts;
pub mod hud_paint;
pub mod hud_text;
mod linear_composite;
pub mod theme;
#[cfg(test)]
mod theme_build;
pub mod ui_layout;
#[cfg(target_arch = "wasm32")]
mod web_input;

pub use display::{
    Viewport,
    display_scale,
};

// Driven by the application shell and headless runner each frame; an engine contract rather than game-facing API.
#[doc(hidden)]
pub use egui_layer::{
    EguiLayer,
    UiPainter,
};

// Shared with the game UI layer (`joy-game-ui`), which draws over the same presentation targets.
#[doc(hidden)]
pub use linear_composite::{
    INTERFACE_FORMAT,
    LinearComposite,
    clear_interface,
};
