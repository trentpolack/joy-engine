// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The FORM viewer example (`examples/form-viewer`): its page chooses assets and edits the parameters they expose.
//!
//! Needs a GPU adapter (llvmpipe or SwiftShader is enough); without one it prints a note and returns. Native only.
#![cfg(not(target_arch = "wasm32"))]

#[path = "../../examples/form-viewer/src/viewer.rs"]
mod viewer;

use joy_engine::game_ui::PageModifiers;
use joy_engine::math::Vec2;
use joy_engine::{
    HeadlessOptions,
    PageDriver,
};
use viewer::FormViewer;

use super::WINDOWS;

/// The panel's asset menu and its parameter sliders reach the drawn asset, and scrolling the scene zooms.
#[test]
fn the_panel_chooses_and_edits_assets() {
    for (width, height, window) in WINDOWS {
        let options = HeadlessOptions {
            width,
            height,
            ..Default::default()
        };
        let Some(mut driver) = PageDriver::start(options, FormViewer::new().unwrap()) else {
            return;
        };
        driver.capture(&format!("page-form-viewer-{window}"));

        driver.slide("hours", 0.9);
        let building = driver.app.snapshot();
        driver.slide("parameter-width", 0.95);
        let widened = driver.app.snapshot();
        assert_ne!(widened["parameters"], building["parameters"], "the slider changes its parameter");
        assert_ne!(widened["extent"], building["extent"], "the asset is compiled again with it");

        driver.click("asset");
        driver.press("ArrowDown", PageModifiers::NONE);
        driver.press("Enter", PageModifiers::NONE);
        let chosen = driver.app.snapshot();
        assert_ne!(chosen["asset"], widened["asset"], "the menu chooses another asset");

        driver.scroll(Vec2::new(40.0, height as f32 - 40.0), Vec2::new(0.0, 400.0));
        assert_ne!(driver.app.snapshot()["distance"], chosen["distance"], "scrolling the scene zooms");
    }
}
