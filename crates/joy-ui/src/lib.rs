// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Joy Engine UI: the egui layer drawn over the rendered scene on native windows and browser canvases, the Joy visual
//! [`theme`], and the display metrics ([`Viewport`], [`display_scale`]) that layout, picking, and painting share. Every
//! interface in this repository is a page (`joy-game-ui`); egui still reads input for editors' shortcuts.
//! Browsers translate DOM input into egui events themselves, because egui-winit's pinned release does not build for
//! WebAssembly. [`fonts`] holds the bundled typefaces.

mod display;
mod egui_layer;
pub mod fonts;
mod linear_composite;
pub mod theme;
#[cfg(test)]
mod theme_build;
#[cfg(target_arch = "wasm32")]
mod web_input;
#[cfg(target_arch = "wasm32")]
mod web_paste;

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

/// Whether the program runs on an Apple platform, in a browser or not, where ⌘ is the key that Ctrl is elsewhere.
pub fn is_apple_platform() -> bool {
    #[cfg(target_arch = "wasm32")]
    return web_input::apple_platform();
    #[cfg(not(target_arch = "wasm32"))]
    return cfg!(target_vendor = "apple");
}

// The browser clipboard for the game UI layer's fields.
#[cfg(target_arch = "wasm32")]
#[doc(hidden)]
pub use web_paste::{
    PasteListener,
    write_clipboard,
};
