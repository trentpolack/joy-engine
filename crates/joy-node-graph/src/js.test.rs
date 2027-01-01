// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use super::*;

#[test]
fn numbers_print_as_javascript_prints_them() {
    let cases: [(f64, &str); 16] = [
        (0.0, "0"),
        (-0.0, "0"),
        (1.0, "1"),
        (0.1, "0.1"),
        (0.1 + 0.2, "0.30000000000000004"),
        (100.0, "100"),
        (1e21, "1e+21"),
        (1e20, "100000000000000000000"),
        (1e-7, "1e-7"),
        (1.5e-7, "1.5e-7"),
        (0.000001, "0.000001"),
        (123.456, "123.456"),
        (-987.125, "-987.125"),
        (2147483647.0, "2147483647"),
        (5e-324, "5e-324"),
        (1.7976931348623157e308, "1.7976931348623157e+308"),
    ];
    for (value, text) in cases {
        assert_eq!(number_to_string(value), text, "{value:e}");
    }
}

#[test]
fn rounding_follows_math_round() {
    assert_eq!(round(2.5), 3.0);
    assert_eq!(round(-2.5), -2.0);
    assert_eq!(round(0.49999999999999994), 0.0);
    assert!(round(-0.2).is_sign_negative());
    assert_eq!(to_precision(0.125, 2), 0.13);
    assert_eq!(to_precision(3.0 / 32.0, 3), 0.0938);
    assert_eq!(to_precision(9.996, 3), 10.0);
    assert_eq!(locale_integer(2048.0), "2,048");
    assert_eq!(locale_integer(1024.0), "1,024");
    assert_eq!(locale_integer(200000.0), "200,000");
    assert_eq!(hypot(&[3.0, 4.0]), 5.0);
    assert_eq!(to_fixed(0.125, 2), "0.13");
    assert_eq!(to_fixed(2.0, 2), "2.00");
    assert_eq!(to_fixed(12.5, 0), "13");
    assert_eq!(to_fixed(-0.004, 2), "-0.00");
    assert_eq!(to_fixed(99.995, 1), "100.0");
    assert_eq!(to_fixed(32.0, 2), "32.00");
    assert_eq!(to_fixed(0.25, 1), "0.3");
    assert_eq!(to_fixed(1.005, 2), "1.00");
    assert_eq!(to_fixed(-2.5, 0), "-3");
    assert_eq!(to_fixed(-0.04, 1), "-0.0");
    assert_eq!(to_fixed(-0.0, 1), "0.0");
    assert_eq!(to_fixed(0.000001, 7), "0.0000010");
    assert_eq!(to_fixed(1234.5678, 1), "1234.6");
}
