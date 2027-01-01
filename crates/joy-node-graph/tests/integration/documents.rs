// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Documents against the retired TypeScript version: MATERIAL LAB's bundled presets and a broken toy document,
//! read with the tool's real node definitions, must repair, sign and write exactly as the TypeScript did. The
//! expectations are frozen fixtures it wrote (see `tests/support`); the preset texts themselves are frozen too, in
//! `tests/fixtures/preset-sources.json`, so the tool can re-save or move its presets without changing this test.

use crate::support::{
    TOY,
    ToySettings,
    fixture,
    material_registry,
    port,
    toy_registry,
};
use joy_node_graph::*;
use serde_json::Value;

const MATERIAL_FILE: GraphFormat = GraphFormat {
    name: "joy-material-lab",
    version: 1,
    migrate: None,
};

fn issues(value: &Value) -> Vec<GraphIssue> {
    serde_json::from_value(value.clone()).unwrap()
}

fn sorted(value: &impl serde::Serialize) -> String {
    json::stringify_sorted(&serde_json::to_value(value).unwrap())
}

#[test]
fn node_definitions_rebuild_from_the_typescript() {
    let data = fixture("registries.json");
    let registry = material_registry();
    let nodes = data["materialLabNodes"].as_array().unwrap();
    assert_eq!(registry.all().len(), nodes.len());
    for (definition, node) in registry.all().zip(nodes) {
        assert_eq!(definition.id, node["id"].as_str().unwrap());
        // Specs and ports serialize to the TypeScript's objects.
        for (spec, raw) in definition.params.iter().zip(node["params"].as_array().unwrap()) {
            assert_eq!(sorted(spec), json::stringify_sorted(raw), "{}.{}", definition.id, spec.id);
        }
        assert_eq!(sorted(&definition.inputs), json::stringify_sorted(&node["inputs"]), "{}", definition.id);
        assert_eq!(sorted(&definition.outputs), json::stringify_sorted(&node["outputs"]), "{}", definition.id);
    }
    assert_eq!(
        registry.categories(),
        ["Surface", "Layer", "Material", "Script", "Generate", "Pattern", "Adjust", "Color", "Height", "Output"]
    );
}

