// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for `src/graph_editor/style.rs`.

use super::*;

#[test]
fn pale_ports_deepen_on_light_canvases_and_keep_their_hue() {
    let cream = Color32::from_rgb(0xF4, 0xF0, 0xE6);
    let pale = Color32::from_rgb(0xC4, 0xD4, 0xE8);
    let adjusted = legible(pale, 0.85, cream);
    assert!(contrast(adjusted, cream) >= 3.0);
    assert!((to_hsl(adjusted).0 - to_hsl(pale).0).abs() < 0.1);
    let navy = Color32::from_rgb(0x17, 0x23, 0x38);
    assert_eq!(legible(Color32::from_rgb(0xED, 0x6C, 0x39), 0.85, navy), Color32::from_rgb(0xED, 0x6C, 0x39));
}
