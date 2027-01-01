// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Exports match tests/fixtures/exports.json byte for byte, and joy-engine's own FORM compiler accepts what they write.
// The fixtures are frozen: they were recorded from the original TypeScript version before it was retired, and nothing
// regenerates them. The one exception is the swatches' FORM: when the engine moved to FORM v2 and `.forminst`
// instances, the recorded swatches were rewritten by a fixed substitution of the script's template (version 2,
// `material(geometry, "Name")` on each output), so their names, numbers and escaping are still the TypeScript
// version's.

use crate::bake::BakeSettings;
use crate::constants::AlphaMode;
use crate::export::build::{
    BakedPixels,
    build_engine_material,
};
use crate::export::engine_material::{
    EngineMaterial,
    check_engine_material,
    engine_limits,
    engine_material_name,
    engine_reads_materials,
    format_bytes,
};
use crate::export::form_instance::create_form_swatch;
use crate::export::maps::{
    ImageEncoding,
    MapPixels,
};
use crate::export::materialx::{
    MaterialXConstants,
    MaterialXMaps,
    create_materialx,
};
use crate::export::names::slug;
use joy_engine::node_graph::json;
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../tests/fixtures/exports.json")).unwrap()
}

fn uniform(size: u32, rgba: &[u8]) -> MapPixels {
    MapPixels {
        size,
        rgba: rgba.iter().copied().cycle().take((size * size * 4) as usize).collect(),
    }
}

/// A map whose color channels change from texel to texel.
fn varying(size: u32, rgba: [u8; 4]) -> MapPixels {
    let mut map = uniform(size, &rgba);
    for (index, texel) in map.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        for channel in 0..3 {
            texel[channel] = ((usize::from(rgba[channel]) + index * 7) % 256) as u8;
        }
    }
    map
}

fn baked(base: &[u8], normal: &[u8], orm: &[u8], emissive: &[u8], size: u32) -> BakedPixels {
    BakedPixels {
        base_color: uniform(size, base),
        normal: uniform(size, normal),
        orm: uniform(size, orm),
        emissive: uniform(size, emissive),
        height: vec![0.5; (size * size) as usize],
    }
}

fn bytes(value: &Value) -> Vec<u8> {
    value.as_array().unwrap().iter().map(|byte| byte.as_u64().unwrap() as u8).collect()
}

fn settings(value: &Value) -> BakeSettings {
    BakeSettings {
        alpha_mode: AlphaMode::from_name(value["alphaMode"].as_str().unwrap()),
        alpha_cutoff: value["alphaCutoff"].as_f64().unwrap(),
        ..BakeSettings::default()
    }
}

/// joy-engine's own material reader (its FORM runtime) on the materials.
fn engine_reads(materials: &[EngineMaterial]) -> Result<(), String> {
    engine_reads_materials(materials)
}

#[test]
fn names_match_the_recorded_names() {
    for case in fixture()["names"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        assert_eq!(slug(name), case["slug"].as_str().unwrap(), "slug of {name:?}");
        assert_eq!(engine_material_name(name), case["engine"].as_str().unwrap(), "engine name of {name:?}");
    }
    assert_eq!(engine_material_name(&"x".repeat(80)).len(), engine_limits::NAME_LENGTH);
    for case in fixture()["bytes"].as_array().unwrap() {
        assert_eq!(format_bytes(case["bytes"].as_u64().unwrap() as usize), case["text"].as_str().unwrap());
    }
}

#[test]
fn uniform_bakes_become_the_same_engine_materials() {
    for case in fixture()["bakes"].as_array().unwrap() {
        let label = case["label"].as_str().unwrap();
        let pixels =
            baked(&bytes(&case["base"]), &bytes(&case["normal"]), &bytes(&case["orm"]), &bytes(&case["emissive"]), 4);
        let built = build_engine_material(label, &pixels, &settings(&case["settings"]), ImageEncoding::Png).unwrap();
        let text = format!("{}\n", json::stringify_pretty(&built.material.to_json()));
        assert_eq!(text, case["json"].as_str().unwrap(), "{label}");
        assert_eq!(check_engine_material(&built.material).is_empty(), case["problems"].as_array().unwrap().is_empty());
        engine_reads(&[built.material]).unwrap_or_else(|error| panic!("{label}: the engine refuses it: {error}"));
    }
}

#[test]
fn varying_channels_become_embedded_maps_the_engine_reads() {
    let pixels = BakedPixels {
        base_color: varying(8, [120, 60, 30, 255]),
        normal: varying(8, [100, 140, 240, 255]),
        orm: varying(8, [200, 90, 40, 255]),
        emissive: varying(8, [10, 0, 0, 255]),
        height: vec![0.5; 64],
    };
    let built = build_engine_material("Busy", &pixels, &BakeSettings::default(), ImageEncoding::Png).unwrap();
    let textures = built.material.to_json()["textures"].clone();
    for slot in ["baseColor", "normal", "roughness", "metallic", "ao", "emissive"] {
        assert!(textures[slot].as_str().unwrap().starts_with("data:image/png;base64,"), "{slot}");
    }
    // A map multiplies its factor, so the factor stays 1.
    assert_eq!(built.material.roughness, 1.0);
    assert_eq!(built.budget.len(), 6);
    assert!(check_engine_material(&built.material).is_empty());
    engine_reads(std::slice::from_ref(&built.material)).unwrap();

    // WebP (lossless here) is accepted too.
    let webp = build_engine_material("Busy", &pixels, &BakeSettings::default(), ImageEncoding::Webp).unwrap();
    assert!(webp.material.textures.base_color.as_ref().unwrap().starts_with("data:image/webp;base64,"));
    assert!(check_engine_material(&webp.material).is_empty());
    engine_reads(&[webp.material]).unwrap();
}

