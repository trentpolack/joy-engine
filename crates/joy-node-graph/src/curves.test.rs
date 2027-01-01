// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use super::js_hypot;
use serde_json::Value;

// Glibc's `f64::hypot` gives another last bit for about 40% of these. The expected values are V8's, frozen in
// `tests/fixtures/values.json`.
#[test]
fn hypot_matches_v8_bit_for_bit() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/values.json");
    let values: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let number = |hex: &Value| f64::from_bits(u64::from_str_radix(hex.as_str().unwrap(), 16).unwrap());
    for case in values["hypot"].as_array().unwrap() {
        let (a, b, expected) = (number(&case[0]), number(&case[1]), number(&case[2]));
        assert_eq!(js_hypot(a, b).to_bits(), expected.to_bits(), "hypot({a:e}, {b:e})");
    }
}
