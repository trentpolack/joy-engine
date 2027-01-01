// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use super::*;

#[test]
fn rounding_matches_math_round() {
    for (value, expected) in [(2.5, 3.0), (-2.5, -2.0), (-0.5, 0.0), (0.49999999999999994, 0.0), (7.49, 7.0)] {
        assert_eq!(js_round(value), expected, "{value}");
    }
}

#[test]
fn stored_json_reads_into_the_narrowest_lossless_variant() {
    let read = |text: &str| ParamValue::from(serde_json::from_str::<Value>(text).unwrap());
    assert_eq!(read("[]"), ParamValue::Numbers(vec![]));
    assert_eq!(read("[1, 2]"), ParamValue::Numbers(vec![1.0, 2.0]));
    assert_eq!(
        read(r#"[{"color": [1, 0, 0], "position": 0.5}]"#),
        ParamValue::Ramp(vec![RampStop::new(0.5, [1.0, 0.0, 0.0])])
    );
    assert_eq!(read(r#"[{"x": 0, "y": 1}]"#), ParamValue::Curve(vec![CurvePoint::new(0.0, 1.0)]));
    // Anything that wouldn't come back the same stays JSON.
    assert!(matches!(read(r#"[{"color": [1, 0, 0, 1], "position": 0.5}]"#), ParamValue::Json(_)));
    assert!(matches!(read(r#"[{"x": 0, "y": 1, "z": 2}]"#), ParamValue::Json(_)));
    assert!(matches!(read(r#"[1, "a"]"#), ParamValue::Json(_)));
    assert!(matches!(read("null"), ParamValue::Json(Value::Null)));
}
