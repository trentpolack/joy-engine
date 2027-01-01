// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! FORM viewer: compiles the engine's authored FORM assets and draws them with the engine renderer under the procedural
//! sky, with live parameter, shading, and time-of-day controls.
//!
//!     cargo run --features game-ui --example form-viewer
//!
//! Drag with the left mouse button to orbit, and scroll to zoom. FORM itself has no renderer; this is the same path games
//! and the editor use, so what you see here is what a level shows.

#[path = "src/viewer.rs"]
mod viewer;

use joy_engine::prelude::*;
use viewer::FormViewer;

fn options() -> ShellOptions {
    let input = InputMap::new().action("orbit", [InputBinding::MouseButton(0)]);
    ShellOptions {
        title: "FORM VIEWER".into(),
        input,
        canvas_id: "form-viewer".into(),
        ..Default::default()
    }
}

fn start() {
    let result =
        FormViewer::new().map_err(|error| ShellError::App(error.to_string())).and_then(|app| run(options(), app));
    if let Err(error) = result {
        joy_engine::log::error!("{error}");
    }
}

joy_engine::web_main!(start);

fn main() {
    // Browsers start through `web_main!` instead.
    #[cfg(not(target_arch = "wasm32"))]
    start();
}