#[test]
fn the_checker_rejects_what_the_engine_rejects() {
    let pixels = BakedPixels {
        base_color: varying(4, [1, 2, 3, 255]),
        ..baked(&[0, 0, 0, 255], &[128, 128, 255, 255], &[255, 128, 0, 255], &[0, 0, 0, 255], 4)
    };
    let material =
        build_engine_material("Busy", &pixels, &BakeSettings::default(), ImageEncoding::Png).unwrap().material;
    let mut bad_name = material.clone();
    bad_name.name = "has space".into();
    let mut bad_factor = material.clone();
    bad_factor.roughness = 1.5;
    let mut bad_texture = material.clone();
    bad_texture.textures.base_color = Some("data:image/gif;base64,AAAA".into());
    let mut too_big = material.clone();
    too_big.textures.base_color =
        Some(format!("data:image/png;base64,{}", "A".repeat(engine_limits::TEXTURE_BYTES * 4 / 3 + 8)));
    // An oversized PNG can try WebP; an oversized WebP can only be smaller.
    let advice = |material: &EngineMaterial| check_engine_material(material)[0].message.clone();
    assert!(advice(&too_big).ends_with("Export smaller or as WebP."), "{}", advice(&too_big));
    let mut too_big_webp = material.clone();
    too_big_webp.textures.base_color =
        Some(format!("data:image/webp;base64,{}", "A".repeat(engine_limits::TEXTURE_BYTES * 4 / 3 + 8)));
    assert!(advice(&too_big_webp).ends_with("per map. Export smaller."), "{}", advice(&too_big_webp));
    for (label, candidate) in [("name", bad_name), ("factor", bad_factor), ("texture", bad_texture), ("size", too_big)]
    {
        assert!(!check_engine_material(&candidate).is_empty(), "the checker accepts a bad {label}");
        assert!(engine_reads(&[candidate]).is_err(), "the engine accepts a bad {label}");
    }
}

#[test]
fn swatches_match_the_recorded_files_and_are_form_instances() {
    let pixels = baked(&[150, 60, 40, 255], &[128, 128, 255, 255], &[255, 200, 0, 255], &[0, 0, 0, 255], 2);
    let material =
        build_engine_material("Old Brick", &pixels, &BakeSettings::default(), ImageEncoding::Png).unwrap().material;
    for case in fixture()["swatches"].as_array().unwrap() {
        let swatch = create_form_swatch(
            case["name"].as_str().unwrap(),
            &material,
            case["tile"].as_f64().unwrap(),
            "Material Lab",
        );
        assert_eq!(swatch.to_text(), case["text"].as_str().unwrap(), "{}", case["name"]);
        let instance = joy_engine::form::FormInstance::read(&swatch.to_text());
        assert!(instance.is_ok(), "{}: FORM rejects the instance: {:?}", case["name"], instance.err());
        let palette = Value::Array(swatch.materials.iter().map(EngineMaterial::to_json).collect());
        let compiled = joy_engine::form::compile(&swatch.source, &serde_json::json!({}), Some(&palette));
        assert!(compiled.is_ok(), "{}: FORM rejects the swatch: {:?}", case["name"], compiled.err());
    }
    assert_eq!(swatch_names(&material), vec!["Default", "Old_Brick"]);
}

fn swatch_names(material: &EngineMaterial) -> Vec<String> {
    create_form_swatch("Old Brick", material, 2.0, "Material Lab")
        .materials
        .into_iter()
        .map(|material| material.name)
        .collect()
}

#[test]
fn materialx_matches_the_recorded_files() {
    for case in fixture()["materialx"].as_array().unwrap() {
        let text = |key: &str| case["maps"][key].as_str().map(str::to_owned);
        let numbers = |key: &str| -> [f64; 3] {
            let values: Vec<f64> =
                case["constants"][key].as_array().unwrap().iter().map(|value| value.as_f64().unwrap()).collect();
            [values[0], values[1], values[2]]
        };
        let document = create_materialx(
            case["name"].as_str().unwrap(),
            &MaterialXMaps {
                base_color: text("baseColor"),
                normal: text("normal"),
                orm: text("orm"),
                emissive: text("emissive"),
            },
            &MaterialXConstants {
                base_color: numbers("baseColor"),
                metallic: case["constants"]["metallic"].as_f64().unwrap(),
                roughness: case["constants"]["roughness"].as_f64().unwrap(),
                emissive: numbers("emissive"),
                alpha: case["constants"]["alpha"].as_f64().unwrap(),
            },
        );
        assert_eq!(document, case["text"].as_str().unwrap());
    }
}
