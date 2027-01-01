// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The few JavaScript number behaviors the document format was defined with (MATERIAL LAB was TypeScript first), so
//! documents, scripts, and exports keep folding constants, rounding, and wording numbers that way: `String(x)`,
//! `Math.round`, `Math.sign`, `Math.max`/`min`, `Math.hypot` (V8's algorithm), `Math.fround`, `toFixed`, `toPrecision`,
//! and `toLocaleString`.

/// `String(x)`: the shortest digits that read back to `x`, in fixed notation from 1e-7 up to 1e21 and exponential
/// outside (`1e+21`, `1.5e-7`). The same as [`crate::json::format_number`], which JSON numbers use.
pub fn number_to_string(x: f64) -> String {
    crate::json::format_number(x)
}

/// `Math.round`: the nearest integer, halves rounding up (towards +∞).
pub fn round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let floor = x.floor();
    let rounded = if x - floor >= 0.5 { floor + 1.0 } else { floor };
    // Math.round keeps the sign of a negative input that rounds to zero.
    if rounded == 0.0 && x.is_sign_negative() { -0.0 } else { rounded }
}

/// `Math.sign`: -1, 0 (keeping its sign) or 1, and NaN for NaN.
pub fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        x
    }
}

/// `Math.max(a, b)`: NaN when either is, and +0 over -0.
pub fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    if a == b {
        return if a.is_sign_positive() { a } else { b };
    }
    if a > b { a } else { b }
}

/// `Math.min(a, b)`: NaN when either is, and -0 over +0.
pub fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    if a == b {
        return if a.is_sign_negative() { a } else { b };
    }
    if a < b { a } else { b }
}

/// `Math.min(...values)` (Infinity for none).
pub fn min_of(values: &[f64]) -> f64 {
    values.iter().fold(f64::INFINITY, |least, value| min(least, *value))
}

/// `Math.max(...values)` (-Infinity for none).
pub fn max_of(values: &[f64]) -> f64 {
    values.iter().fold(f64::NEG_INFINITY, |most, value| max(most, *value))
}

/// `Math.hypot(...values)` exactly as V8 computes it: scaled by the largest magnitude, with Kahan summation.
pub fn hypot(values: &[f64]) -> f64 {
    let mut largest = 0.0f64;
    let mut any_nan = false;
    for value in values {
        let magnitude = value.abs();
        if magnitude.is_nan() {
            any_nan = true;
        } else if magnitude > largest {
            largest = magnitude;
        }
    }
    if largest == f64::INFINITY {
        return f64::INFINITY;
    }
    if any_nan {
        return f64::NAN;
    }
    if largest == 0.0 {
        return 0.0;
    }
    let mut sum = 0.0f64;
    let mut compensation = 0.0f64;
    for value in values {
        let n = value.abs() / largest;
        let summand = n * n - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * largest
}

/// `Math.fround`: the nearest f32, as an f64.
pub fn fround(x: f64) -> f64 {
    x as f32 as f64
}

/// `Number(x.toPrecision(digits))`: `x` rounded to `digits` significant digits, halves rounding away from zero as
/// JavaScript's does.
pub fn to_precision(x: f64, digits: usize) -> f64 {
    if !x.is_finite() || x == 0.0 || digits == 0 {
        return x;
    }
    // Every digit of the exact binary value, so a true half is recognized.
    let exact = format!("{:.800e}", x.abs());
    let (mantissa, exponent) = exact.split_once('e').expect("exponential format");
    let all: Vec<u8> = mantissa.bytes().filter(|b| b.is_ascii_digit()).map(|b| b - b'0').collect();
    let mut exponent: i32 = exponent.parse().expect("exponent");
    let mut kept: Vec<u8> = all[..digits.min(all.len())].to_vec();
    let rest = &all[digits.min(all.len())..];
    if rest.first().is_some_and(|d| *d >= 5) {
        let mut index = kept.len();
        loop {
            if index == 0 {
                kept.insert(0, 1);
                kept.pop();
                exponent += 1;
                break;
            }
            index -= 1;
            if kept[index] == 9 {
                kept[index] = 0;
            } else {
                kept[index] += 1;
                break;
            }
        }
    }
    let text: String = kept.iter().map(|d| char::from(b'0' + d)).collect();
    let value: f64 = format!("{}.{}e{}", &text[..1], &text[1..], exponent).parse().expect("number");
    if x < 0.0 { -value } else { value }
}

/// `x.toFixed(digits)`: fixed notation with `digits` decimals, halves rounding away from zero on the exact binary
/// value, as JavaScript's does.
pub fn to_fixed(x: f64, digits: usize) -> String {
    if !x.is_finite() {
        return number_to_string(x);
    }
    if x.abs() >= 1e21 {
        return number_to_string(x);
    }
    // Every decimal of the exact binary value, so a true half is recognized.
    let exact = format!("{:.1100}", x.abs());
    let (whole, fraction) = exact.split_once('.').expect("fixed format");
    let mut kept: Vec<u8> = whole.bytes().chain(fraction.bytes().take(digits)).map(|b| b - b'0').collect();
    if fraction.as_bytes().get(digits).is_some_and(|d| *d >= b'5') {
        let mut index = kept.len();
        loop {
            if index == 0 {
                kept.insert(0, 1);
                break;
            }
            index -= 1;
            if kept[index] == 9 {
                kept[index] = 0;
            } else {
                kept[index] += 1;
                break;
            }
        }
    }
    let split = kept.len() - digits;
    let mut text: String = kept[..split].iter().map(|d| char::from(b'0' + d)).collect();
    if digits > 0 {
        text.push('.');
        text.extend(kept[split..].iter().map(|d| char::from(b'0' + d)));
    }
    if x < 0.0 { format!("-{text}") } else { text }
}

/// `x.toLocaleString('en-US')` for whole numbers: digits grouped by commas.
pub fn locale_integer(x: f64) -> String {
    let negative = x < 0.0;
    let digits = format!("{:.0}", x.abs());
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    if negative { format!("-{grouped}") } else { grouped }
}

/// The number of UTF-16 code units in `text` (JavaScript's `length`).
pub fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

#[cfg(test)]
#[path = "js.test.rs"]
mod tests;
