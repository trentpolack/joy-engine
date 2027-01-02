// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for `src/dock.rs`.

use super::*;

const KEY: &str = "KeyP";

/// One frame in which `tools` show their launchers.
fn frame(dock: &mut Dock, tools: &[DockTool]) {
    dock.begin_frame();
    for tool in tools {
        dock.launch(*tool, Launcher::default());
    }
    dock.end_frame();
}

#[test]
fn launchers_keep_their_order_and_reserve_room_until_they_are_gone() {
    let mut dock = Dock::default();
    assert_eq!(dock.height(), 0.0);
    frame(&mut dock, &[DockTool::Stats, DockTool::PostProcessing]);
    let shown: Vec<DockTool> = dock.launchers().map(|(tool, _)| tool).collect();
    assert_eq!(shown, [DockTool::PostProcessing, DockTool::Stats]);
    let height = dock.height();
    assert!(height > 0.0);
    dock.set_bottom_inset(48.0);
    assert_eq!(dock.height(), height + 48.0);

    // A tool that stops showing its launcher takes its open panel with it.
    dock.toggle(DockTool::PostProcessing);
    frame(&mut dock, &[DockTool::Stats]);
    assert_eq!(dock.open(), Some(DockTool::PostProcessing), "a tool may ask for its launcher later in the frame");
    frame(&mut dock, &[DockTool::Stats]);
    assert_eq!(dock.open(), None);
}

#[test]
fn claimed_keys_reach_their_tool_once_and_expire() {
    let mut dock = Dock::default();
    dock.begin_frame();
    assert!(!dock.press_claimed(KEY, true), "nothing claims it yet");
    assert!(!dock.claim_key(KEY));
    dock.end_frame();

    assert!(dock.press_claimed(KEY, true) && dock.press_claimed(KEY, false));
    dock.begin_frame();
    assert!(dock.claim_key(KEY));
    dock.end_frame();
    dock.begin_frame();
    assert!(!dock.claim_key(KEY), "a press counts once");
    dock.end_frame();

    frame(&mut dock, &[]);
    frame(&mut dock, &[]);
    assert!(!dock.press_claimed(KEY, true), "unclaimed keys go back to the game");
}
