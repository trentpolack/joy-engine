// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Names Material Lab shares between the graph, the GPU runtime, the editor and the exporters. Data only.

use joy_engine::node_graph::GraphFormat;

/// The editable document: a node graph plus material settings.
pub const MATERIAL_FILE: GraphFormat = GraphFormat {
    name: "joy-material-lab",
    version: 1,
    migrate: None,
};
pub const MATERIAL_EXTENSION: &str = "materiallab";
/// Kinds of value that travel along wires.
///
/// Gray: one channel (heights, masks, roughness). Color: RGBA with sRGB-encoded RGB, the way artists pick colors and
/// the way the engine stores color maps. Material: a whole PBR surface (color, height, roughness, metallic, occlusion
/// and emission) on one wire, so layering, blending and weathering work on complete surfaces instead of six parallel
/// wires.
pub mod port_type {
    pub const GRAY: &str = "gray";
    pub const COLOR: &str = "color";
    pub const MATERIAL: &str = "material";
}

/// Common port ids.
pub mod port {
    pub const IN: &str = "in";
    pub const OUT: &str = "out";
    pub const A: &str = "a";
    pub const B: &str = "b";
    pub const C: &str = "c";
    pub const D: &str = "d";
    pub const MASK: &str = "mask";
    pub const MATERIAL: &str = "material";
    pub const BASE: &str = "base";
    pub const TOP: &str = "top";
    pub const UNDER: &str = "under";
    pub const HEIGHT: &str = "height";
    pub const NORMAL: &str = "normal";
    pub const COLOR: &str = "color";
    pub const GRAY: &str = "gray";
    pub const ID: &str = "id";
}

/// Library categories, in the order the library shows them. Surfaces and Layers come first: they're the approachable
/// path (whole materials, a few named knobs); the field categories below them are the detailed path.
pub mod category {
    pub const SURFACE: &str = "Surface";
    pub const LAYER: &str = "Layer";
    pub const MATERIAL: &str = "Material";
    pub const SCRIPT: &str = "Script";
    pub const GENERATE: &str = "Generate";
    pub const PATTERN: &str = "Pattern";
    pub const ADJUST: &str = "Adjust";
    pub const COLOR: &str = "Color";
    pub const HEIGHT: &str = "Height";
    pub const OUTPUT: &str = "Output";
}

/// Node type ids. Stable: they're stored in documents.
pub mod node_type {
    // Surfaces: complete materials from a few artist-facing settings.
    pub const SURFACE_BASIC: &str = "material.surface.basic";
    pub const SURFACE_BRICKS: &str = "material.surface.bricks";
    pub const SURFACE_TILES: &str = "material.surface.tiles";
    pub const SURFACE_PLANKS: &str = "material.surface.planks";
    pub const SURFACE_METAL: &str = "material.surface.metal";
    pub const SURFACE_STONE: &str = "material.surface.stone";
    pub const SURFACE_PLASTER: &str = "material.surface.plaster";
    pub const SURFACE_FABRIC: &str = "material.surface.fabric";
    pub const SURFACE_GROUND: &str = "material.surface.ground";

    // Layers: whole material in, whole material out.
    pub const LAYER_BLEND: &str = "material.layer.blend";
    pub const LAYER_COAT: &str = "material.layer.coat";
    pub const LAYER_EDGE_WEAR: &str = "material.layer.edge-wear";
    pub const LAYER_DIRT: &str = "material.layer.dirt";
    pub const LAYER_RUST: &str = "material.layer.rust";
    pub const LAYER_MOSS: &str = "material.layer.moss";
    pub const LAYER_WETNESS: &str = "material.layer.wetness";
    pub const LAYER_SCRATCHES: &str = "material.layer.scratches";
    pub const LAYER_ADJUST: &str = "material.layer.adjust";
    pub const LAYER_TRANSFORM: &str = "material.layer.transform";

    // Material plumbing between the two paths.
    pub const MATERIAL_COMPOSE: &str = "material.compose";
    pub const MATERIAL_SPLIT: &str = "material.split";

    // FORM-flavored pixel scripts.
    pub const SCRIPT_PIXEL: &str = "material.script.pixel";
    pub const SCRIPT_MATERIAL: &str = "material.script.material";

    // Fields.
    pub const UNIFORM_GRAY: &str = "material.uniform-gray";
    pub const UNIFORM_COLOR: &str = "material.uniform-color";
    pub const NOISE: &str = "material.noise";
    pub const CELLS: &str = "material.cells";
    pub const GRADIENT: &str = "material.gradient";
    pub const SHAPE: &str = "material.shape";
    pub const IMAGE: &str = "material.image";
    pub const BRICKS: &str = "material.bricks";
    pub const TILES: &str = "material.tiles";
    pub const CHECKER: &str = "material.checker";
    pub const WEAVE: &str = "material.weave";
    pub const SCRATCHES: &str = "material.scratches";
    pub const SPLATTER: &str = "material.splatter";
    pub const LEVELS: &str = "material.levels";
    pub const CURVE: &str = "material.curve";
    pub const BLEND: &str = "material.blend";
    pub const INVERT: &str = "material.invert";
    pub const BLUR: &str = "material.blur";
    pub const WARP: &str = "material.warp";
    pub const DIRECTIONAL_WARP: &str = "material.directional-warp";
    pub const SLOPE_BLUR: &str = "material.slope-blur";
    pub const TRANSFORM: &str = "material.transform";
    pub const HISTOGRAM_SCAN: &str = "material.histogram-scan";
    pub const GRADIENT_MAP: &str = "material.gradient-map";
    pub const HSL: &str = "material.hsl";
    pub const GRAYSCALE: &str = "material.grayscale";
    pub const SPLIT_RGBA: &str = "material.split-rgba";
    pub const MERGE_RGBA: &str = "material.merge-rgba";
    pub const NORMAL: &str = "material.normal";
    pub const OCCLUSION: &str = "material.occlusion";
    pub const CURVATURE: &str = "material.curvature";
    pub const EDGE_DETECT: &str = "material.edge-detect";

    pub const OUTPUT: &str = "material.output";
}

/// Engine material alpha modes, as the engine material spells them.
pub use crate::export::engine_material::AlphaMode;
