// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The Joy look that editors and development tools share: color palettes, type, and spacing.
//!
//! Edit `assets/ui/theme-default.json` for the Joy palette and typefaces, `theme-neutral-*.json` for the other palettes,
//! and `assets/ui/layout.json` for text sizes, spacing, and control heights. Cargo generates this module's constants
//! from those assets for every build; there is no runtime JSON loading.
//!
//! Style sheets read both as custom properties: [`Palette::style`] gives `--joy-color-*` for a palette, and
//! [`STYLE_TOKENS`] the `--joy-type-*`, `--joy-space-*`, and `--joy-control` measures. Code that picks colors itself
//! reads the active palette through [`colors`]. Games have looks of their own and use none of this.

use joy_core::color::Color;

// Cargo regenerates these values when any UI asset changes. No JSON parser ships in the UI runtime.
include!(concat!(env!("OUT_DIR"), "/ui_theme.rs"));

/// What style sheets call a palette's colors, before their names.
const COLOR_PROPERTY: &str = "--joy-color-";

thread_local! {
    // The palette editors on this thread draw with. UI runs on one thread per window, so a thread-local keeps
    // independent editors in tests from sharing a choice; it holds presentation state only, never gameplay.
    static ACTIVE_PALETTE: std::cell::Cell<Palette> = const { std::cell::Cell::new(palettes::JOY) };
}

/// The editor palette [`colors`] reads on this thread.
pub fn active_palette() -> Palette {
    ACTIVE_PALETTE.with(std::cell::Cell::get)
}

/// Draw editors on this thread with `palette` from their next frame on.
pub fn set_palette(palette: Palette) {
    ACTIVE_PALETTE.with(|active| active.set(palette));
}

/// The bundled palette named `name` (ignoring case), for restoring a saved choice.
pub fn palette_named(name: &str) -> Option<Palette> {
    palettes::ALL.into_iter().find(|palette| palette.name.eq_ignore_ascii_case(name))
}

impl Palette {
    /// The palette as style sheet declarations, such as `--joy-color-panel: #1b293d`, for an element's `style`.
    pub fn style(&self) -> String {
        let declaration =
            |(name, color): (&str, Color)| format!("{COLOR_PROPERTY}{}: {}", name.replace('_', "-"), color.to_hex());
        self.named_colors().into_iter().map(declaration).collect::<Vec<_>>().join("; ")
    }
}
