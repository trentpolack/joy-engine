// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The studio tool previews inspect assets in: a key light from above, two soft panels over a floor-to-ceiling
//! gradient for reflections, and a plain background. FORM EDITOR and MATERIAL LAB share it, so a material looks the same
//! on a swatch and on the geometry that wears it.
//!
//! It lights previews alone; levels and games light themselves. The environment is an original procedural image that the
//! renderer integrates once ([`prepare_studio_environment`]); its intensity and rotation are per-frame inputs.

use joy_core::LinearColor;
use joy_core::math::deterministic;
use joy_renderer::{
    EnvironmentData,
    EnvironmentMap,
    EnvironmentMapOptions,
    EnvironmentPixels,
    OrbitCamera,
    RenderError,
    Renderer,
    ShadowOptions,
    ShadowQuality,
};

/// Ambient irradiance under the key light.
pub const STUDIO_AMBIENT: f32 = 0.03;

/// Linear background behind the preview.
pub const STUDIO_BACKGROUND: LinearColor = LinearColor::rgb(0.08, 0.10, 0.13);

/// World-space direction toward the key light; not normalized.
pub const STUDIO_KEY_DIRECTION: [f64; 3] = [0.35, 0.85, 0.4];

/// The key light's intensity.
pub const STUDIO_KEY_INTENSITY: f64 = 3.0;

/// Shadow bias as a fraction of the framed radius.
const SHADOW_BIAS_PER_RADIUS: f32 = 0.001;

/// How far past the camera's focus shadows reach, in framed radii.
const SHADOW_REACH_RADII: f32 = 4.0;

/// The studio image's size in pixels.
const WIDTH: u32 = 256;
const HEIGHT: u32 = 128;

/// Radiance at the bottom and top rows.
const FLOOR: f64 = 0.045;
const CEILING: f64 = 0.22;

/// The panels: their radiance, size and height as fractions of the image, centers as longitude fractions, and linear
/// colors (warm, then cool).
const PANEL_POWER: f64 = 7.0;
const PANEL_WIDTH: f64 = 0.08;
const PANEL_HEIGHT: f64 = 0.55;
const PANEL_LATITUDE: f64 = 0.38;
const PANEL_LONGITUDES: [f64; 2] = [0.12, 0.58];
const PANEL_COLORS: [[f64; 3]; 2] = [[1.0, 0.89, 0.74], [0.65, 0.8, 1.0]];

/// Integrate the studio into image-based lighting, with the renderer's default quality. Submits GPU work: call once, when
/// a preview starts, and keep the map.
pub fn prepare_studio_environment(renderer: &Renderer) -> Result<EnvironmentMap, RenderError> {
    let pixels = studio_pixels();
    let image = EnvironmentPixels {
        width: WIDTH,
        height: HEIGHT,
        data: EnvironmentData::Float(&pixels),
    };

    renderer.prepare_environment_map(&image, &EnvironmentMapOptions::default())
}

/// `renderer`'s shadow settings fitted to what `camera` frames. Set them every frame, as the framing changes.
pub fn studio_shadow_options(renderer: &Renderer, camera: &OrbitCamera, quality: ShadowQuality) -> ShadowOptions {
    ShadowOptions {
        quality,
        normal_bias: camera.radius * SHADOW_BIAS_PER_RADIUS,
        shadow_distance: camera.far_plane().min(camera.distance + (camera.radius * SHADOW_REACH_RADII)),
        ..renderer.shadow_options().unwrap_or_default()
    }
}

/// The studio's linear HDR equirectangular RGBA pixels, top row first.
fn studio_pixels() -> Vec<f32> {
    let (width, height) = (WIDTH as usize, HEIGHT as usize);
    let mut data = vec![0.0_f32; width * height * 4];

    for y in 0..height {
        let latitude = (y as f64 + 0.5) / height as f64;
        let ambient = FLOOR + ((CEILING - FLOOR) * (1.0 - latitude));

        for x in 0..width {
            let longitude = (x as f64 + 0.5) / width as f64;
            let offset = ((y * width) + x) * 4;

            for channel in 0..3 {
                let mut radiance = ambient;
                for (panel, center) in PANEL_LONGITUDES.iter().enumerate() {
                    let distance = (longitude - center).abs().min(1.0 - (longitude - center).abs());
                    let vertical = (latitude - PANEL_LATITUDE) / PANEL_HEIGHT;
                    let shape = deterministic::exp(
                        -deterministic::powi(distance / PANEL_WIDTH, 8) - deterministic::powi(vertical, 8),
                    );
                    radiance += PANEL_POWER * PANEL_COLORS[panel][channel] * shape;
                }
                data[offset + channel] = radiance as f32;
            }
            data[offset + 3] = 1.0;
        }
    }
    data
}

#[cfg(test)]
#[path = "studio_lighting.test.rs"]
mod tests;
