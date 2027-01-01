// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! FORM instances (`.forminst`): a swatch that shows a material in the engine's own viewport, and adding a material to
//! an instance that already exists.

use crate::export::engine_material::{
    EngineMaterial,
    default_form_material,
    engine_limits,
};
use joy_engine::math::deterministic;
use joy_engine::node_graph::{
    js,
    json,
};
use serde_json::{
    Map,
    Value,
};
use std::path::Path;

/// `.forminst`, the extension FORM EDITOR, Joy Editor and levels open.
pub use joy_engine::form::{
    FORM_INSTANCE_EXTENSION,
    FORM_INSTANCE_VERSION,
};

/// The id the tools' command lines (`--formats`) give the swatch.
pub const SWATCH_FORMAT: &str = "forminst";

/// The swatch's id before FORM instances, still taken so existing pipelines keep working.
pub const OLD_SWATCH_FORMAT: &str = "formlab";

// FORM's limits on document names and project metadata.
const NAME_LIMIT: usize = 120;
const TITLE_LIMIT: usize = 120;

// The swatch's ground is at least this wide, in meters, and its script parameters keep to these ranges.
const GROUND_METERS: f64 = 4.0;
const GROUND_LIMIT: (f64, f64) = (1.0, 40.0);
const TILE_LIMIT: (f64, f64) = (0.05, 16.0);

/// A FORM instance that packs its script (`FormInstance` in joy-engine's `crates/joy-form/src/instance.rs`, version 2):
/// a FORM script plus the materials it can use.
#[derive(Clone, Debug, PartialEq)]
pub struct FormInstanceDocument {
    pub name: String,
    pub source: String,
    pub materials: Vec<EngineMaterial>,
}

impl FormInstanceDocument {
    /// `{version: 2, name, source, overrides: {}, materials}`.
    pub fn to_json(&self) -> Value {
        let mut object = Map::new();
        object.insert("version".into(), Value::from(FORM_INSTANCE_VERSION));
        object.insert("name".into(), Value::from(self.name.clone()));
        object.insert("source".into(), Value::from(self.source.clone()));
        object.insert("overrides".into(), Value::Object(Map::new()));
        object.insert("materials".into(), Value::Array(self.materials.iter().map(EngineMaterial::to_json).collect()));
        Value::Object(object)
    }

    /// The file's text (compact JSON).
    pub fn to_text(&self) -> String {
        json::stringify(&self.to_json())
    }
}

/// The first `limit` UTF-16 code units of `text` (JavaScript's `slice`), never splitting a character.
fn slice_utf16(text: &str, limit: usize) -> String {
    let mut units = 0;
    text.chars()
        .take_while(|character| {
            units += character.len_utf16();
            units <= limit
        })
        .collect()
}

fn round_to(value: f64, decimals: i32) -> f64 {
    let scale = deterministic::powi(10.0, decimals);
    js::round(value * scale) / scale
}

/// A FORM double-quoted string (JSON escapes, single line).
fn form_string(text: &str) -> String {
    let mut single = String::new();
    let mut in_break = false;
    for character in text.chars() {
        if character == '\r' || character == '\n' {
            if !in_break {
                single.push(' ');
            }
            in_break = true;
        } else {
            single.push(character);
            in_break = false;
        }
    }
    json::stringify(&Value::String(single))
}

