// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for `src/graph_editor/style.rs`.

use super::*;

#[test]
fn pale_ports_deepen_on_light_canvases_and_keep_their_hue() {
    let cream = Color::from_rgb_hex(0xF4F0E6);
    let pale = Color::from_rgb_hex(0xC4D4E8);
    let adjusted = legible(pale, 0.85, cream);
    assert!(contrast(adjusted, 1.0, cream) >= 3.0);
    assert!((to_hsl(adjusted).0 - to_hsl(pale).0).abs() < 0.1);
    let navy = Color::from_rgb_hex(0x172338);
    let orange = Color::from_rgb_hex(0xED6C39);
    assert_eq!(legible(orange, 0.85, navy), orange, "what already stands out stays as it is");
}
