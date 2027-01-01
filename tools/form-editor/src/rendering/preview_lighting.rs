// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Preview-only inspection lighting over the engine's studio (`rendering::prepare_studio_environment`).
//!
//! These settings light the preview alone: they never enter a document, a `.forminst` save, or an export.

use joy_engine::math::DVec3;
use joy_engine::rendering::{
    STUDIO_KEY_DIRECTION,
    STUDIO_KEY_INTENSITY,
    ShadowQuality,
};

/// Every preview lighting setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewLightingSettings {
    /// World-space direction toward the direct light (X); need not be normalized.
    pub direction_x: f64,
    /// Direction toward the direct light (Y).
    pub direction_y: f64,
    /// Direction toward the direct light (Z).
    pub direction_z: f64,
    /// Linear red of the direct light.
    pub color_r: f64,
    /// Linear green of the direct light.
    pub color_g: f64,
    /// Linear blue of the direct light.
    pub color_b: f64,
    /// Direct light intensity multiplier.
    pub intensity: f64,
    /// Studio environment radiance multiplier.
    pub environment_intensity: f64,
    /// Studio environment rotation about +Y, in radians.
    pub environment_rotation: f64,
    /// Whether the direct light casts shadows.
    pub casts_shadow: bool,
    /// Shadow quality preset.
    pub quality: ShadowQuality,
}

/// The inspection defaults (`DEFAULT_PREVIEW_LIGHTING`).
pub const DEFAULT_PREVIEW_LIGHTING: PreviewLightingSettings = PreviewLightingSettings {
    direction_x: STUDIO_KEY_DIRECTION[0],
    direction_y: STUDIO_KEY_DIRECTION[1],
    direction_z: STUDIO_KEY_DIRECTION[2],
    color_r: 1.0,
    color_g: 1.0,
    color_b: 1.0,
    intensity: STUDIO_KEY_INTENSITY,
    environment_intensity: 1.0,
    environment_rotation: 0.0,
    casts_shadow: true,
    quality: ShadowQuality::Balanced,
};

impl Default for PreviewLightingSettings {
    fn default() -> Self {
        DEFAULT_PREVIEW_LIGHTING
    }
}

/// A numeric lighting setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightingKey {
    /// [`PreviewLightingSettings::direction_x`].
    DirectionX,
    /// [`PreviewLightingSettings::direction_y`].
    DirectionY,
    /// [`PreviewLightingSettings::direction_z`].
    DirectionZ,
    /// [`PreviewLightingSettings::color_r`].
    ColorR,
    /// [`PreviewLightingSettings::color_g`].
    ColorG,
    /// [`PreviewLightingSettings::color_b`].
    ColorB,
    /// [`PreviewLightingSettings::intensity`].
    Intensity,
    /// [`PreviewLightingSettings::environment_intensity`].
    EnvironmentIntensity,
    /// [`PreviewLightingSettings::environment_rotation`].
    EnvironmentRotation,
}

/// A numeric lighting control: its setting, title, bounds, and step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightingField {
    /// The setting.
    pub key: LightingKey,
    /// Control title.
    pub title: &'static str,
    /// Inclusive minimum.
    pub minimum: f64,
    /// Inclusive maximum.
    pub maximum: f64,
    /// Control step.
    pub step: f64,
}

