// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Joy Engine UI: what every interface shares before it is a page. [`fonts`] holds the bundled typefaces, [`theme`] the
//! look of the editors and development tools, and [`Viewport`] and [`display_scale`] the display metrics that layout,
//! picking, and painting agree on. Interfaces themselves are pages (`joy-game-ui`).

mod display;
pub mod fonts;
mod linear_composite;
mod platform;
pub mod theme;
#[cfg(test)]
mod theme_build;
#[cfg(target_arch = "wasm32")]
mod web_paste;

pub use display::{
    Viewport,
    display_scale,
};
pub use platform::is_apple_platform;

// How the page layer (`joy-game-ui`) draws into extended-range presentation targets.
#[doc(hidden)]
pub use linear_composite::{
    INTERFACE_FORMAT,
    LinearComposite,
    clear_interface,
};

// The browser clipboard for the fields of pages.
#[cfg(target_arch = "wasm32")]
#[doc(hidden)]
pub use web_paste::{
    PasteListener,
    write_clipboard,
};
