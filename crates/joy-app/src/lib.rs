// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The application shell: the window (native) or canvas (browser) that owns the GPU and renderer, input and gamepads,
//! the frame clock, the interface pages, and the development tools, and runs an [`App`]'s phases every frame.
//!
//! The same app code runs as a native application (Windows, macOS, Linux) and in the browser through WebAssembly; the
//! shell hides the differences (asynchronous browser startup, canvas sizing, WebGPU or WebGL 2 selection). Games,
//! tools, and examples implement [`App`] and hand it to [`run`]; [`HeadlessShell`] runs the same phases offscreen for
//! tests, captures, and tooling. [`Stopwatch`] times CPU work on every target, and [`launch_parameter`] reads the same
//! development switches from a URL query or the command line. [`AssetFetcher`] reads streamed assets (terrain package
//! tiles, for example) without blocking a frame: from a folder on a worker thread natively, over HTTP in browsers.
//!
//! [`GameAssets`] embeds a game's authored text assets ([`game_assets!`]) and hot reloads them in native development
//! builds; it lives here because release and browser builds need it too.
//!
//! With the `game-ui` feature an app can return an HTML and CSS page (`joy-game-ui`) from `App::game_page`; the shell
//! draws it over the scene, under the development tools, and offers it input before gameplay. [`AuthoredPage`] opens one from the
//! game's assets and reloads it as its files are edited.
//!
//! The shell composes the other platform crates (`joy-input`, `joy-ui`, and, with the `devtools` feature,
//! `joy-devtools`) with `joy-renderer`; apps reach all of them through `joy_engine::runtime`. Without `devtools`
//! (release and browser production builds) the shell compiles no development UI, and [`DevTools`] is an inert stand-in
//! so games publish diagnostics the same way in every build.

mod app;
#[cfg(not(target_arch = "wasm32"))]
mod asset_fetch;
#[cfg(feature = "game-ui")]
mod authored_page;
mod clock;
mod development;
mod fixed_tick;
mod game_assets;
#[cfg(not(target_arch = "wasm32"))]
mod headless;
mod interface;
mod launch;
#[cfg(all(feature = "game-ui", not(target_arch = "wasm32")))]
mod page_driver;
#[cfg(feature = "game-ui")]
mod page_host;
#[cfg(feature = "game-ui")]
mod pointer_owner;
mod shell;
mod surface;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
mod web_asset_fetch;

pub use app::{
    App,
    AppError,
    AppResult,
    Frame,
    FrameTime,
    RenderTarget,
    StartContext,
};
#[cfg(not(target_arch = "wasm32"))]
pub use asset_fetch::AssetFetcher;
#[cfg(feature = "game-ui")]
pub use authored_page::{
    AuthoredPage,
    EmbeddedFile,
};
pub use clock::{
    DEFAULT_MAXIMUM_FRAME_SECONDS,
    FrameClock,
    Stopwatch,
    unix_time_milliseconds,
};
pub use development::DevTools;
pub use fixed_tick::FixedTick;
pub use game_assets::{
    ASSET_POLL_SECONDS,
    AssetReadError,
    EmbeddedAsset,
    GameAssets,
};
#[cfg(not(target_arch = "wasm32"))]
pub use headless::{
    CAPTURE_DIRECTORY_VARIABLE,
    HeadlessOptions,
    HeadlessShell,
    region_mean_color,
};
pub use launch::launch_parameter;
#[cfg(all(feature = "game-ui", not(target_arch = "wasm32")))]
pub use page_driver::{
    PageDriver,
    command_modifiers,
};
pub use shell::{
    ShellError,
    ShellOptions,
    run,
};
#[cfg(target_arch = "wasm32")]
pub use web_asset_fetch::AssetFetcher;
