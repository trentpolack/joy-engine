// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! What a script can see in each node: the inputs in scope and the fields of the wrangle binding. Input names are the
//! node's port ids.

use super::constants::{
    ScriptKind,
    ScriptType,
};
use std::sync::LazyLock;

/// What an input carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptInputKind {
    Color,
    Material,
}

/// Binding field names.
pub mod field {
    pub const UV: &str = "uv";
    pub const TEXEL: &str = "texel";
    pub const COLOR: &str = "color";
    pub const VALUE: &str = "value";
    pub const BASE_COLOR: &str = "baseColor";
    pub const HEIGHT: &str = "height";
    pub const ROUGHNESS: &str = "roughness";
    pub const METALLIC: &str = "metallic";
    pub const OCCLUSION: &str = "occlusion";
    pub const EMISSIVE: &str = "emissive";
}

#[derive(Clone, Debug)]
pub struct ScriptInput {
    pub name: &'static str,
    pub kind: ScriptInputKind,
    pub documentation: String,
}

#[derive(Clone, Debug)]
pub struct ScriptField {
    pub name: &'static str,
    pub ty: ScriptType,
    pub writable: bool,
    pub documentation: &'static str,
}

#[derive(Clone, Debug)]
pub struct ScriptTarget {
    pub kind: ScriptKind,
    pub title: &'static str,
    pub inputs: Vec<ScriptInput>,
    pub fields: Vec<ScriptField>,
}

const UNWIRED: &str = "Reads rgba(0, 0, 0, 1) when nothing is wired.";

fn color_input(name: &'static str) -> ScriptInput {
    ScriptInput {
        name,
        kind: ScriptInputKind::Color,
        documentation: format!(
            "Color input {} at this texel (by name), or anywhere with sample({name}, uv). {UNWIRED}",
            name.to_uppercase()
        ),
    }
}

const UV_FIELD: ScriptField = ScriptField {
    name: field::UV,
    ty: ScriptType::Vector,
    writable: false,
    documentation: "This texel's texture-space position: vector(u, v, 0), 0…1 across the tile, v downwards.",
};

const TEXEL_FIELD: ScriptField = ScriptField {
    name: field::TEXEL,
    ty: ScriptType::Scalar,
    writable: false,
    documentation: "One texel's width in texture space (1/resolution), for reading neighbors with sample.",
};

pub static PIXEL_SCRIPT_TARGET: LazyLock<ScriptTarget> = LazyLock::new(|| ScriptTarget {
    kind: ScriptKind::Pixel,
    title: "Pixel Script",
    inputs: vec![color_input("a"), color_input("b"), color_input("c"), color_input("d")],
    fields: vec![
        UV_FIELD,
        TEXEL_FIELD,
        ScriptField {
            name: field::COLOR,
            ty: ScriptType::Rgba,
            writable: true,
            documentation: "The color this texel outputs (sRGB and alpha). Starts as the wrangled input here.",
        },
        ScriptField {
            name: field::VALUE,
            ty: ScriptType::Scalar,
            writable: true,
            documentation: "The gray this texel outputs. Starts as the luma of the wrangled input here.",
        },
    ],
});

pub static MATERIAL_SCRIPT_TARGET: LazyLock<ScriptTarget> = LazyLock::new(|| {
    ScriptTarget {
    kind: ScriptKind::Material,
    title: "Material Script",
    inputs: vec![
        ScriptInput {
            name: "material",
            kind: ScriptInputKind::Material,
            documentation: "The material to wrangle; read and change its channels through the binding, like p.roughness. Unwired, it is a plain gray material.".to_owned(),
        },
        color_input("a"),
        color_input("b"),
    ],
    fields: vec![
        UV_FIELD,
        TEXEL_FIELD,
        ScriptField {
            name: field::BASE_COLOR,
            ty: ScriptType::Rgba,
            writable: true,
            documentation: "Base color (sRGB); its alpha is the opacity. Written clamped to 0…1.",
        },
        ScriptField {
            name: field::HEIGHT,
            ty: ScriptType::Scalar,
            writable: true,
            documentation: "Height, 0…1. Normals and cavity occlusion are baked from it.",
        },
        ScriptField {
            name: field::ROUGHNESS,
            ty: ScriptType::Scalar,
            writable: true,
            documentation: "Roughness, 0 (mirror) … 1 (matte).",
        },
        ScriptField {
            name: field::METALLIC,
            ty: ScriptType::Scalar,
            writable: true,
            documentation: "Metallic, 0 (dielectric) … 1 (metal).",
        },
        ScriptField {
            name: field::OCCLUSION,
            ty: ScriptType::Scalar,
            writable: true,
            documentation: "Ambient occlusion, 1 fully open … 0 fully shadowed.",
        },
        ScriptField {
            name: field::EMISSIVE,
            ty: ScriptType::Rgba,
            writable: true,
            documentation: "Emitted color (sRGB); alpha is ignored. Written clamped to 0…1.",
        },
    ],
}
});

/// The target description for a script kind.
pub fn script_target(kind: ScriptKind) -> &'static ScriptTarget {
    match kind {
        ScriptKind::Material => &MATERIAL_SCRIPT_TARGET,
        ScriptKind::Pixel => &PIXEL_SCRIPT_TARGET,
    }
}

/// Inputs a wrangle can iterate: colors in a pixel script, the material in a material script.
pub fn wrangle_inputs(target: &ScriptTarget) -> Vec<&ScriptInput> {
    let wanted = if target.kind == ScriptKind::Material { ScriptInputKind::Material } else { ScriptInputKind::Color };
    target.inputs.iter().filter(|input| input.kind == wanted).collect()
}

/// Inputs `sample` and plain names can read.
pub fn color_inputs(target: &ScriptTarget) -> Vec<&ScriptInput> {
    target.inputs.iter().filter(|input| input.kind == ScriptInputKind::Color).collect()
}
