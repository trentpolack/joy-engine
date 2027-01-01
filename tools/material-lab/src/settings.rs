// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Material-wide settings stored in the document.
//!
//! Every node works in texture space: (0, 0) is the top-left corner, (1, 1) the bottom-right, and reads past an edge
//! wrap around, so every result tiles. Sizes (blur radius, warp strength, mortar width) are fractions of the texture's
//! width, so a graph builds the same material at any resolution: edit at 512 and export at 2048.

use joy_engine::node_graph::js;
use joy_engine::node_graph::{
    GraphSettings,
    SEED_MAX,
};
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialSettings {
    /// Texels per side when building for export.
    pub resolution: u32,
    /// Texels per side while editing.
    pub preview_resolution: u32,
    /// Mixed into every node's own seed.
    pub seed: u32,
    /// Meters one tile of the material covers. Shown beside sizes and used for the preview's scale; maps don't depend
    /// on it.
    pub tile_size: f64,
}

/// Powers of two only: mipmaps and every engine sampler prefer them.
pub const RESOLUTIONS: [u32; 5] = [256, 512, 1024, 2048, 4096];
pub const PREVIEW_RESOLUTIONS: [u32; 3] = [256, 512, 1024];

pub const TILE_SIZE_MIN: f64 = 0.05;
pub const TILE_SIZE_MAX: f64 = 20.0;

impl Default for MaterialSettings {
    fn default() -> Self {
        MaterialSettings {
            resolution: 1024,
            preview_resolution: 512,
            seed: 0,
            tile_size: 2.0,
        }
    }
}

impl GraphSettings for MaterialSettings {
    /// Valid settings from whatever a file stored. Never fails.
    fn read(raw: &Value) -> Self {
        let defaults = MaterialSettings::default();
        let number = |key: &str| raw.get(key).and_then(Value::as_f64).filter(|n| n.is_finite());
        MaterialSettings {
            resolution: nearest_of(&RESOLUTIONS, number("resolution"), defaults.resolution),
            preview_resolution: nearest_of(
                &PREVIEW_RESOLUTIONS,
                number("previewResolution"),
                defaults.preview_resolution,
            ),
            seed: number("seed").map_or(defaults.seed, |seed| js::round(seed).clamp(0.0, SEED_MAX as f64) as u32),
            tile_size: number("tileSize").map_or(defaults.tile_size, |size| size.clamp(TILE_SIZE_MIN, TILE_SIZE_MAX)),
        }
    }
}

/// A length given as a fraction of the tile, in readable meters.
pub fn format_tile_length(fraction: f64, tile_size: f64) -> String {
    let meters = fraction * tile_size;
    if meters >= 1.0 {
        return format!("{} m", js::to_fixed(meters, if meters >= 10.0 { 0 } else { 2 }));
    }
    if meters >= 0.01 {
        return format!("{} cm", js::to_fixed(meters * 100.0, if meters >= 0.1 { 0 } else { 1 }));
    }
    format!("{} mm", js::to_fixed(meters * 1000.0, 1))
}

fn nearest_of(choices: &[u32], value: Option<f64>, fallback: u32) -> u32 {
    let Some(value) = value else { return fallback };
    let mut best = choices[0];
    for &choice in choices {
        if (f64::from(choice) - value).abs() < (f64::from(best) - value).abs() {
            best = choice;
        }
    }
    best
}
