// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// The script compiler against tests/fixtures/script.json: for every source there, the same WGSL byte for byte, the
// same parameters, and the same diagnostics at the same positions. The fixtures are frozen: they were recorded from
// the original TypeScript version before it was retired, and nothing regenerates them; when the compiler changes on
// purpose, update the affected cases by hand.

use crate::script::language::language_catalog;
use crate::script::{
    ScriptKind,
    check_pixel_script,
    compile_pixel_script,
};
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../tests/fixtures/script.json")).expect("script.json")
}

fn kind(case: &Value) -> ScriptKind {
    if case["kind"] == "material" { ScriptKind::Material } else { ScriptKind::Pixel }
}

fn numbers(value: &Value) -> Vec<f64> {
    value.as_array().unwrap().iter().map(|n| n.as_f64().unwrap()).collect()
}

fn check_parameters(source: &str, expected: &Value, actual: &[crate::script::ScriptParameter]) {
    let expected = expected.as_array().unwrap();
    assert_eq!(expected.len(), actual.len(), "{source}");
    for (expected, actual) in expected.iter().zip(actual) {
        assert_eq!(expected["name"], actual.name.as_str(), "{source}");
        assert_eq!(expected["kind"], format!("{:?}", actual.kind).to_lowercase(), "{source}");
        assert_eq!(numbers(&expected["default"]), actual.default, "{source}");
        assert_eq!(numbers(&expected["min"]), actual.min, "{source}");
        assert_eq!(numbers(&expected["max"]), actual.max, "{source}");
        assert_eq!(numbers(&expected["step"]), actual.step, "{source}");
    }
}

#[test]
fn scripts_compile_to_the_recorded_wgsl_and_diagnostics() {
    let fixture = fixture();
    let cases = fixture["scripts"].as_array().unwrap();
    assert!(cases.len() > 300);
    for case in cases {
        let source = case["source"].as_str().unwrap();
        let kind = kind(case);
        if let Some(wgsl) = case["wgsl"].as_str() {
            let compiled = compile_pixel_script(source, kind).unwrap_or_else(|e| panic!("{}\n{source}", e.formatted()));
            assert_eq!(compiled.wgsl, wgsl, "{source}");
            check_parameters(source, &case["parameters"], &compiled.parameters);
            assert_eq!(case["inputs"], serde_json::json!(compiled.inputs), "{source}");
            assert_eq!(case["writes"], serde_json::json!(compiled.writes), "{source}");
        } else if let Some(error) = case.get("error") {
            let actual = check_pixel_script(source, kind).expect_err(source);
            assert_eq!(
                (actual.message.as_str(), actual.line as u64, actual.column as u64),
                (
                    error["message"].as_str().unwrap(),
                    error["line"].as_u64().unwrap(),
                    error["column"].as_u64().unwrap()
                ),
                "{kind:?}: {source}"
            );
        } else {
            let parameters = check_pixel_script(source, kind).unwrap_or_else(|e| panic!("{}\n{source}", e.formatted()));
            check_parameters(source, &case["parameters"], &parameters);
        }
    }
}

#[test]
fn the_language_catalogs_match_the_recorded_ones() {
    let fixture = fixture();
    for (index, kind) in [ScriptKind::Pixel, ScriptKind::Material].into_iter().enumerate() {
        let expected = &fixture["catalogs"][index];
        let catalog = language_catalog(kind);
        assert_eq!(expected["id"], catalog.id.as_str());
        let symbols = expected["symbols"].as_array().unwrap();
        assert_eq!(symbols.len(), catalog.symbols.len());
        for (expected, actual) in symbols.iter().zip(&catalog.symbols) {
            assert_eq!(expected["name"], actual.name.as_str());
            assert_eq!(expected["kind"], actual.kind.as_str());
            assert_eq!(expected["detail"], actual.detail.as_str(), "{}", actual.name);
            assert_eq!(expected["documentation"], actual.documentation.as_str(), "{}", actual.name);
            let signatures: Vec<String> = expected
                .get("signatures")
                .map(|s| s.as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect())
                .unwrap_or_default();
            assert_eq!(signatures, actual.signatures, "{}", actual.name);
            assert_eq!(expected.get("writable").and_then(Value::as_bool), actual.writable, "{}", actual.name);
        }
    }
}
