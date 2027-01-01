// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// GPU checks: every kernel compiles, every node type evaluates (twice, to the same bits, with finite values), every
// example builds, bakes read back whole for the preview, and every node type's and example's output matches the
// per-channel statistics in tests/fixtures/gpu-stats.json. Those are frozen: the original web version's results on
// SwiftShader, recorded before it was retired; nothing regenerates them. Small sizes keep the tests quick on a
// software GPU.
//
// SwiftShader still matches them exactly, Mesa's lavapipe (Vulkan) and llvmpipe through wgpu's OpenGL backend well
// within the tolerances. A container without a Vulkan driver falls back to the OpenGL one, which also calls itself
// llvmpipe, so failures name the adapter they ran on.

use crate::bake::{
    BAKE_KERNELS,
    BakeOptions,
    BakeSettings,
    bake_material,
    display_field,
};
use crate::constants::{
    node_type,
    port,
    port_type,
};
use crate::document::parse_material_document;
use crate::gpu::builtin_kernels;
use crate::gpu::executor::{
    MaterialExecutor,
    MaterialScene,
};
use crate::gpu::kernel::KernelSpec;
use crate::gpu::lab_gpu::LabGpu;
use crate::gpu::readback::{
    read_field,
    read_rgba8,
};
use crate::gpu::textures::Field;
use crate::gpu::textures::NodeValue;
use crate::nodes::{
    LabRegistry,
    create_registry,
};
use crate::presets::EXAMPLES;
use crate::preview::material::{
    BakedMapPixels,
    read_mip_chains,
};
use crate::script::{
    DEFAULT_MATERIAL_SCRIPT,
    DEFAULT_PIXEL_SCRIPT,
};
use crate::settings::MaterialSettings;
use joy_engine::math::deterministic;
use joy_engine::node_graph::io::{
    PngData,
    PngImage,
    bytes_to_base64,
    encode_png,
};
use joy_engine::node_graph::{
    EvaluateOptions,
    Graph,
    GraphAsset,
    PortRef,
    params,
};
use std::collections::BTreeMap;
use std::sync::{
    Arc,
    OnceLock,
};

const SIZE: u32 = 32;

/// The GPU the tests share, or `None` (with a note) on a machine without an adapter.
fn gpu() -> Option<Arc<LabGpu>> {
    static GPU: OnceLock<Option<Arc<LabGpu>>> = OnceLock::new();
    GPU.get_or_init(|| LabGpu::headless().inspect_err(|error| eprintln!("skipping GPU tests: {error}")).ok()).clone()
}

fn registry() -> Arc<LabRegistry> {
    static REGISTRY: OnceLock<Arc<LabRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Arc::new(create_registry())).clone()
}

