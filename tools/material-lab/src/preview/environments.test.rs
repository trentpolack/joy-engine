// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for `src/preview/environments.rs`.

use super::*;

#[test]
fn the_sky_is_brightest_toward_its_sun() {
    let EnvironmentImage {
        width,
        height,
        pixels,
    } = sky_image(&SUNSET);
    let brightest =
        (0..(width * height)).max_by(|a, b| pixels[(*a * 4) as usize].total_cmp(&pixels[(*b * 4) as usize])).unwrap();
    let direction = pixel_direction(brightest % width, brightest / width, width, height);
    let sun = SUNSET.sun_direction.normalize();
    assert!(direction.dot(sun) > 0.99, "the brightest pixel looks {direction}, the sun is {sun}");
}
