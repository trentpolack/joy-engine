// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The `materiallab` command line: the files it writes, what joy-engine's FORM runtime makes of them, and its exit
//! codes.

use joy_engine::node_graph::io::decode_png;
use serde_json::{
    Value,
    json,
};
use std::path::{
    Path,
    PathBuf,
};
use std::process::Command;

fn app_directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn scratch(name: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!("materiallab-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    directory
}

fn materiallab(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_materiallab")).args(args).output().expect("the binary runs")
}

/// Whether a build stopped for want of a GPU; the tests that need one skip there.
fn lacks_gpu(output: &std::process::Output) -> bool {
    let message = String::from_utf8_lossy(&output.stderr);
    let lacking = message.contains("No GPU adapter is available");
    if lacking {
        eprintln!("skipping GPU test: {message}");
    }
    lacking
}

#[test]
fn builds_an_example_the_engine_reads() {
    let out = scratch("old-brick");
    let input = app_directory().join("presets/old-brick.materiallab");
    let output = materiallab(&[
        input.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--resolution",
        "64",
        "--formats",
        // `formlab`, the swatch's older name, still works in pipelines.
        "engine,formlab,maps,materialx,document",
    ]);
    if lacks_gpu(&output) {
        return;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
    assert!(stdout.contains("Built 64²"), "{stdout}");

    // The engine material and the swatch, through joy-engine's FORM.
    let material: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("old-brick.material.json")).unwrap()).unwrap();
    assert_eq!(material["name"], "Old_Brick");
    joy_engine::form::compile("", &json!({}), Some(&json!([material]))).expect("the engine reads the material");
    let text = std::fs::read_to_string(out.join("old-brick.forminst")).unwrap();
    joy_engine::form::FormInstance::read(&text).expect("the swatch is a FORM instance");
    let swatch: Value = serde_json::from_str(&text).unwrap();
    let geometry =
        joy_engine::form::compile(swatch["source"].as_str().unwrap(), &swatch["overrides"], Some(&swatch["materials"]));
    assert!(geometry.is_ok(), "FORM rejects the swatch: {:?}", geometry.err());

    // Maps: 8-bit color, 16-bit height.
    let height = decode_png(&std::fs::read(out.join("maps/old-brick_height.png")).unwrap()).unwrap();
    assert_eq!((height.width, height.bit_depth(), height.channels), (64, 16, 1));
    let base = decode_png(&std::fs::read(out.join("maps/old-brick_basecolor.png")).unwrap()).unwrap();
    assert_eq!((base.width, base.bit_depth()), (64, 8));
    assert!(std::fs::read_to_string(out.join("old-brick.mtlx")).unwrap().contains("gltf_pbr"));
    assert!(out.join("old-brick.materiallab").exists());
    assert!(out.join("README.txt").exists());
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn imports_materialgen_documents() {
    let out = scratch("bricks");
    let input = app_directory().join("tests/fixtures/bricks.joymat");
    let output = materiallab(&[
        input.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--resolution",
        "32",
        "--formats",
        "engine",
        "--encoding",
        "webp",
        "--normals",
        "directx",
    ]);
    if lacks_gpu(&output) {
        return;
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(stderr.lines().any(|line| line.starts_with("imported: ")), "{stderr}");
    let material: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("bricks.material.json")).unwrap()).unwrap();
    assert!(material["textures"]["baseColor"].as_str().unwrap().starts_with("data:image/webp;base64,"));
    joy_engine::form::compile("", &json!({}), Some(&json!([material]))).expect("the engine reads the material");
    let _ = std::fs::remove_dir_all(&out);
}

#[test]
fn adds_materials_to_form_instances() {
    let folder = scratch("add-to");
    std::fs::create_dir_all(&folder).unwrap();
    let courtyard = folder.join("courtyard.forminst");
    std::fs::write(
        &courtyard,
        json!({"version": 2, "name": "Courtyard", "source": "output(\"Ball\", material(sphere(1, 8), \"Old_Brick\"))"})
            .to_string(),
    )
    .unwrap();

    let input = app_directory().join("presets/old-brick.materiallab");
    let output = materiallab(&[input.to_str().unwrap(), "--resolution", "32", "--add-to", courtyard.to_str().unwrap()]);
    if lacks_gpu(&output) {
        return;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
    assert!(stdout.contains("added Old_Brick to "), "{stdout}");
    // Only the instance changed: nothing went to build/.
    assert!(!stdout.lines().any(|line| line.starts_with("wrote ")), "{stdout}");
    let document: Value = serde_json::from_str(&std::fs::read_to_string(&courtyard).unwrap()).unwrap();
    assert_eq!(document["materials"][1]["name"], "Old_Brick");
    joy_engine::form::compile(document["source"].as_str().unwrap(), &json!({}), Some(&document["materials"])).unwrap();

    // A file that isn't a FORM instance, a version 1 FORM EDITOR document included, is a usage error before anything is
    // built.
    let not_an_instance = folder.join("notes.forminst");
    std::fs::write(&not_an_instance, "{}").unwrap();
    let formlab = folder.join("old.formlab");
    std::fs::write(&formlab, json!({"version": 1, "name": "Old", "source": ""}).to_string()).unwrap();
    for file in [&not_an_instance, &formlab] {
        let output = materiallab(&[input.to_str().unwrap(), "--add-to", file.to_str().unwrap()]);
        assert_eq!(output.status.code(), Some(2), "{}", String::from_utf8_lossy(&output.stderr));
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn bad_arguments_exit_with_two() {
    let input = app_directory().join("presets/old-brick.materiallab");
    let input = input.to_str().unwrap();
    for args in [
        vec![],
        vec![input, "--formats", "engine,gltf"],
        vec![input, "--resolution", "big"],
        vec![input, "--encoding", "jpeg"],
    ] {
        let output = materiallab(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("Usage: materiallab"));
    }
    let output = materiallab(&["/no/such/file.materiallab"]);
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn presets_writes_the_examples_and_checks_them() {
    let presets = app_directory().join("presets");
    let checked = materiallab(&["presets", "--check", "--out", presets.to_str().unwrap()]);
    assert!(checked.status.success(), "{}", String::from_utf8_lossy(&checked.stderr));

    let out = scratch("presets");
    let written = materiallab(&["presets", "--out", out.to_str().unwrap()]);
    assert!(written.status.success(), "{}", String::from_utf8_lossy(&written.stderr));
    assert_eq!(String::from_utf8_lossy(&written.stdout).lines().filter(|line| line.starts_with("wrote ")).count(), 10);
    let original = std::fs::read_to_string(presets.join("lava-rock.materiallab")).unwrap();
    assert_eq!(std::fs::read_to_string(out.join("lava-rock.materiallab")).unwrap(), original);

    // A file that drifted from the code is listed, and the check fails.
    std::fs::write(out.join("denim.materiallab"), "{}").unwrap();
    let stale = materiallab(&["presets", "--check", "--out", out.to_str().unwrap()]);
    assert_eq!(stale.status.code(), Some(1));
    let errors = String::from_utf8_lossy(&stale.stderr);
    assert!(errors.contains("denim.materiallab") && !errors.contains("lava-rock"), "{errors}");
    assert_eq!(materiallab(&["presets", "--color"]).status.code(), Some(2));
    let _ = std::fs::remove_dir_all(&out);
}