#[test]
fn every_kernel_compiles() {
    let Some(gpu) = gpu() else {
        return;
    };
    let registry = registry();
    let mut kernels: Vec<KernelSpec> = Vec::new();
    for definition in registry.all() {
        kernels.extend(definition.host.kernels.iter().map(|kernel| (*kernel).clone()));
        if let Some(dynamic) = definition.host.dynamic_kernels {
            let script = if definition.id == node_type::SCRIPT_MATERIAL {
                DEFAULT_MATERIAL_SCRIPT
            } else {
                DEFAULT_PIXEL_SCRIPT
            };
            kernels.extend(dynamic(&params! { "script" => script }).expect("the default script compiles"));
        }
    }
    kernels.extend(builtin_kernels::ALL.iter().map(|kernel| (*kernel).clone()));
    kernels.extend(BAKE_KERNELS.iter().map(|kernel| (*kernel).clone()));
    let refs: Vec<&KernelSpec> = kernels.iter().collect();
    gpu.compile_all(&refs);
    let failures: Vec<String> =
        kernels.iter().filter_map(|kernel| gpu.compile(kernel).err()).map(|error| error.to_string()).collect();
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// A 16-bit color gradient with a bump, to exercise PNG decoding.
fn sample_assets() -> BTreeMap<String, GraphAsset> {
    let size = 64u32;
    let mut data = Vec::new();
    for y in 0..size {
        for x in 0..size {
            let (from_center_x, from_center_y) = (f64::from(x as i32 - 32), f64::from(y as i32 - 32));
            let distance_squared = (from_center_x * from_center_x) + (from_center_y * from_center_y);
            let bump = deterministic::exp(-(distance_squared) / 200.0);
            data.push((f64::from(x) / f64::from(size) * 65535.0).round() as u16);
            data.push((f64::from(y) / f64::from(size) * 65535.0).round() as u16);
            data.push((bump * 65535.0).round() as u16);
        }
    }
    let png = encode_png(&PngImage {
        width: size,
        height: size,
        channels: 3,
        data: PngData::Bits16(data),
    })
    .unwrap();
    let asset = GraphAsset {
        name: "sample.png".into(),
        mime: "image/png".into(),
        data: bytes_to_base64(&png),
    };
    BTreeMap::from([("sample".to_owned(), asset)])
}

/// The node under test with every input wired: gray from a noise, color from a gradient map of it, materials from a
/// composed test material.
fn test_graph(registry: &LabRegistry, type_id: &str) -> (Graph, String) {
    let mut graph = Graph::new();
    let definition = registry.get(type_id).unwrap();
    let target = graph.add_node(definition, (600.0, 0.0));
    let noise = graph.add_node_with(
        registry.get(node_type::NOISE).unwrap(),
        (0.0, 0.0),
        &params! { "scale" => 4, "octaves" => 5 },
    );
    let color = graph.add_node(registry.get(node_type::GRADIENT_MAP).unwrap(), (0.0, 200.0));
    let connect = |graph: &mut Graph, from: &str, to: &str, port: &str| {
        graph.connect(registry, PortRef::new(from, port::OUT), PortRef::new(to, port)).expect("test wiring is valid");
    };
    connect(&mut graph, &noise, &color, port::IN);
    let material = graph.add_node(registry.get(node_type::MATERIAL_COMPOSE).unwrap(), (300.0, 0.0));
    connect(&mut graph, &color, &material, "baseColor");
    connect(&mut graph, &noise, &material, port::HEIGHT);
    connect(&mut graph, &noise, &material, "roughness");
    for input in &definition.inputs {
        let source = match input.port_type.as_str() {
            port_type::MATERIAL => &material,
            port_type::COLOR => &color,
            _ => &noise,
        };
        connect(&mut graph, source, &target, &input.id);
    }
    if type_id == node_type::IMAGE {
        graph.node_mut(&target).unwrap().params.insert("image".into(), "sample".into());
    }
    (graph, target)
}

/// Every field a value holds: one for a field, three for a material.
fn fields_of(value: &NodeValue) -> Vec<&Field> {
    match value {
        NodeValue::Field(field) => vec![field],
        NodeValue::Material(material) => material.fields().to_vec(),
    }
}

/// Every output field of a node as raw f32 bits.
fn read_outputs(gpu: &LabGpu, executor: &MaterialExecutor, node: &str) -> Vec<(String, Vec<u32>)> {
    let result = executor.result(node).expect("the node was evaluated");
    let mut outputs = Vec::new();
    for (port, value) in &result.outputs {
        for (index, field) in fields_of(value).into_iter().enumerate() {
            let pixels = read_field(gpu, field).expect("readback");
            outputs.push((format!("{port}.{index}"), pixels.data.iter().map(|value| value.to_bits()).collect()));
        }
    }
    outputs
}

#[test]
fn every_node_type_evaluates_deterministically() {
    let Some(gpu) = gpu() else {
        return;
    };
    let registry = registry();
    let settings = MaterialSettings {
        preview_resolution: SIZE,
        ..MaterialSettings::default()
    };
    let assets = sample_assets();
    let mut failures = Vec::new();
    for definition in registry.all() {
        let (graph, target) = test_graph(&registry, &definition.id);
        let scene = MaterialScene {
            graph: &graph,
            settings: &settings,
            assets: &assets,
            size: SIZE,
        };
        let mut runs = Vec::new();
        for _ in 0..2 {
            let mut executor = MaterialExecutor::new(gpu.clone(), registry.clone(), true);
            executor.evaluate(&scene, EvaluateOptions::default());
            if let Some(error) = executor.result(&target).and_then(|result| result.error.clone()) {
                failures.push(format!("{}: {error}", definition.id));
                break;
            }
            runs.push(read_outputs(&gpu, &executor, &target));
        }
        let [first, second] = runs.as_slice() else { continue };
        if first != second {
            failures.push(format!("{}: results differ between runs", definition.id));
        }
        for (port, bits) in first {
            if bits.iter().any(|bits| !f32::from_bits(*bits).is_finite()) {
                failures.push(format!("{}: {port} has non-finite values", definition.id));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_example_builds() {
    let Some(gpu) = gpu() else {
        return;
    };
    let registry = registry();
    for example in &EXAMPLES {
        let (document, issues) = parse_material_document(example.text, &registry).expect("examples parse");
        assert!(issues.is_empty(), "{}: {issues:?}", example.file);
        let mut executor = MaterialExecutor::new(gpu.clone(), registry.clone(), true);
        let report = executor.evaluate(&MaterialScene::of_document(&document, SIZE), EvaluateOptions::default());
        assert!(!report.cancelled);
        let errors: Vec<String> = document
            .graph
            .nodes
            .iter()
            .filter_map(|node| {
                executor
                    .result(&node.id)
                    .and_then(|result| result.error.clone())
                    .map(|error| format!("{}: {error}", node.id))
            })
            .collect();
        assert!(errors.is_empty(), "{}: {errors:?}", example.file);
        let output = document.graph.nodes.iter().find(|node| node.node_type == node_type::OUTPUT).unwrap();
        let Some(NodeValue::Material(material)) = executor.value(&output.id, None) else {
            panic!("{}: no output material", example.file);
        };
        for field in material.fields() {
            let pixels = read_field(&gpu, field).unwrap();
            assert!(pixels.data.iter().all(|value| value.is_finite()), "{}", example.file);
        }

        // Thumbnails draw every node.
        let ids: Vec<String> = document.graph.nodes.iter().map(|node| node.id.clone()).collect();
        let thumbnails = executor.thumbnails(&ids, 16).unwrap();
        assert_eq!(thumbnails.len(), ids.len(), "{}", example.file);
        assert!(thumbnails.values().all(|thumbnail| thumbnail.pixels.len() == 16 * 16 * 4));
    }
}

#[test]
fn bakes_read_back_for_the_preview() {
    let Some(gpu) = gpu() else {
        return;
    };
    let registry = registry();
    let example = EXAMPLES.iter().find(|example| example.file == "old-brick").unwrap();
    let (document, _) = parse_material_document(example.text, &registry).unwrap();
    let mut executor = MaterialExecutor::new(gpu.clone(), registry.clone(), true);
    executor.evaluate(&MaterialScene::of_document(&document, SIZE), EvaluateOptions::default());
    let output = document.graph.nodes.iter().find(|node| node.node_type == node_type::OUTPUT).unwrap();
    let Some(NodeValue::Material(material)) = executor.value(&output.id, None).cloned() else { panic!("no material") };
    let maps = bake_material(BakeOptions {
        gpu: &gpu,
        frame_uniform: executor.current_frame_uniform().unwrap(),
        empty_uniform: executor.empty_uniform(),
        material: &material,
        detail_normal: None,
        settings: BakeSettings::default(),
        size: None,
    })
    .unwrap();
    assert_eq!(maps.size, SIZE);
    assert_eq!(maps.normal.mip_level_count(), 6);
    let base = read_rgba8(&gpu, &maps.base_color, 0, SIZE, SIZE).unwrap();
    assert!(base.as_chunks::<4>().0.iter().any(|texel| texel[0] != base[0]), "the bricks' color varies");
    let smallest = read_rgba8(&gpu, &maps.normal, maps.normal.mip_level_count() - 1, 1, 1).unwrap();
    assert!(smallest[2] > 128, "a normal map's average points up (on {}): {smallest:?}", gpu.adapter_info());

    // The app's way: the maps read back whole, mips and all, for the preview on the window's device.
    let pixels = BakedMapPixels::read(&gpu, &maps).unwrap();
    assert_eq!(pixels.base_color.levels.len(), maps.normal.mip_level_count() as usize);
    assert_eq!(pixels.base_color.levels[0], base);
    assert_eq!(pixels.height.len(), (SIZE * SIZE) as usize);
    let (small, texels) = pixels.normal.level_at_most(8);
    assert_eq!((small, texels.len()), (8, 8 * 8 * 4));
    assert_eq!(pixels.normal.levels.last().unwrap().as_slice(), smallest.as_slice());

    let field = match executor.value(&document.graph.nodes[0].id, None) {
        Some(NodeValue::Field(field)) => Some(field.clone()),
        _ => None,
    };
    if let Some(field) = field {
        let texture =
            display_field(&gpu, executor.current_frame_uniform().unwrap(), executor.empty_uniform(), &field).unwrap();
        let chain = read_mip_chains(&gpu, &[&texture]).unwrap().remove(0);
        assert_eq!(chain.levels.len() as u32, texture.mip_level_count());
        let size = texture.width();
        assert_eq!(chain.levels[0], read_rgba8(&gpu, &texture, 0, size, size).unwrap());
    }
}

/// Per-channel minimum, maximum and mean, named as the fixture names them (`gray.r`, `color.g`, `surface.height`…).
fn channel_stats(gpu: &LabGpu, value: &NodeValue) -> BTreeMap<String, [f64; 3]> {
    let (names, fields): (Vec<&str>, Vec<_>) = match value {
        NodeValue::Material(material) => (vec!["albedo", "surface", "emissive"], material.fields().to_vec()),
        NodeValue::Field(field) => (vec![field.kind().id()], vec![field]),
    };
    let mut stats = BTreeMap::new();
    for (name, field) in names.iter().zip(fields) {
        let pixels = read_field(gpu, field).unwrap();
        let labels: &[&str] = match (pixels.channels, field.kind().id()) {
            (1, _) => &["r"],
            (_, "surface") => &["height", "roughness", "metallic", "occlusion"],
            _ => &["r", "g", "b", "a"],
        };
        for (channel, label) in labels.iter().enumerate() {
            let values: Vec<f64> =
                pixels.data.iter().skip(channel).step_by(pixels.channels).map(|value| f64::from(*value)).collect();
            let min = values.iter().copied().fold(f64::INFINITY, f64::min);
            let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let mean = values.iter().sum::<f64>() / values.len() as f64;
            stats.insert(format!("{name}.{label}"), [min, max, mean]);
        }
    }
    stats
}

/// Compares channel statistics with the recorded ones; returns mismatches.
fn compare(label: &str, ours: &BTreeMap<String, [f64; 3]>, theirs: &serde_json::Value) -> Vec<String> {
    let mut problems = Vec::new();
    let Some(theirs) = theirs.as_object() else { return vec![format!("{label}: no recorded statistics")] };
    for (channel, expected) in theirs {
        let Some(actual) = ours.get(channel) else {
            problems.push(format!("{label} {channel}: missing"));
            continue;
        };
        for (index, key) in ["min", "max", "mean"].iter().enumerate() {
            let wanted = expected[key].as_f64().unwrap_or(f64::NAN);
            // Different GPUs round transcendental functions differently; means agree closely, extremes a little less.
            let tolerance = if *key == "mean" { 0.001 } else { 0.005 };
            if (actual[index] - wanted).abs() > tolerance * wanted.abs().max(1.0) {
                problems.push(format!("{label} {channel} {key}: {:.5} vs recorded {wanted:.5}", actual[index]));
            }
        }
    }
    problems
}

#[test]
fn results_match_the_recorded_statistics() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!("../../tests/fixtures/gpu-stats.json"))
        .expect("tests/fixtures/gpu-stats.json");
    let size = fixture["resolution"].as_u64().unwrap() as u32;
    let Some(gpu) = gpu() else {
        return;
    };
    let registry = registry();
    let settings = MaterialSettings {
        preview_resolution: size,
        ..MaterialSettings::default()
    };
    let assets = sample_assets();
    let mut problems = Vec::new();
    // Everything recorded must still exist; node types and examples added since the statistics were frozen have none,
    // and are checked only by the tests above.
    for id in fixture["nodes"].as_object().unwrap().keys() {
        if registry.get(id).is_none() {
            problems.push(format!("{id}: recorded, but no longer a node type"));
        }
    }
    for definition in registry.all() {
        let Some(recorded) = fixture["nodes"].get(&definition.id) else { continue };
        let (graph, target) = test_graph(&registry, &definition.id);
        let mut executor = MaterialExecutor::new(gpu.clone(), registry.clone(), true);
        executor.evaluate(
            &MaterialScene {
                graph: &graph,
                settings: &settings,
                assets: &assets,
                size,
            },
            EvaluateOptions::default(),
        );
        let result = executor.result(&target).unwrap();
        if result.error.is_some() || !recorded["error"].is_null() {
            problems.push(format!("{}: error {:?} vs recorded {}", definition.id, result.error, recorded["error"]));
            continue;
        }
        for (port, value) in &result.outputs {
            let expected = &recorded["outputs"][port];
            let size_matches = expected["size"].as_u64() == Some(u64::from(fields_of(value)[0].size()));
            if !size_matches {
                problems.push(format!("{} {port}: size differs from the recorded one", definition.id));
            }
            problems.extend(compare(
                &format!("{} {port}", definition.id),
                &channel_stats(&gpu, value),
                &expected["channels"],
            ));
        }
    }
    for example in &EXAMPLES {
        let Some(recorded) = fixture["presets"].get(example.file) else { continue };
        let (document, _) = parse_material_document(example.text, &registry).unwrap();
        let mut executor = MaterialExecutor::new(gpu.clone(), registry.clone(), true);
        executor.evaluate(&MaterialScene::of_document(&document, size), EvaluateOptions::default());
        let output = document.graph.nodes.iter().find(|node| node.node_type == node_type::OUTPUT).unwrap();
        let value = executor.value(&output.id, None).unwrap();
        problems.extend(compare(example.file, &channel_stats(&gpu, value), &recorded["output"]["channels"]));
    }
    assert!(problems.is_empty(), "{} differences on {}:\n{}", problems.len(), gpu.adapter_info(), problems.join("\n"));
}