/// The numeric controls in inspector order (`PREVIEW_LIGHTING_FIELDS`).
pub const PREVIEW_LIGHTING_FIELDS: [LightingField; 9] = [
    LightingField {
        key: LightingKey::DirectionX,
        title: "Direction X",
        minimum: -1.0,
        maximum: 1.0,
        step: 0.05,
    },
    LightingField {
        key: LightingKey::DirectionY,
        title: "Direction Y",
        minimum: -1.0,
        maximum: 1.0,
        step: 0.05,
    },
    LightingField {
        key: LightingKey::DirectionZ,
        title: "Direction Z",
        minimum: -1.0,
        maximum: 1.0,
        step: 0.05,
    },
    LightingField {
        key: LightingKey::ColorR,
        title: "Light red",
        minimum: 0.0,
        maximum: 4.0,
        step: 0.05,
    },
    LightingField {
        key: LightingKey::ColorG,
        title: "Light green",
        minimum: 0.0,
        maximum: 4.0,
        step: 0.05,
    },
    LightingField {
        key: LightingKey::ColorB,
        title: "Light blue",
        minimum: 0.0,
        maximum: 4.0,
        step: 0.05,
    },
    LightingField {
        key: LightingKey::Intensity,
        title: "Direct intensity",
        minimum: 0.0,
        maximum: 12.0,
        step: 0.1,
    },
    LightingField {
        key: LightingKey::EnvironmentIntensity,
        title: "Environment intensity",
        minimum: 0.0,
        maximum: 4.0,
        step: 0.1,
    },
    LightingField {
        key: LightingKey::EnvironmentRotation,
        title: "Environment rotation (rad)",
        minimum: 0.0,
        maximum: std::f64::consts::TAU,
        step: 0.05,
    },
];

impl PreviewLightingSettings {
    /// A numeric setting's value.
    pub fn get(&self, key: LightingKey) -> f64 {
        match key {
            LightingKey::DirectionX => self.direction_x,
            LightingKey::DirectionY => self.direction_y,
            LightingKey::DirectionZ => self.direction_z,
            LightingKey::ColorR => self.color_r,
            LightingKey::ColorG => self.color_g,
            LightingKey::ColorB => self.color_b,
            LightingKey::Intensity => self.intensity,
            LightingKey::EnvironmentIntensity => self.environment_intensity,
            LightingKey::EnvironmentRotation => self.environment_rotation,
        }
    }

    /// A copy with one numeric setting replaced.
    pub fn with(mut self, key: LightingKey, value: f64) -> Self {
        let slot = match key {
            LightingKey::DirectionX => &mut self.direction_x,
            LightingKey::DirectionY => &mut self.direction_y,
            LightingKey::DirectionZ => &mut self.direction_z,
            LightingKey::ColorR => &mut self.color_r,
            LightingKey::ColorG => &mut self.color_g,
            LightingKey::ColorB => &mut self.color_b,
            LightingKey::Intensity => &mut self.intensity,
            LightingKey::EnvironmentIntensity => &mut self.environment_intensity,
            LightingKey::EnvironmentRotation => &mut self.environment_rotation,
        };
        *slot = value;
        self
    }

    /// Validate before changing the accepted preview lighting.
    pub fn validate(&self) -> Result<(), String> {
        for field in PREVIEW_LIGHTING_FIELDS {
            let value = self.get(field.key);
            if !value.is_finite() || value < field.minimum || value > field.maximum {
                return Err(format!(
                    "{} must be between {} and {}.",
                    field.title,
                    joy_engine::core::format_number(field.minimum),
                    joy_engine::core::format_number(field.maximum)
                ));
            }
        }
        if DVec3::new(self.direction_x, self.direction_y, self.direction_z).length() < 0.0001 {
            return Err("Light direction must be nonzero.".into());
        }
        Ok(())
    }

    /// Unit direction toward the light.
    pub fn direction(&self) -> [f32; 3] {
        let length = DVec3::new(self.direction_x, self.direction_y, self.direction_z).length().max(1e-12);
        [(self.direction_x / length) as f32, (self.direction_y / length) as f32, (self.direction_z / length) as f32]
    }
}

/// The display name of an engine shadow preset.
pub fn quality_name(quality: ShadowQuality) -> &'static str {
    match quality {
        ShadowQuality::Low => "Low",
        ShadowQuality::Balanced => "Balanced",
        ShadowQuality::Cinematic => "Cinematic",
    }
}

#[cfg(test)]
#[path = "preview_lighting.test.rs"]
mod tests;
