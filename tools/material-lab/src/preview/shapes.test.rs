// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for `src/preview/shapes.rs`.

use super::*;

#[test]
fn heights_push_the_surface_out_and_repeat_with_the_texture() {
    let heights = HeightMap {
        width: 2,
        height: 1,
        values: vec![0.0, 1.0],
    };
    assert_eq!(heights.sample(0.25, 0.5), 0.0);
    assert_eq!(heights.sample(0.75, 0.5), 1.0);
    // Past the right edge it wraps back to the left texel.
    assert!((heights.sample(1.0, 0.5) - 0.5).abs() < 1e-6);

    for shape in PreviewShape::ALL {
        let flat = shape_mesh(shape, 1.0, None);
        assert!(flat.indices.iter().all(|index| (*index as usize) < flat.positions.len()), "{shape:?}");
        // Half height is the surface itself; full height pushes every vertex out by half the relief.
        let displaced = |height: f32| {
            let heights = HeightMap {
                width: 1,
                height: 1,
                values: vec![height],
            };
            let displacement = Displacement {
                heights: &heights,
                relief: 0.2,
            };
            shape_mesh(shape, 1.0, Some(displacement)).positions
        };
        for (surface, pushed) in displaced(0.5).iter().zip(displaced(1.0)) {
            assert!((surface.distance(pushed) - 0.1).abs() < 1e-5, "{shape:?} follows its heights");
        }
    }
}
