// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use super::*;
use serde_json::json;

#[test]
fn numbers_print_like_javascript() {
    let cases: [(f64, &str); 17] = [
        (0.0, "0"),
        (-0.0, "0"),
        (1.0, "1"),
        (-4.0, "-4"),
        (0.1, "0.1"),
        (0.1 + 0.2, "0.30000000000000004"),
        (1e-6, "0.000001"),
        (1.5e-7, "1.5e-7"),
        (1e-7, "1e-7"),
        (1e20, "100000000000000000000"),
        (1e21, "1e+21"),
        (1.5e300, "1.5e+300"),
        (123456789012.5, "123456789012.5"),
        (5e-324, "5e-324"),
        (9_007_199_254_740_992.0 + 1.0, "9007199254740992"),
        // Halfway between two 17-digit candidates: JavaScript takes the even one.
        (-(1_933_237_737_432_298.0 + 0.25), "-1933237737432298.2"),
        (f64::MAX, "1.7976931348623157e+308"),
    ];
    for (value, expected) in cases {
        assert_eq!(format_number(value), expected, "{value:e}");
    }
}

#[test]
fn layouts_match_json_stringify() {
    let value = json!({"b": [1, {}], "a": [], "10": null, "9": "x"});
    assert_eq!(stringify(&value), r#"{"9":"x","10":null,"b":[1,{}],"a":[]}"#);
    assert_eq!(
        stringify_pretty(&value),
        "{\n  \"9\": \"x\",\n  \"10\": null,\n  \"b\": [\n    1,\n    {}\n  ],\n  \"a\": []\n}"
    );
    assert_eq!(
        stringify_sorted(&value),
        "{\n  \"9\": \"x\",\n  \"10\": null,\n  \"a\": [],\n  \"b\": [\n    1,\n    {}\n  ]\n}"
    );
}

#[test]
fn array_indices_are_canonical_and_below_two_to_the_32_minus_one() {
    assert_eq!(array_index("0"), Some(0));
    assert_eq!(array_index("4294967294"), Some(4_294_967_294));
    assert_eq!(array_index("4294967295"), None);
    assert_eq!(array_index("01"), None);
    assert_eq!(array_index("-1"), None);
    assert_eq!(array_index(""), None);
}
