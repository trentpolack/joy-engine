// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! joy-engine's material record, the names it accepts and the limits it enforces on embedded maps.

use crate::export::ascii_fold::nfkd_ascii;
use joy_engine::form::{
    DEFAULT_MATERIAL_NAME,
    is_material_name,
};
use joy_engine::node_graph::js;
use serde::{
    Serialize,
    Serializer,
};

/// Engine material alpha modes (the `alphaMode` joy-engine's `read_materials` takes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AlphaMode {
    #[default]
    Opaque,
    Mask,
    Blend,
}

impl AlphaMode {
    /// The engine's spelling, which Material Lab stores too.
    pub fn as_str(self) -> &'static str {
        match self {
            AlphaMode::Opaque => "OPAQUE",
            AlphaMode::Mask => "MASK",
            AlphaMode::Blend => "BLEND",
        }
    }

    /// Mask and Blend by name; anything else is Opaque.
    pub fn from_name(name: &str) -> AlphaMode {
        match name {
            "MASK" => AlphaMode::Mask,
            "BLEND" => AlphaMode::Blend,
            _ => AlphaMode::Opaque,
        }
    }
}

/// joy-engine's material record (`FormMaterial` in the engine's `crates/joy-form/src/materials.rs`, read by
/// `form::read_materials`): linear factors in 0…1 that multiply optional embedded textures. FORM instances keep these
/// in their `materials`; scripts give geometry one with `material(geometry, "Name")`, and the renderer's layered
/// shading model samples the maps.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineMaterial {
    pub name: String,
    pub base_color: Vec<f64>,
    pub metallic: f64,
    pub roughness: f64,
    pub emissive: Vec<f64>,
    #[serde(serialize_with = "alpha_mode_name")]
    pub alpha_mode: AlphaMode,
    pub alpha_cutoff: f64,
    pub textures: EngineMaterialTextures,
}

fn alpha_mode_name<S: Serializer>(mode: &AlphaMode, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(mode.as_str())
}

/// Embedded images (`data:image/png|jpeg|webp;base64,…`) or none. Color maps are sRGB; normal, metallic, roughness and
/// occlusion are linear, and the engine reads metallic, roughness and occlusion from their red channel.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineMaterialTextures {
    pub base_color: Option<String>,
    pub normal: Option<String>,
    pub emissive: Option<String>,
    pub metallic: Option<String>,
    pub roughness: Option<String>,
    pub ao: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EngineTextureSlot {
    BaseColor,
    Normal,
    Emissive,
    Metallic,
    Roughness,
    Ao,
}

impl EngineTextureSlot {
    pub const ALL: [EngineTextureSlot; 6] = [
        EngineTextureSlot::BaseColor,
        EngineTextureSlot::Normal,
        EngineTextureSlot::Emissive,
        EngineTextureSlot::Metallic,
        EngineTextureSlot::Roughness,
        EngineTextureSlot::Ao,
    ];

    /// The slot's key in the material's `textures`.
    pub fn id(self) -> &'static str {
        match self {
            EngineTextureSlot::BaseColor => "baseColor",
            EngineTextureSlot::Normal => "normal",
            EngineTextureSlot::Emissive => "emissive",
            EngineTextureSlot::Metallic => "metallic",
            EngineTextureSlot::Roughness => "roughness",
            EngineTextureSlot::Ao => "ao",
        }
    }
}

impl EngineMaterialTextures {
    pub fn get(&self, slot: EngineTextureSlot) -> Option<&String> {
        match slot {
            EngineTextureSlot::BaseColor => self.base_color.as_ref(),
            EngineTextureSlot::Normal => self.normal.as_ref(),
            EngineTextureSlot::Emissive => self.emissive.as_ref(),
            EngineTextureSlot::Metallic => self.metallic.as_ref(),
            EngineTextureSlot::Roughness => self.roughness.as_ref(),
            EngineTextureSlot::Ao => self.ao.as_ref(),
        }
    }

    pub fn set(&mut self, slot: EngineTextureSlot, source: Option<String>) {
        let target = match slot {
            EngineTextureSlot::BaseColor => &mut self.base_color,
            EngineTextureSlot::Normal => &mut self.normal,
            EngineTextureSlot::Emissive => &mut self.emissive,
            EngineTextureSlot::Metallic => &mut self.metallic,
            EngineTextureSlot::Roughness => &mut self.roughness,
            EngineTextureSlot::Ao => &mut self.ao,
        };
        *target = source;
    }
}

/// The engine's limits on a FORM palette's materials. It counts in decimal megabytes.
pub mod engine_limits {
    pub use joy_engine::form::{
        DOCUMENT_MATERIALS as MATERIALS,
        DOCUMENT_TEXTURE_BYTES as TEXTURE_BYTES,
        DOCUMENT_TOTAL_TEXTURE_BYTES as TOTAL_TEXTURE_BYTES,
        MATERIAL_NAME_LENGTH as NAME_LENGTH,
    };
}

/// The engine identifier for a material name: ASCII letters, digits and underscores, starting with a letter or
/// underscore, at most 64 characters. "Painted Metal (old)" becomes "Painted_Metal_old".
pub fn engine_material_name(name: &str) -> String {
    let ascii = nfkd_ascii(name);
    let mut identifier = String::new();
    let mut in_run = false;
    for character in ascii.chars() {
        if character.is_ascii_alphanumeric() || character == '_' {
            identifier.push(character);
            in_run = false;
        } else if !in_run {
            identifier.push('_');
            in_run = true;
        }
    }
    let mut identifier = identifier.trim_matches('_').to_owned();
    if identifier.is_empty() {
        identifier = "Material".to_owned();
    }
    if identifier.starts_with(|character: char| character.is_ascii_digit()) {
        identifier = format!("M_{identifier}");
    }
    identifier.truncate(engine_limits::NAME_LENGTH);
    if identifier == DEFAULT_MATERIAL_NAME { "Default_Material".to_owned() } else { identifier }
}