#[test]
fn presets_read_and_write_byte_for_byte_as_in_typescript() {
    let data = fixture("presets.json");
    let sources = fixture("preset-sources.json");
    let registry = &material_registry();
    let format = &MATERIAL_FILE;
    let presets = data["presets"].as_array().unwrap();
    assert_eq!(presets.len(), 10);
    assert_eq!(sources["presets"].as_array().unwrap().len(), presets.len());
    for preset in presets {
        let name = preset["name"].as_str().unwrap();
        let text = sources["presets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|source| source["name"] == name)
            .and_then(|source| source["text"].as_str())
            .unwrap_or_else(|| panic!("no frozen source for {name}"));

        let (file, found) = parse_graph_file::<Value, _>(text, format, registry).unwrap();
        let written = serialize_graph_file(&file);
        assert_eq!(written, preset["serialized"].as_str().unwrap(), "{name}");
        assert_eq!(found, issues(&preset["issues"]), "{name}");
        assert_eq!(hash_string(&written), preset["hash"].as_str().unwrap(), "{name}");

        // The presets are serializer output already, so they come back unchanged.
        assert_eq!(written, text, "{name}");

        // A saved document reads back with nothing to repair and writes the same bytes.
        let (again, found) = parse_graph_file::<Value, _>(&written, format, registry).unwrap();
        assert!(found.is_empty(), "{name}: {found:?}");
        assert_eq!(again, file, "{name}");
        assert_eq!(serialize_graph_file(&again), written, "{name}");

        // The same cache keys and evaluation order.
        let signatures = compute_signatures(&file.graph, registry, "size=513|seed=7");
        let expected: Vec<(&str, &str)> = preset["signatures"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(id, signature)| (id.as_str(), signature.as_str().unwrap()))
            .collect();
        let actual: Vec<(&str, &str)> =
            signatures.iter().map(|(id, signature)| (id.as_str(), signature.as_str())).collect();
        assert_eq!(actual, expected, "{name}");
        let order: Vec<&str> = file.graph.topological_order().iter().map(|node| node.id.as_str()).collect();
        let expected_order: Vec<&str> =
            preset["order"].as_array().unwrap().iter().map(|id| id.as_str().unwrap()).collect();
        assert_eq!(order, expected_order, "{name}");

        // Without the node types, every node is kept exactly as stored.
        let (unknown, found) = parse_graph_file::<Value, _>(text, format, &NodeRegistry::<()>::new()).unwrap();
        assert_eq!(serialize_graph_file(&unknown), preset["serializedUnknown"].as_str().unwrap(), "{name}");
        assert_eq!(found, issues(&preset["issuesUnknown"]), "{name}");
    }
}

#[test]
fn a_broken_document_is_repaired_and_reported_as_in_typescript() {
    let data = fixture("toy.json");
    let (file, found) = parse_graph_json::<ToySettings, _>(data["broken"].clone(), &TOY, &toy_registry()).unwrap();
    assert_eq!(found, issues(&data["repairedIssues"]));
    assert_eq!(serialize_graph_file(&file), data["repairedText"].as_str().unwrap());
}

#[test]
fn toy_signatures_match_the_typescript() {
    let data = fixture("toy.json");
    let registry = toy_registry();
    let mut graph = Graph::new();
    let a = graph.add_node_with(registry.get("toy.source").unwrap(), (0.0, 0.0), &params! { "value" => 3.0 });
    let b = graph.add_node(registry.get("toy.source").unwrap(), (0.0, 0.0));
    let c = graph.add_node_with(registry.get("toy.combine").unwrap(), (0.0, 0.0), &params! { "mode" => "max" });
    let ramp = vec![RampStop::new(0.25, [1.0, 0.0, 0.0]), RampStop::new(0.75, [0.0, 0.0, 1.0])];
    graph.add_node_with(registry.get("toy.paint").unwrap(), (5.0, 6.0), &params! { "ramp" => ramp });
    graph.connect(&registry, port(&a, "out"), port(&c, "a")).unwrap();
    graph.connect(&registry, port(&b, "out"), port(&c, "b")).unwrap();

    // The graph is the same value, in JSON.stringify's own key order too.
    assert_eq!(json::stringify(&serde_json::to_value(&graph).unwrap()), json::stringify(&data["graph"]));
    let signatures = compute_signatures(&graph, &registry, "size=513");
    let expected = data["signatures"].as_object().unwrap();
    assert_eq!(signatures.len(), expected.len());
    for (id, signature) in expected {
        assert_eq!(signatures[id.as_str()], signature.as_str().unwrap(), "{id}");
    }
}

#[test]
fn unreadable_documents_say_why() {
    let registry = toy_registry();
    let read = |text: &str| parse_graph_file::<ToySettings, _>(text, &TOY, &registry).unwrap_err().to_string();
    assert!(read("{nope").starts_with("The file isn't valid JSON"));
    assert_eq!(read("[1, 2]"), "Not a graph document.");
    assert_eq!(read(r#"{"version": 1}"#), "Expected a \"toy\" document, found \"undefined\".");
    assert_eq!(read(r#"{"format": null}"#), "Expected a \"toy\" document, found \"null\".");
    assert_eq!(read(r#"{"format": [1, null, "a"]}"#), "Expected a \"toy\" document, found \"1,,a\".");
    assert_eq!(
        read(r#"{"format": "toy", "version": 1.5}"#),
        "This document is version 1.5; this build reads up to version 1."
    );

    // A document without a version is version 0, and older documents migrate first.
    const MIGRATING: GraphFormat = GraphFormat {
        name: "toy",
        version: 2,
        migrate: Some(|raw, from| {
            raw.insert("metadata".into(), serde_json::json!({"migratedFrom": from.to_string()}));
        }),
    };
    let (file, issues) = parse_graph_file::<ToySettings, _>(r#"{"format": "toy"}"#, &MIGRATING, &registry).unwrap();
    assert!(issues.is_empty());
    assert_eq!(file.version, 2);
    assert_eq!(file.metadata["migratedFrom"], "0");
    assert_eq!(
        file.settings,
        ToySettings {
            size: 257.0
        }
    );
    assert_eq!(file.graph, Graph::new());
}
