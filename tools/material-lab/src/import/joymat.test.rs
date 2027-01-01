// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Joy Material Gen documents import exactly as recorded in tests/fixtures/joymat.json: the same document bytes and the
// same differences report for Material Gen's presets and for documents built to hit every conversion and refusal, and
// the result builds. The fixtures are frozen: they were recorded from the original TypeScript version before it was
// retired, and nothing regenerates them.

use crate::document::serialize_material_document;
use crate::import::joymat::import_joymat;
use crate::nodes::create_registry;
use serde_json::Value;

#[test]
fn imports_match_the_recorded_documents_and_reports() {
    let fixture: Value = serde_json::from_str(include_str!("../../tests/fixtures/joymat.json")).unwrap();
    let registry = create_registry();
    let cases = fixture["imports"].as_array().unwrap();
    assert!(cases.len() >= 10);
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let result = import_joymat(case["source"].as_str().unwrap(), &registry);
        match (&result, case.get("error")) {
            (Err(message), Some(expected)) => assert_eq!(message, expected.as_str().unwrap(), "{name}"),
            (Ok((document, issues)), None) => {
                let text = serialize_material_document(document);
                if text != case["text"].as_str().unwrap() {
                    let diff: Vec<String> = text
                        .lines()
                        .zip(case["text"].as_str().unwrap().lines())
                        .enumerate()
                        .filter(|(_, (a, b))| a != b)
                        .take(8)
                        .map(|(line, (a, b))| format!("{line}: {a}  ≠  {b}"))
                        .collect();
                    panic!("{name}: documents differ\n{}", diff.join("\n"));
                }
                let ours = serde_json::to_value(issues).unwrap();
                let theirs = &case["issues"];
                for (index, (a, b)) in ours.as_array().unwrap().iter().zip(theirs.as_array().unwrap()).enumerate() {
                    assert_eq!(a, b, "{name} issue {index}");
                }
                assert_eq!(&ours, theirs, "{name}");
            }
            (result, expected) => {
                panic!("{name}: got {:?}, expected {expected:?}", result.as_ref().map(|_| "a document"))
            }
        }
    }
}