/// One problem with a material, worded for the export dialog.
#[derive(Clone, Debug, PartialEq)]
pub struct EngineMaterialProblem {
    pub slot: Option<EngineTextureSlot>,
    pub message: String,
}

fn is_image_data_url(source: &str) -> bool {
    ["png", "jpeg", "webp"].iter().any(|kind| source.starts_with(&format!("data:image/{kind};base64,")))
}

/// Check a material against the engine's rules (the same checks as `read_materials`), returning every problem rather
/// than the first.
pub fn check_engine_material(material: &EngineMaterial) -> Vec<EngineMaterialProblem> {
    let mut problems = Vec::new();
    let problem = |slot, message: String| EngineMaterialProblem {
        slot,
        message,
    };
    if !is_material_name(&material.name) {
        problems.push(problem(
            None,
            format!(
                "\"{}\" isn't a valid engine material name (ASCII identifier, at most 64 characters).",
                material.name
            ),
        ));
    }
    let unit = |value: &f64| value.is_finite() && (0.0..=1.0).contains(value);
    if material.base_color.len() != 4 || !material.base_color.iter().all(unit) {
        problems.push(problem(None, "Base color must be four numbers from 0 to 1.".to_owned()));
    }
    if material.emissive.len() != 3 || !material.emissive.iter().all(unit) {
        problems.push(problem(None, "Emissive must be three numbers from 0 to 1.".to_owned()));
    }
    if !unit(&material.metallic) || !unit(&material.roughness) || !unit(&material.alpha_cutoff) {
        problems.push(problem(None, "Metallic, roughness and alpha cutoff must be from 0 to 1.".to_owned()));
    }
    let mut total = 0;
    for slot in EngineTextureSlot::ALL {
        let Some(source) = material.textures.get(slot) else { continue };
        let id = slot.id();
        if !is_image_data_url(source) {
            problems.push(problem(Some(slot), format!("The {id} map must be an embedded PNG, JPEG or WebP.")));
            continue;
        }
        let bytes = data_url_byte_length(source);
        total += bytes;
        if bytes > engine_limits::TEXTURE_BYTES {
            // WebP is the smallest encoding there is; past that, only a lower resolution helps.
            let advice =
                if source.starts_with("data:image/webp") { "Export smaller." } else { "Export smaller or as WebP." };
            problems.push(problem(
                Some(slot),
                format!(
                    "The {id} map is {}; the engine embeds at most {} per map. {advice}",
                    format_bytes(bytes),
                    format_bytes(engine_limits::TEXTURE_BYTES)
                ),
            ));
        }
    }
    if total > engine_limits::TOTAL_TEXTURE_BYTES {
        problems.push(problem(
            None,
            format!(
                "The maps total {}; the engine embeds at most {} per document.",
                format_bytes(total),
                format_bytes(engine_limits::TOTAL_TEXTURE_BYTES)
            ),
        ));
    }
    problems
}

/// The decoded size of a base64 data URL's payload, without decoding it (as the engine counts it).
pub fn data_url_byte_length(source: &str) -> usize {
    let comma = source.find(',').map_or(-1, |index| index as i64);
    let payload_length = source.len() as i64 - comma - 1;
    let padding = if source.ends_with("==") {
        2
    } else if source.ends_with('=') {
        1
    } else {
        0
    };
    ((payload_length * 3 / 4) - padding).max(0) as usize
}

const MEGABYTE: f64 = 1_000_000.0;
const KILOBYTE: f64 = 1_000.0;

/// A byte count in decimal units, as the engine words its limits ("4 MB").
pub fn format_bytes(bytes: usize) -> String {
    let bytes = bytes as f64;
    if bytes >= MEGABYTE {
        return format!("{} MB", js::to_fixed(bytes / MEGABYTE, 1));
    }
    format!("{} KB", js::max(1.0, js::round(bytes / KILOBYTE)))
}

/// FORM's Default material (`form::default_material` in the engine); the engine keeps it first in every document.
pub fn default_form_material() -> EngineMaterial {
    EngineMaterial {
        name: DEFAULT_MATERIAL_NAME.to_owned(),
        base_color: vec![1.0, 1.0, 1.0, 1.0],
        metallic: 0.0,
        roughness: 1.0,
        emissive: vec![0.0, 0.0, 0.0],
        alpha_mode: AlphaMode::Opaque,
        alpha_cutoff: 0.5,
        textures: EngineMaterialTextures::default(),
    }
}

impl EngineMaterial {
    /// The material as JSON, in the engine's field order.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).expect("materials are plain data")
    }

    /// A `.material.json` file's text: the record, indented, with a final newline.
    pub fn to_file_text(&self) -> String {
        format!("{}\n", joy_engine::node_graph::json::stringify_pretty(&self.to_json()))
    }
}

/// The extension of a material record on its own.
pub const MATERIAL_FILE_EXTENSION: &str = ".material.json";

/// What joy-engine's own material reader (in its FORM runtime) makes of a palette: `Ok` when it accepts every material,
/// or its first complaint.
pub fn engine_reads_materials(materials: &[EngineMaterial]) -> Result<(), String> {
    let palette = serde_json::Value::Array(materials.iter().map(EngineMaterial::to_json).collect());
    joy_engine::form::read_materials(Some(&palette)).map(|_| ()).map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "engine_material.test.rs"]
mod tests;
