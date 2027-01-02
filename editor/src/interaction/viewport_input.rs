// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! How the level viewport answers the gestures that `development::ViewportInput` reads: its camera's speed and limits, and
//! the grid that placements snap to.

use joy_engine::development::OrbitControls;
use joy_engine::math::Vec3;

/// How gestures move the level's camera, which stays above the ground.
pub const CAMERA_CONTROLS: OrbitControls = OrbitControls {
    radians_per_pixel: 0.008,
    pitch: 0.08..=1.5,
    distance: 1.0..=400.0,
};

/// Round each coordinate of `point` to the nearest multiple of `snap` meters; zero disables snapping.
pub fn snap_point(point: Vec3, snap: f32) -> Vec3 {
    if snap > 0.0 { (point / snap).round() * snap } else { point }
}

/// Round one coordinate to the nearest multiple of `snap`; zero disables snapping.
pub fn snap_value(value: f32, snap: f32) -> f32 {
    if snap > 0.0 { (value / snap).round() * snap } else { value }
}
