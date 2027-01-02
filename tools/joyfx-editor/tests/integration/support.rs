// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The real tool in a headless window, driven through its page.

use joy_engine::{
    HeadlessOptions,
    HeadlessShell,
    PageDriver,
};
use joyfx_editor::JoyfxEditorTool;

/// Window width.
pub const WIDTH: u32 = 1280;
/// Window height.
pub const HEIGHT: u32 = 800;

/// The standalone tool, started without saved state, or `None` (with a note) without an adapter.
pub fn started() -> Option<PageDriver<JoyfxEditorTool>> {
    let mut driver = PageDriver::with_shell(headless_shell()?, JoyfxEditorTool::with_storage(None));
    driver.frames(1);
    Some(driver)
}

/// A headless shell the size of a small laptop window, or `None` (with a note) without an adapter.
pub fn headless_shell() -> Option<HeadlessShell> {
    HeadlessShell::new_or_skip(HeadlessOptions {
        width: WIDTH,
        height: HEIGHT,
        ..HeadlessOptions::default()
    })
}