/// A FORM instance that shows `material` on a sphere resting on a ground plane, at the material's real-world tile size:
/// open it in FORM EDITOR (or Joy Editor) to see the material in the engine's own viewport, then keep it as a starting
/// point or copy the material into another instance. Scripts use it with `material(geometry, "<name>")`. `made_by`
/// names the tool in the document's header ("Material Lab").
///
/// FORM's `sphere` lays UVs 0…1 over the whole shape, so the swatch scales its `uv` attribute by how many tiles fit,
/// and builds the ground's UVs itself; the engine samples materials with repeat wrapping. Whole repeat counts around
/// the sphere keep its seam invisible. `tile` is a script parameter, so the scale can be tried out in FORM EDITOR.
pub fn create_form_swatch(
    name: &str,
    material: &EngineMaterial,
    tile_meters: f64,
    made_by: &str,
) -> FormInstanceDocument {
    let document_name = slice_utf16(name, NAME_LIMIT);
    let title = format!("{}.", slice_utf16(&name.to_uppercase(), TITLE_LIMIT - 1));
    let tile = round_to(tile_meters.clamp(TILE_LIMIT.0, TILE_LIMIT.1), 2);
    let ground = round_to(js::max(GROUND_METERS, tile * 2.0).clamp(GROUND_LIMIT.0, GROUND_LIMIT.1), 1);
    let number = js::number_to_string;
    let lines = [
        format!(
            "project meta(name={}, info={}, title={})",
            form_string(&document_name),
            form_string(&format!("{} / ENGINE MATERIAL", made_by.to_uppercase())),
            form_string(&title)
        ),
        String::new(),
        format!("# Made in {made_by}. The material is \"{}\" in this instance's", material.name),
        format!("# Materials tab. Use it in a script with material(geometry, \"{}\"), or copy", material.name),
        "# it into another .forminst.".into(),
        "param radius = 1 meta(min=0.25, max=4, step=0.05)".into(),
        format!(
            "param ground = {} meta(min={}, max={}, step=0.5)",
            number(ground),
            number(GROUND_LIMIT.0),
            number(GROUND_LIMIT.1)
        ),
        format!(
            "param tile = {} meta(min={}, max={}, step=0.05)",
            number(tile),
            number(TILE_LIMIT.0),
            number(TILE_LIMIT.1)
        ),
        String::new(),
        "# A sphere with the material repeated a whole number of times around it.".into(),
        "let ball = translate(sphere(radius, 64), vector(0, radius, 0))".into(),
        "wrangle points in ball as point {".into(),
        "  point.uv = vector(point.uv.x*max(1, round(tau*radius/tile)), point.uv.y*max(1, round(pi*radius/tile)), 0)"
            .into(),
        "}".into(),
        format!("output(\"Sphere\", material(ball, {}))", form_string(&material.name)),
        String::new(),
        "# A ground plane with one repeat per tile.".into(),
        "let half = ground/2".into(),
        "let repeats = ground/tile".into(),
        "let floor = geometry()".into(),
        "let a = addPoint(floor, vector(-half, 0, -half))".into(),
        "let b = addPoint(floor, vector(half, 0, -half))".into(),
        "let c = addPoint(floor, vector(half, 0, half))".into(),
        "let d = addPoint(floor, vector(-half, 0, half))".into(),
        "addFace(floor, a, c, b)".into(),
        "addFace(floor, a, d, c)".into(),
        "addAttribute(floor, \"points\", \"uv\", vector(0, 0, 0))".into(),
        "setAttribute(floor, \"points\", \"uv\", b, vector(repeats, 0, 0))".into(),
        "setAttribute(floor, \"points\", \"uv\", c, vector(repeats, repeats, 0))".into(),
        "setAttribute(floor, \"points\", \"uv\", d, vector(0, repeats, 0))".into(),
        format!("output(\"Ground\", material(floor, {}))", form_string(&material.name)),
        String::new(),
    ];
    FormInstanceDocument {
        name: document_name,
        source: lines.join("\n"),
        materials: vec![default_form_material(), material.clone()],
    }
}

/// Add `material` to the FORM instance `text`, replacing a material of the same name, and return the instance's new
/// text. Everything else stays as it was: its script (packed or referenced), overrides, variants and other materials,
/// in their order; an instance without materials gets FORM's Default first, as FORM EDITOR would save it. The result is
/// checked with the engine's own instance reader (`joy-form`), so an instance the engine would refuse (too many
/// materials, more than 32 MB of maps) is an error here instead. A version 1 `.formlab` document is refused with how to
/// make it an instance.
pub fn add_material_to_form_instance(text: &str, material: &EngineMaterial) -> Result<String, String> {
    let not_an_instance = || {
        "That isn't a FORM instance (a .forminst with version 2, a name, and a script path or packed source)."
            .to_owned()
    };
    let mut document: Value = serde_json::from_str(text).map_err(|_| not_an_instance())?;
    let record = document.as_object_mut().ok_or_else(not_an_instance)?;
    let version = record.get("version").and_then(Value::as_f64);
    if version == Some(1.0) {
        return Err("That's a FORM EDITOR document (version 1), which the engine no longer reads. Open it in FORM \
                    EDITOR, which saves it as a .forminst, and add the material to that."
            .to_owned());
    }
    let has_script =
        record.get("source").is_some_and(Value::is_string) || record.get("form").is_some_and(Value::is_string);
    let is_instance =
        version == Some(FORM_INSTANCE_VERSION as f64) && record.get("name").is_some_and(Value::is_string) && has_script;
    if !is_instance {
        return Err(not_an_instance());
    }
    let materials = record
        .entry("materials")
        .or_insert_with(|| Value::Array(vec![default_form_material().to_json()]))
        .as_array_mut()
        .ok_or("The instance's materials aren't a list.")?;
    let same_name =
        materials.iter().position(|existing| existing.get("name").and_then(Value::as_str) == Some(&material.name));
    match same_name {
        Some(index) => materials[index] = material.to_json(),
        None if materials.len() >= engine_limits::MATERIALS => {
            return Err(format!("The instance already has {} materials, the most the engine reads.", materials.len()));
        }
        None => materials.push(material.to_json()),
    }
    let updated = json::stringify(&document);
    joy_engine::form::FormInstance::read(&updated)
        .map_err(|error| format!("The engine wouldn't read the instance: {error}"))?;
    Ok(updated)
}

/// [`add_material_to_form_instance`] on the instance at `path`, written back in place (through a temporary file, so a
/// failure leaves it as it was).
pub fn add_material_to_form_instance_file(path: &Path, material: &EngineMaterial) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("Can't read {}: {error}", path.display()))?;
    let updated =
        add_material_to_form_instance(&text, material).map_err(|error| format!("{}: {error}", path.display()))?;
    joy_engine::node_graph::io::write_file(path, updated.as_bytes())
}

#[cfg(test)]
#[path = "form_instance.test.rs"]
mod tests;
