// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Shared by the integration tests: the toy registry the retired TypeScript tests used, and the golden fixtures in
// `tests/fixtures`.
//
// The fixtures are frozen. The TypeScript version of this package wrote them (numbers, JSON, hashes, coercions, baked
// ramps and curves, PNGs, ZIPs, MATERIAL LAB's node definitions and what its presets read and write as) before it was
// retired, and nothing regenerates them: they are the expectations that keep the Rust byte-compatible with files the
// TypeScript saved. Change one only for a deliberate format change, by hand, and say so in docs/node-graphs.md.
use joy_node_graph::{
    GraphFormat,
    GraphSettings,
    NodeDefinition,
    NodeRegistry,
    ParamSpec,
    PortRef,
    PortSpec,
    PortTypeInfo,
    RampStop,
    param,
};
use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;

pub const TOY: GraphFormat = GraphFormat {
    name: "toy",
    version: 1,
    migrate: None,
};

/// The toy settings: a size, 257 unless stored.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ToySettings {
    pub size: f64,
}

impl GraphSettings for ToySettings {
    fn read(raw: &Value) -> Self {
        ToySettings {
            size: raw.get("size").and_then(Value::as_f64).unwrap_or(257.0),
        }
    }
}

/// A number source, a two-input combiner and a color source, with heights and masks converting into each other.
pub fn toy_registry() -> NodeRegistry {
    let mut registry = NodeRegistry::new();
    registry.register_port_type(PortTypeInfo::new("height", "Height", 0xff8800));
    registry.register_port_type(PortTypeInfo::new("mask", "Mask", 0x00ffcc));
    registry.register_port_type(PortTypeInfo::new("color", "Color", 0xaaaaff));
    registry.register_conversion("height", "mask");
    registry.register_conversion("mask", "height");

    let source = NodeDefinition::new("toy.source", "Source", "Generate", ())
        .outputs([PortSpec::new("out", "Out", "height")])
        .params([param::float("value", 0.0, 10.0, 1.0)]);
    let combine = NodeDefinition::new("toy.combine", "Combine", "Combine", ())
        .inputs([PortSpec::new("a", "A", "height"), PortSpec::new("b", "B", "mask").optional()])
        .outputs([PortSpec::new("out", "Out", "height")])
        .params([param::option("mode", [("add", "Add"), ("max", "Max")], "add")]);
    let paint = NodeDefinition::new("toy.paint", "Paint", "Color", ())
        .outputs([PortSpec::new("out", "Out", "color")])
        .params([param::ramp("ramp", [RampStop::new(0.0, [0.0; 3]), RampStop::new(1.0, [1.0; 3])])]);
    registry.register(source).unwrap();
    registry.register(combine).unwrap();
    registry.register(paint).unwrap();
    registry
}

pub fn port(node: &str, port: &str) -> PortRef {
    PortRef::new(node, port)
}

pub fn manifest_path(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(relative)
}

/// A frozen file in `tests/fixtures`, parsed.
pub fn fixture(name: &str) -> Value {
    let text = std::fs::read_to_string(manifest_path(&format!("tests/fixtures/{name}"))).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// MATERIAL LAB's node registry, rebuilt from the definitions the TypeScript version had (frozen in
/// `registries.json`), without their hooks.
pub fn material_registry() -> NodeRegistry {
    let data = fixture("registries.json");
    let mut registry = NodeRegistry::new();
    for info in data["materialLabPortTypes"].as_array().unwrap() {
        let color = u32::from_str_radix(info["color"].as_str().unwrap().trim_start_matches('#'), 16).unwrap();
        registry.register_port_type(PortTypeInfo::new(text(&info["id"]), text(&info["title"]), color));
    }
    for pair in data["materialLabConversions"].as_array().unwrap() {
        registry.register_conversion(pair[0].as_str().unwrap(), pair[1].as_str().unwrap());
    }
    for node in data["materialLabNodes"].as_array().unwrap() {
        let mut definition = NodeDefinition::new(text(&node["id"]), text(&node["title"]), text(&node["category"]), ())
            .description(text(&node["description"]))
            .keywords(node["keywords"].as_array().unwrap().iter().map(text))
            .inputs(serde_json::from_value::<Vec<PortSpec>>(node["inputs"].clone()).unwrap())
            .outputs(serde_json::from_value::<Vec<PortSpec>>(node["outputs"].clone()).unwrap())
            .params(serde_json::from_value::<Vec<ParamSpec>>(node["params"].clone()).unwrap());
        if node["unique"].as_bool().unwrap() {
            definition = definition.unique();
        }
        registry.register(definition).unwrap();
    }
    registry
}

pub fn text(value: &Value) -> String {
    value.as_str().unwrap().to_owned()
}
