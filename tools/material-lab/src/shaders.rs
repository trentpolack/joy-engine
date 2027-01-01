// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Every WGSL file Material Lab runs: the sources are read from `tools/material-lab/shaders/` at compile time.

/// Libraries placed before kernel sources.
pub mod lib {
    pub use joy_engine::compute::HASH_LIBRARY as HASH;

    pub const COMMON: &str = include_str!("../shaders/lib/common.wgsl");
    pub const MATERIAL: &str = include_str!("../shaders/lib/material.wgsl");
    pub const NOISE: &str = include_str!("../shaders/lib/noise.wgsl");
    pub const SCRIPT: &str = include_str!("../shaders/lib/script.wgsl");
    pub const SHADING: &str = include_str!("../shaders/lib/shading.wgsl");
}

/// One file per node kernel (some hold several entry points).
pub mod nodes {
    pub const BLEND: &str = include_str!("../shaders/nodes/blend.wgsl");
    pub const BLUR_RESOLVE: &str = include_str!("../shaders/nodes/blur-resolve.wgsl");
    pub const BLUR: &str = include_str!("../shaders/nodes/blur.wgsl");
    pub const BRICKS: &str = include_str!("../shaders/nodes/bricks.wgsl");
    pub const CELLS: &str = include_str!("../shaders/nodes/cells.wgsl");
    pub const CHECKER: &str = include_str!("../shaders/nodes/checker.wgsl");
    pub const CURVATURE: &str = include_str!("../shaders/nodes/curvature.wgsl");
    pub const CURVE: &str = include_str!("../shaders/nodes/curve.wgsl");
    pub const DIRECTIONAL_WARP: &str = include_str!("../shaders/nodes/directional-warp.wgsl");
    pub const EDGE_DETECT: &str = include_str!("../shaders/nodes/edge-detect.wgsl");
    pub const GRADIENT_MAP: &str = include_str!("../shaders/nodes/gradient-map.wgsl");
    pub const GRADIENT: &str = include_str!("../shaders/nodes/gradient.wgsl");
    pub const GRAYSCALE: &str = include_str!("../shaders/nodes/grayscale.wgsl");
    pub const HISTOGRAM_SCAN: &str = include_str!("../shaders/nodes/histogram-scan.wgsl");
    pub const HSL: &str = include_str!("../shaders/nodes/hsl.wgsl");
    pub const IMAGE: &str = include_str!("../shaders/nodes/image.wgsl");
    pub const INVERT: &str = include_str!("../shaders/nodes/invert.wgsl");
    pub const LAYER_ADJUST: &str = include_str!("../shaders/nodes/layer-adjust.wgsl");
    pub const LAYER_BLEND: &str = include_str!("../shaders/nodes/layer-blend.wgsl");
    pub const LAYER_COAT: &str = include_str!("../shaders/nodes/layer-coat.wgsl");
    pub const LAYER_EDGE_WEAR: &str = include_str!("../shaders/nodes/layer-edge-wear.wgsl");
    pub const LAYER_GRIME: &str = include_str!("../shaders/nodes/layer-grime.wgsl");
    pub const LAYER_SCRATCHES: &str = include_str!("../shaders/nodes/layer-scratches.wgsl");
    pub const LAYER_TRANSFORM: &str = include_str!("../shaders/nodes/layer-transform.wgsl");
    pub const LAYER_WETNESS: &str = include_str!("../shaders/nodes/layer-wetness.wgsl");
    pub const LEVELS: &str = include_str!("../shaders/nodes/levels.wgsl");
    pub const MATERIAL_COMPOSE: &str = include_str!("../shaders/nodes/material-compose.wgsl");
    pub const MATERIAL_SPLIT: &str = include_str!("../shaders/nodes/material-split.wgsl");
    pub const MERGE_RGBA: &str = include_str!("../shaders/nodes/merge-rgba.wgsl");
    pub const NOISE: &str = include_str!("../shaders/nodes/noise.wgsl");
    pub const NORMAL: &str = include_str!("../shaders/nodes/normal.wgsl");
    pub const OCCLUSION: &str = include_str!("../shaders/nodes/occlusion.wgsl");
    pub const SCRATCHES: &str = include_str!("../shaders/nodes/scratches.wgsl");
    pub const SHAPE: &str = include_str!("../shaders/nodes/shape.wgsl");
    pub const SLOPE_BLUR: &str = include_str!("../shaders/nodes/slope-blur.wgsl");
    pub const SPLATTER: &str = include_str!("../shaders/nodes/splatter.wgsl");
    pub const SPLIT_RGBA: &str = include_str!("../shaders/nodes/split-rgba.wgsl");
    pub const SURFACE_BRICKS: &str = include_str!("../shaders/nodes/surface-bricks.wgsl");
    pub const SURFACE_FABRIC: &str = include_str!("../shaders/nodes/surface-fabric.wgsl");
    pub const SURFACE_GROUND: &str = include_str!("../shaders/nodes/surface-ground.wgsl");
    pub const SURFACE_METAL: &str = include_str!("../shaders/nodes/surface-metal.wgsl");
    pub const SURFACE_PLANKS: &str = include_str!("../shaders/nodes/surface-planks.wgsl");
    pub const SURFACE_PLASTER: &str = include_str!("../shaders/nodes/surface-plaster.wgsl");
    pub const SURFACE_STONE: &str = include_str!("../shaders/nodes/surface-stone.wgsl");
    pub const SURFACE_TILES: &str = include_str!("../shaders/nodes/surface-tiles.wgsl");
    pub const TILES: &str = include_str!("../shaders/nodes/tiles.wgsl");
    pub const TRANSFORM: &str = include_str!("../shaders/nodes/transform.wgsl");
    pub const WARP: &str = include_str!("../shaders/nodes/warp.wgsl");
    pub const WEAVE: &str = include_str!("../shaders/nodes/weave.wgsl");
}

/// The bake: material to engine maps.
pub mod bake {
    pub const BAKE_COLOR: &str = include_str!("../shaders/bake/bake-color.wgsl");
    pub const BAKE_SURFACE: &str = include_str!("../shaders/bake/bake-surface.wgsl");
    pub const DOWNSAMPLE: &str = include_str!("../shaders/bake/downsample.wgsl");
    pub const SPLIT_HEIGHT: &str = include_str!("../shaders/bake/split-height.wgsl");
}

/// Conversions, resampling, thumbnails and the 2D display texture.
pub mod runtime {
    pub const COLOR_TO_GRAY: &str = include_str!("../shaders/runtime/color-to-gray.wgsl");
    pub const DISPLAY_FIELD: &str = include_str!("../shaders/runtime/display-field.wgsl");
    pub const GRAY_TO_COLOR: &str = include_str!("../shaders/runtime/gray-to-color.wgsl");
    pub const RESAMPLE_COLOR: &str = include_str!("../shaders/runtime/resample-color.wgsl");
    pub const THUMBNAIL_FIELD: &str = include_str!("../shaders/runtime/thumbnail-field.wgsl");
    pub const THUMBNAIL_MATERIAL: &str = include_str!("../shaders/runtime/thumbnail-material.wgsl");
}
