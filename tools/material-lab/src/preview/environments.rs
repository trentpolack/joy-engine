// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The lights a material is previewed under. Studio is the engine's own, so a material looks here as it does in FORM
//! EDITOR; the others are simple analytic skies that show how it takes an outdoor or an even light.

use joy_engine::math::{
    DVec3,
    deterministic,
};
use joy_engine::rendering::{
    EnvironmentData,
    EnvironmentMap,
    EnvironmentMapOptions,
    EnvironmentPixels,
    RenderError,
    Renderer,
    STUDIO_KEY_DIRECTION,
    prepare_studio_environment,
};
use std::f64::consts::{
    PI,
    TAU,
};

/// The light a material is shown under: an equirectangular environment for image-based light, with FORM EDITOR's key
/// light.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PreviewEnvironment {
    /// FORM EDITOR's studio: two soft panels over a floor-to-ceiling ramp.
    #[default]
    Studio,
    Daylight,
    Sunset,
    Neutral,
}

impl PreviewEnvironment {
    pub const ALL: [PreviewEnvironment; 4] = [
        PreviewEnvironment::Studio,
        PreviewEnvironment::Daylight,
        PreviewEnvironment::Sunset,
        PreviewEnvironment::Neutral,
    ];

    pub fn id(self) -> &'static str {
        match self {
            PreviewEnvironment::Studio => "studio",
            PreviewEnvironment::Daylight => "sky",
            PreviewEnvironment::Sunset => "sunset",
            PreviewEnvironment::Neutral => "neutral",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            PreviewEnvironment::Studio => "Studio (FORM EDITOR)",
            PreviewEnvironment::Daylight => "Daylight",
            PreviewEnvironment::Sunset => "Sunset",
            PreviewEnvironment::Neutral => "Neutral gray",
        }
    }

    pub fn from_id(id: &str) -> Option<PreviewEnvironment> {
        PreviewEnvironment::ALL.into_iter().find(|environment| environment.id() == id)
    }

    /// Integrate this light for `renderer`. Submits GPU work: keep the map.
    pub fn prepare(self, renderer: &Renderer) -> Result<EnvironmentMap, RenderError> {
        let image = match self {
            PreviewEnvironment::Studio => return prepare_studio_environment(renderer),
            PreviewEnvironment::Daylight => sky_image(&DAYLIGHT),
            PreviewEnvironment::Sunset => sky_image(&SUNSET),
            PreviewEnvironment::Neutral => neutral_image(),
        };
        let pixels = EnvironmentPixels {
            width: image.width,
            height: image.height,
            data: EnvironmentData::Float(&image.pixels),
        };
        renderer.prepare_environment_map(&pixels, &EnvironmentMapOptions::default())
    }
}

/// A linear HDR equirectangular image: RGBA, top row first, U around +Y from +X, V from straight up to down.
struct EnvironmentImage {
    width: u32,
    height: u32,
    pixels: Vec<f32>,
}

/// A simple sky's colors, linear.
struct SkyLook {
    zenith: DVec3,
    horizon: DVec3,
    ground: DVec3,
    sun: DVec3,
    /// Toward the sun; not normalized.
    sun_direction: DVec3,
    exposure: f64,
}

const DAYLIGHT: SkyLook = SkyLook {
    zenith: DVec3::new(0.18, 0.34, 0.75),
    horizon: DVec3::new(0.78, 0.86, 0.95),
    ground: DVec3::new(0.16, 0.14, 0.12),
    sun: DVec3::new(8.0, 7.6, 6.8),
    // The key light's own direction.
    sun_direction: DVec3::from_array(STUDIO_KEY_DIRECTION),
    exposure: 1.2,
};

const SUNSET: SkyLook = SkyLook {
    zenith: DVec3::new(0.1, 0.13, 0.32),
    horizon: DVec3::new(1.3, 0.62, 0.32),
    ground: DVec3::new(0.08, 0.06, 0.06),
    sun: DVec3::new(14.0, 7.0, 3.0),
    sun_direction: DVec3::new(0.8, 0.12, 0.58),
    exposure: 1.0,
};

/// The cosine past which a direction looks into the sun's disc.
const SUN_DISC_COSINE: f64 = 0.9995;

/// The direction a pixel looks in.
fn pixel_direction(x: u32, y: u32, width: u32, height: u32) -> DVec3 {
    let theta = ((f64::from(y) + 0.5) / f64::from(height)) * PI;
    let phi = (((f64::from(x) + 0.5) / f64::from(width)) - 0.5) * TAU;
    let (sine, cosine) = (deterministic::sin(theta), deterministic::cos(theta));
    DVec3::new(sine * deterministic::cos(phi), cosine, sine * deterministic::sin(phi))
}

/// A simple analytic sky: a zenith-to-horizon gradient, a glow and a disc around the sun, and a dim ground.
fn sky_image(look: &SkyLook) -> EnvironmentImage {
    let (width, height) = (512, 256);
    let sun = look.sun_direction.normalize();
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let direction = pixel_direction(x, y, width, height);
            let up = direction.y;
            let sky = if up >= 0.0 {
                look.zenith.lerp(look.horizon, deterministic::powi(1.0 - up, 3))
            } else {
                (look.horizon * 0.35).lerp(look.ground, (-up * 4.0).min(1.0))
            };
            let toward_sun = direction.dot(sun).max(0.0);
            let glow = (deterministic::powi(toward_sun, 24) * 0.06) + (deterministic::powi(toward_sun, 4) * 0.012);
            let disc = if toward_sun > SUN_DISC_COSINE { 1.0 } else { 0.0 };
            let radiance = ((sky + (look.sun * (glow + disc))) * look.exposure).as_vec3();
            pixels.extend_from_slice(&[radiance.x, radiance.y, radiance.z, 1.0]);
        }
    }
    EnvironmentImage {
        width,
        height,
        pixels,
    }
}

/// A gray room, a little brighter above.
fn neutral_image() -> EnvironmentImage {
    let (width, height) = (64, 32);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let value = (0.45 + (0.2 * pixel_direction(0, y, width, height).y)) as f32;
        for _ in 0..width {
            pixels.extend_from_slice(&[value, value, value, 1.0]);
        }
    }
    EnvironmentImage {
        width,
        height,
        pixels,
    }
}

#[cfg(test)]
#[path = "environments.test.rs"]
mod tests;
