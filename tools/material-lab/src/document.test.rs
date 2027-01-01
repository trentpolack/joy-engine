// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Documents read and write the bytes recorded in tests/fixtures/documents.json, repairs are reported the same way, and
// every example opens cleanly. The fixtures are frozen: they were recorded from the original TypeScript version before
// it was retired, and nothing regenerates them.

use crate::constants::node_type;
use crate::document::{
    create_starter_document,
    document_name,
    output_node_id,
    parse_material_document,
    serialize_material_document,
};
use crate::nodes::create_registry;
use crate::presets::EXAMPLES;
use joy_engine::node_graph::GraphIssue;
use serde_json::{
    Value,
    json,
};

fn issues_json(issues: &[GraphIssue]) -> Value {
    serde_json::to_value(issues).unwrap()
}

#[test]
fn documents_match_the_recorded_bytes() {
    let fixture: Value = serde_json::from_str(include_str!("../tests/fixtures/documents.json")).unwrap();
    let registry = create_registry();
    for case in fixture["documents"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let expected = case["text"].as_str().unwrap();
        if name == "starter" {
            assert_eq!(serialize_material_document(&create_starter_document(&registry, "Round Trip")), expected);
            continue;
        }
        let (document, issues) = parse_material_document(case["source"].as_str().unwrap(), &registry).unwrap();
        assert_eq!(serialize_material_document(&document), expected, "{name}");
        assert_eq!(issues_json(&issues), case["issues"], "{name}");
    }
}

#[test]
fn documents_survive_a_save_and_reload() {
    let registry = create_registry();
    let starter = create_starter_document(&registry, "Round Trip");
    let text = serialize_material_document(&starter);
    let (document, issues) = parse_material_document(&text, &registry).unwrap();
    assert!(issues.is_empty());
    assert_eq!(serialize_material_document(&document), text);
    assert!(output_node_id(&document).is_some());
    assert_eq!(document_name(&document), "Round Trip");
}

#[test]
fn documents_from_elsewhere_are_repaired_and_the_repairs_reported() {
    let registry = create_registry();
    let mut starter: Value =
        serde_json::from_str(&serialize_material_document(&create_starter_document(&registry, "Untitled material")))
            .unwrap();
    starter["graph"]["nodes"][0]["params"]["roughness"] = json!(7);
    starter["graph"]["nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "n99", "type": "material.from-the-future", "position": {"x": 0, "y": 0}, "params": {}}));
    let (document, issues) = parse_material_document(&starter.to_string(), &registry).unwrap();
    assert!(issues.len() >= 2);
    assert!(
        document.graph.nodes.iter().all(|node| node
            .params
            .get("roughness")
            .and_then(|value| value.as_number())
            .is_none_or(|value| value <= 1.0))
    );
    assert!(parse_material_document(&json!({"format": "something-else"}).to_string(), &registry).is_err());
}

#[test]
fn every_bundled_example_opens_cleanly_and_has_one_output() {
    let registry = create_registry();
    assert!(EXAMPLES.len() >= 10);
    for example in &EXAMPLES {
        let (document, issues) = parse_material_document(example.text, &registry).unwrap();
        assert!(issues.is_empty(), "{}: {issues:?}", example.file);
        assert_eq!(
            document.graph.nodes.iter().filter(|node| node.node_type == node_type::OUTPUT).count(),
            1,
            "{}",
            example.file
        );
        assert!(document.metadata.contains_key("name"), "{}", example.file);
        assert_eq!(example.name(), document_name(&document));
        // The examples are exactly what the serializer writes.
        assert_eq!(serialize_material_document(&document), example.text, "{}", example.file);
    }
}
