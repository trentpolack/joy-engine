// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The development hooks every build keeps: the tools the shell hands each frame
//! ([`Frame::dev_tools`](crate::Frame::dev_tools)).
//!
//! With the `devtools` feature these are `joy-devtools`' statistics, console, and dock of CONFIG and JOY-EDITOR panels.
//! Without it, which is how release and browser production builds compile, `DevTools` is an inert stand-in that stores and
//! draws nothing, so games publish diagnostics and lay out their HUDs without `#[cfg]` and production binaries carry no
//! development UI. Anything beyond publishing values and asking what room the tools take (the console, editors, and
//! panels) is reached through `joy_engine::development`, which exists only with the feature.

#[cfg(feature = "devtools")]
pub use joy_devtools::DevTools;

#[cfg(not(feature = "devtools"))]
pub use production::DevTools;

/// Production builds' development hooks: the same calls the shell and games make, doing nothing.
#[cfg(not(feature = "devtools"))]
mod production {
    use joy_core::math::Vec2;
    use joy_renderer::{
        FrameProfile,
        Renderer,
        RendererDiagnostics,
    };
    use joy_ui::Viewport;

    /// The development tools of a build without them: never enabled, and published values are dropped.
    pub struct DevTools {
        // Constructed only by the shell.
        _private: (),
    }

    impl DevTools {
        /// The tools the shell creates; development flags have nothing to enable here.
        pub(crate) fn new(_title: &str, _enabled: bool) -> Self {
            Self {
                _private: (),
            }
        }

        /// Always false: this build has no development tools.
        pub fn enabled(&self) -> bool {
            false
        }

        /// Accept a diagnostic value for the statistics this build does not have.
        pub fn set(&mut self, _key: &str, _value: impl Into<String>) {}

        /// Development messages stay silent in production.
        pub fn log(&self, _message: &str) {}

        /// Always zero: this build has no dock to keep clear of.
        pub fn dock_height(&self) -> f32 {
            0.0
        }

        /// Accept the height of a bar for the dock this build does not have.
        pub fn set_bottom_inset(&mut self, _height: f32) {}

        /// Always false: nothing of the tools is ever in the way.
        pub fn covers(&self, _point: Vec2) -> bool {
            false
        }

        pub(crate) fn frame(&mut self, _elapsed_seconds: f32) {}

        pub(crate) fn apply_to_renderer(&mut self, _renderer: &mut Renderer) {}

        pub(crate) fn show(
            &mut self,
            _diagnostics: &RendererDiagnostics,
            _profile: Option<&FrameProfile>,
            _viewport: Viewport,
        ) {
        }
    }

    /// What the interface layers ask of the tools' page: there is none, and it wants nothing.
    #[cfg(feature = "game-ui")]
    impl DevTools {
        pub(crate) fn page(&mut self) -> Option<&mut joy_game_ui::GamePage> {
            None
        }

        pub(crate) fn begin_frame(&mut self, _time_seconds: f64) {}

        pub(crate) fn key(&mut self, _press: joy_input::KeyPress<'_>, _beneath_typing: bool) -> bool {
            false
        }

        pub(crate) fn wants_keys(&self) -> bool {
            false
        }

        pub(crate) fn keeps_keys(&self) -> bool {
            false
        }

        pub(crate) fn is_typing(&self) -> bool {
            false
        }

        pub(crate) fn pointer_pressed(&mut self) {}
    }
}
