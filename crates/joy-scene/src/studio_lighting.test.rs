// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for `src/studio_lighting.rs`.

use super::*;

#[test]
fn the_studio_has_two_bright_panels_over_a_gradient() {
    let pixels = studio_pixels();
    assert_eq!(pixels.len(), 256 * 128 * 4);
    let at = |x: usize, y: usize| pixels[((y * 256) + x) * 4];
    let panel = at((0.12 * 256.0) as usize, (0.38 * 128.0) as usize);
    let wall = at(64, (0.38 * 128.0) as usize);
    assert!(panel > 5.0 && wall < 0.5, "panel {panel}, wall {wall}");
    assert!(at(64, 0) > at(64, 127), "the ceiling is brighter than the floor");
}
