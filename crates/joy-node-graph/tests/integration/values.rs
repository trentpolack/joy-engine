// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Values against the retired TypeScript version: number formatting, JSON layout, hashes, parameter coercion and baked
//! ramps and curves, all bit for bit. The goldens are the frozen `tests/fixtures/values.json` it wrote.

use crate::support::fixture;
use joy_node_graph::*;
use serde_json::Value;

fn f64_from_hex(value: &Value) -> f64 {
    f64::from_bits(u64::from_str_radix(value.as_str().unwrap(), 16).unwrap())
}

fn bits(table: &[f32]) -> Vec<u64> {
    table.iter().map(|value| u64::from(value.to_bits())).collect()
}

fn expected_bits(value: &Value) -> Vec<u64> {
    value.as_array().unwrap().iter().map(|bits| bits.as_u64().unwrap()).collect()
}

#[test]
fn numbers_print_as_javascript_prints_them() {
    let cases = fixture("values.json")["numbers"].as_array().unwrap().clone();
    assert!(cases.len() > 1000);
    for case in cases {
        let value = f64_from_hex(&case[0]);
        assert_eq!(json::format_number(value), case[1].as_str().unwrap(), "{value:e}");
        assert_eq!(json::stringify(&Value::from(value)), case[2].as_str().unwrap(), "{value:e}");
    }
}

#[test]
fn json_layouts_match_json_stringify() {
    for case in fixture("values.json")["json"].as_array().unwrap() {
        let value = &case["value"];
        assert_eq!(json::stringify(value), case["compact"].as_str().unwrap());
        assert_eq!(json::stringify_pretty(value), case["pretty"].as_str().unwrap());
        assert_eq!(json::stringify_sorted(value), case["sorted"].as_str().unwrap());
    }
}

#[test]
fn hashes_match_the_typescript() {
    for case in fixture("values.json")["hashes"].as_array().unwrap() {
        let text = case[0].as_str().unwrap();
        assert_eq!(hash_string(text), case[1].as_str().unwrap(), "{text:?}");
    }
}

#[test]
fn coercion_matches_the_typescript_for_every_kind() {
    let specs = [
        param::float("float", -2.0, 2.0, 0.5),
        param::int("int", 1, 14, 8),
        param::int("negative", -10, 10, 0),
        param::bool("bool", true),
        param::option("option", [("add", "Add"), ("max", "Max")], "add"),
        param::seed(),
        param::color("color", [0.42, 0.38, 0.33]),
        param::vector2("vector", -0.5, 1.5, [0.5, 0.5]),
        param::ramp("ramp", [RampStop::new(0.0, [0.0; 3]), RampStop::new(1.0, [1.0; 3])]),
        param::curve("curve", [CurvePoint::new(0.0, 0.0), CurvePoint::new(1.0, 1.0)]),
        param::asset("asset", "image/png"),
        param::string("string", "{}"),
    ];
    let cases = fixture("values.json")["coerce"].as_array().unwrap().clone();
    assert_eq!(cases.len(), specs.len() * 43);
    for case in cases {
        let spec = specs.iter().find(|spec| spec.id == case["spec"].as_str().unwrap()).unwrap();
        let raw = case.get("raw").cloned().map(ParamValue::from);
        let coerced = coerce_param(spec, raw.as_ref());
        assert_eq!(
            json::stringify(&coerced.to_json()),
            json::stringify(&case["result"]),
            "{} from {}",
            spec.id,
            case.get("raw").map_or("nothing".into(), json::stringify)
        );
    }
}

#[test]
fn ramps_bake_bit_for_bit() {
    for case in fixture("values.json")["ramps"].as_array().unwrap() {
        let stops: Vec<RampStop> = serde_json::from_value(case["stops"].clone()).unwrap();
        let count = case["count"].as_u64().unwrap() as usize;
        assert_eq!(bits(&bake_ramp(&stops, count)), expected_bits(&case["table"]), "{stops:?}");
    }
}

#[test]
fn curves_sample_and_bake_bit_for_bit() {
    const XS: [f64; 10] = [-0.5, 0.0, 0.1, 0.25, 0.3333, 0.5, 0.75, 0.999, 1.0, 2.0];
    for case in fixture("values.json")["curves"].as_array().unwrap() {
        let points: Vec<CurvePoint> = serde_json::from_value(case["points"].clone()).unwrap();
        let table = expected_bits(&case["table"]);
        assert_eq!(bits(&bake_curve(&points, table.len())), table, "{points:?}");
        for (x, expected) in XS.iter().zip(case["samples"].as_array().unwrap()) {
            assert_eq!(sample_curve(&points, *x).to_bits(), f64_from_hex(expected).to_bits(), "{points:?} at {x}");
        }
    }
}

#[test]
fn ramps_hold_their_ends_and_blend_between_stops() {
    let stops = [RampStop::new(0.25, [1.0, 0.0, 0.0]), RampStop::new(0.75, [0.0, 0.0, 1.0])];
    assert_eq!(sample_ramp(&stops, 0.0), [1.0, 0.0, 0.0]);
    assert_eq!(sample_ramp(&stops, 0.5), [0.5, 0.0, 0.5]);
    assert_eq!(sample_ramp(&stops, 1.0), [0.0, 0.0, 1.0]);
    let table = bake_ramp(&stops, 3);
    assert_eq!(table, [1.0, 0.0, 0.0, 1.0, 0.5, 0.0, 0.5, 1.0, 0.0, 0.0, 1.0, 1.0]);
}
