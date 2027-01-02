// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for `src/math/rect.rs`.

use super::*;

#[test]
fn rectangles_measure_contain_and_combine() {
    let drag = Rect::from_corners(Vec2::new(30.0, 10.0), Vec2::new(10.0, 50.0));
    assert_eq!(drag, Rect::from_min_size(Vec2::new(10.0, 10.0), Vec2::new(20.0, 40.0)));
    assert_eq!(drag.center(), Vec2::new(20.0, 30.0));
    assert!(drag.contains(drag.min) && drag.contains(drag.max) && !drag.contains(Vec2::ZERO));
    assert!(drag.intersects(Rect::from_min_size(Vec2::ZERO, Vec2::splat(10.0))), "sharing an edge counts");
    assert!(!drag.intersects(Rect::from_min_size(Vec2::ZERO, Vec2::splat(9.0))));
    assert_eq!(drag.expand(10.0).min, Vec2::ZERO);
}

#[test]
fn nothing_adds_nothing_and_holds_nothing() {
    let around = [Rect::from_min_size(Vec2::ONE, Vec2::ONE), Rect::from_min_size(Vec2::splat(4.0), Vec2::ONE)];
    let all = around.into_iter().fold(Rect::NOTHING, Rect::union);
    assert_eq!(all, Rect::from_min_max(Vec2::ONE, Vec2::splat(5.0)));
    assert!(!Rect::NOTHING.is_positive() && !Rect::ZERO.is_positive());
    assert!(!Rect::NOTHING.contains(Vec2::ZERO));
}
