// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Rust integration tests for Joy Engine, one module per subsystem, built as a single test binary so the engine links
//! once. Run with `cargo test`. GPU modules skip with a message when no adapter (hardware or software) is available;
//! set `JOY_RENDER_CAPTURE_DIR` to keep their PNG captures. Tooling tests live beside this folder in `tests/tooling/`.

// Modules that drive the authoring kit, development panels, the console, or interface pages need the features that
// provide them.
#[cfg(feature = "devtools")]
mod development_tools;
#[cfg(feature = "authoring")]
#[cfg(feature = "game-ui")]
mod example_form_building;
#[cfg(all(feature = "devtools", feature = "game-ui"))]
mod example_form_destruction;
#[cfg(feature = "game-ui")]
mod example_form_viewer;
#[cfg(all(feature = "devtools", feature = "game-ui"))]
mod example_scene_effects;
#[cfg(feature = "game-ui")]
mod example_sdf_collisions;
#[cfg(all(feature = "devtools", feature = "game-ui"))]
mod example_terrain;
mod fixed_tick;
mod interface_textures;
#[cfg(feature = "game-ui")]
mod page_driver;
#[cfg(feature = "devtools")]
mod rendering_scene_effects;
