// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Every node type matches tests/fixtures/registry.json: ids, titles, descriptions, keywords, ports and parameters, so
// documents stay compatible. The fixture is frozen: it was recorded from the original TypeScript version before it was
// retired, and nothing regenerates it; change it by hand along with a node definition.

use crate::nodes::create_registry;
use serde_json::{
    Value,
    json,
};

/// Numbers as f64, so `1` and `1.0` compare equal.
fn normalize(value: &Value) -> Value {
    match value {
        Value::Number(number) => json!(number.as_f64().unwrap()),
        Value::Array(items) => Value::Array(items.iter().map(normalize).collect()),
        Value::Object(map) => Value::Object(map.iter().map(|(key, value)| (key.clone(), normalize(value))).collect()),
        other => other.clone(),
    }
}

#[test]
fn node_definitions_match_the_recorded_registry() {
    let fixture: Value = serde_json::from_str(include_str!("../../tests/fixtures/registry.json")).unwrap();
    let registry = create_registry();
    let expected = fixture["definitions"].as_array().unwrap();
    let ours: Vec<_> = registry.all().collect();
    assert_eq!(
        ours.iter().map(|definition| definition.id.as_str()).collect::<Vec<_>>(),
        expected.iter().map(|definition| definition["id"].as_str().unwrap()).collect::<Vec<_>>(),
        "node types and their library order"
    );
    for (definition, expected) in ours.iter().zip(expected) {
        let actual = json!({
            "id": definition.id,
            "title": definition.title,
            "category": definition.category,
            "description": definition.description,
            "keywords": definition.keywords,
            "unique": definition.unique,
            "inputs": definition.inputs,
            "outputs": definition.outputs,
            "params": definition.params,
        });
        let (actual, expected) = (normalize(&actual), normalize(expected));
        for key in ["title", "category", "description", "keywords", "unique", "inputs", "outputs"] {
            assert_eq!(actual[key], expected[key], "{} {key}", definition.id);
        }
        let (ours, theirs) = (actual["params"].as_array().unwrap(), expected["params"].as_array().unwrap());
        assert_eq!(ours.len(), theirs.len(), "{} parameter count", definition.id);
        for (ours, theirs) in ours.iter().zip(theirs) {
            assert_eq!(ours, theirs, "{} parameter {}", definition.id, theirs["id"]);
        }
    }
    assert_eq!(
        registry.categories().to_vec(),
        fixture["categories"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    );
    for port_type in fixture["portTypes"].as_array().unwrap() {
        let info = registry.port_type(port_type["id"].as_str().unwrap()).unwrap();
        assert_eq!(info.title, port_type["title"].as_str().unwrap());
        assert_eq!(format!("#{:06x}", info.color), port_type["color"].as_str().unwrap());
    }
    assert!(registry.can_connect("gray", "color") && registry.can_connect("color", "gray"));
    assert!(!registry.can_connect("gray", "material"));
}
