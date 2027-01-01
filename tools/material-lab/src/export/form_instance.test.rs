// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Everything MATERIAL LAB writes for the engine, read back by the engine's own FORM module: materials, and the FORM
// instances that carry them.

use crate::export::engine_material::{
    AlphaMode,
    EngineMaterial,
    check_engine_material,
    engine_reads_materials,
};
use crate::export::form_instance::{
    add_material_to_form_instance,
    create_form_swatch,
};
use crate::export::maps::{
    EngineMaps,
    ImageEncoding,
    MapPixels,
    build_engine_material,
};
use joy_engine::form::FormInstance;
use serde_json::{
    Value,
    json,
};

const SIZE: u32 = 32;

/// A map whose texels come from `texel(x, y)`.
fn map(texel: impl Fn(u32, u32) -> [u8; 4]) -> MapPixels {
    let rgba = (0..SIZE * SIZE).flat_map(|i| texel(i % SIZE, i / SIZE)).collect();
    MapPixels {
        size: SIZE,
        rgba,
    }
}

/// A brick-ish material: varied color, a bumpy normal, rough mortar, no metal, no glow.
fn brick_material(name: &str) -> EngineMaterial {
    let base = map(|x, y| [150 + (x * 3 % 60) as u8, 70 + (y * 5 % 40) as u8, 50, 255]);
    let normal = map(|x, y| [128 + (x % 7) as u8 * 4, 128 - (y % 5) as u8 * 4, 250, 255]);
    let orm = map(|x, y| [200 + ((x + y) % 50) as u8, 180, 0, 255]);
    let emissive = map(|_, _| [0, 0, 0, 255]);
    let maps = EngineMaps {
        base_color: &base,
        normal: &normal,
        orm: &orm,
        emissive: &emissive,
    };
    build_engine_material(name, &maps, AlphaMode::Opaque, 0.5, ImageEncoding::Auto).unwrap().material
}

#[test]
fn engine_materials_are_read_by_the_engine() {
    let material = brick_material("Old Brick");
    assert_eq!(material.name, "Old_Brick");
    assert!(check_engine_material(&material).is_empty());
    // Maps for what varies, factors for what doesn't.
    assert!(material.textures.base_color.is_some() && material.textures.normal.is_some());
    assert!(material.textures.roughness.is_none() && material.textures.metallic.is_none());
    assert_eq!((material.metallic, material.roughness), (0.0, 180.0 / 255.0));
    assert_eq!(material.emissive, vec![0.0, 0.0, 0.0]);

    // The check the tools run (joy-form), and the engine's own reader.
    let palette = json!([material.to_json()]);
    engine_reads_materials(std::slice::from_ref(&material)).unwrap();
    let read = joy_engine::form::read_materials(Some(&palette)).unwrap();
    assert_eq!(read[0]["name"], "Default");
    assert_eq!(read[1]["name"], "Old_Brick");
    assert_eq!(read[1]["textures"]["baseColor"], palette[0]["textures"]["baseColor"]);
}

#[test]
fn swatches_are_form_instances_the_engine_draws_with_their_material() {
    let material = brick_material("Old Brick");
    let swatch = create_form_swatch("Old Brick", &material, 1.5, "Material Lab");
    assert!(swatch.source.starts_with("project meta(name=\"Old Brick\", info=\"MATERIAL LAB / ENGINE MATERIAL\""));
    let instance = FormInstance::read(&swatch.to_text()).unwrap();
    let palette = Value::Array(instance.materials.clone().unwrap());
    let geometry =
        joy_engine::form::compile(&swatch.source, &Value::Object(instance.overrides), Some(&palette)).unwrap();
    assert!(!geometry.positions.is_empty(), "the sphere and the ground tile");
    // Every face wears the material (palette entry 1, after Default).
    assert!(geometry.triangle_materials.iter().all(|&index| index == 1), "{:?}", geometry.triangle_materials);
}

#[test]
fn materials_go_into_existing_form_instances() {
    let original = json!({
        "version": 2,
        "name": "Courtyard",
        "source": "param height = 1 meta(min=0.5, max=4, step=0.5)\nlet ball = sphere(height, 16)\noutput(\"Ball\", material(ball, \"Old_Brick\"))\n",
        "overrides": {"height": 2},
        "materials": [joy_engine::form::default_material(), {"name": "Moss", "baseColor": [0.2, 0.4, 0.1, 1], "metallic": 0, "roughness": 0.9, "emissive": [0, 0, 0], "alphaMode": "OPAQUE", "alphaCutoff": 0.5, "textures": {}}],
        "variants": [],
    });
    let brick = brick_material("Old Brick");
    let added: Value =
        serde_json::from_str(&add_material_to_form_instance(&original.to_string(), &brick).unwrap()).unwrap();
    let names: Vec<&str> = added["materials"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Default", "Moss", "Old_Brick"]);
    for key in ["version", "name", "source", "overrides", "variants"] {
        assert_eq!(added[key], original[key], "{key} is kept");
    }
    joy_engine::form::read_materials(Some(&added["materials"])).unwrap();
    joy_engine::form::compile(added["source"].as_str().unwrap(), &added["overrides"], Some(&added["materials"]))
        .unwrap();

    // Adding it again replaces it, in place.
    let mut glossy = brick.clone();
    glossy.roughness = 0.2;
    glossy.textures.roughness = None;
    let replaced: Value =
        serde_json::from_str(&add_material_to_form_instance(&added.to_string(), &glossy).unwrap()).unwrap();
    assert_eq!(replaced["materials"].as_array().unwrap().len(), 3);
    assert_eq!(replaced["materials"][2]["roughness"], 0.2);

    // An instance without materials gets the Default first, as FORM EDITOR saves it, and one that references its script
    // keeps the reference.
    let bare = json!({"version": 2, "name": "Empty", "form": "courtyard.form"}).to_string();
    let first: Value = serde_json::from_str(&add_material_to_form_instance(&bare, &brick).unwrap()).unwrap();
    assert_eq!(first["form"], "courtyard.form");
    assert_eq!(first["materials"][0]["name"], "Default");
    assert_eq!(first["materials"][1]["name"], "Old_Brick");

    // Only FORM instances: version 1 FORM EDITOR documents say how to convert.
    let formlab = json!({"version": 1, "name": "x", "source": ""}).to_string();
    assert!(add_material_to_form_instance(&formlab, &brick).unwrap_err().contains("FORM EDITOR"));
    assert!(add_material_to_form_instance("{\"version\": 2, \"name\": \"x\"}", &brick).is_err());
    assert!(add_material_to_form_instance("not json", &brick).is_err());
}

#[test]
fn files_on_disk_are_read_by_the_engine() {
    let folder = std::env::temp_dir().join(format!("material-lab-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();

    // A material added to a FORM instance in place.
    let brick = brick_material("Old Brick");
    let courtyard = folder.join("courtyard.forminst");
    std::fs::write(&courtyard, json!({"version": 2, "name": "Courtyard", "source": ""}).to_string()).unwrap();
    crate::export::form_instance::add_material_to_form_instance_file(&courtyard, &brick).unwrap();
    let updated = FormInstance::read(&std::fs::read_to_string(&courtyard).unwrap()).unwrap();
    assert_eq!(updated.materials.unwrap()[1]["name"], "Old_Brick");
    let _ = std::fs::remove_dir_all(&folder);
}
