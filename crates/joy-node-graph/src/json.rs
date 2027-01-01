// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! JSON written the way JavaScript's `JSON.stringify` writes it, so files and exports come out byte for byte as the
//! retired TypeScript version wrote them.
//!
//! - numbers as JavaScript's `String(number)`: the shortest digits that round-trip, plain from 1e-7 to 1e21 and
//!   exponential outside (`1e-7`, `1.5e+21`), `-0` as `0`, and `NaN` and infinities as `null`;
//! - object keys in JavaScript's property order: integer keys (`"2"`, `"10"`) first in numeric order, then the rest in
//!   insertion order, or sorted by UTF-16 code units for [`stringify_sorted`];
//! - strings escaped as `JSON.stringify` escapes them (quotes, backslashes and control characters only; `/` and U+2028
//!   stay as they are).

use serde_json::{
    Map,
    Value,
};
use std::fmt::Write as _;

/// `JSON.stringify(value)`: compact, keys in JavaScript's property order.
pub fn stringify(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value, None, false, 0);
    out
}

/// `JSON.stringify(value, null, 2)`: two-space indents, keys in JavaScript's property order. How Material Lab writes
/// its exports.
pub fn stringify_pretty(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value, Some("  "), false, 0);
    out
}

/// `JSON.stringify(value, sortedKeys, 2)`: two-space indents with every object's keys sorted (arrays keep their order).
/// Graph files are written this way, plus a trailing newline.
pub fn stringify_sorted(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value, Some("  "), true, 0);
    out
}

/// JavaScript's `String(value)` for a number.
pub fn format_number(value: f64) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if value == 0.0 {
        return "0".into();
    }

    // Rust's `{:e}` gives the fewest digits that read back as `value`, like JavaScript, but when two such digit strings
    // are equally close it rounds up where JavaScript takes the even one. The exactly rounded form at that length
    // rounds ties to even; use it when it still reads back as `value`.
    let magnitude = value.abs();
    let shortest = format!("{magnitude:e}");
    let length =
        shortest.split_once('e').map_or(0, |(mantissa, _)| mantissa.bytes().filter(u8::is_ascii_digit).count());
    let even = format!("{magnitude:.*e}", length.saturating_sub(1));
    let scientific = if even != shortest && even.parse::<f64>() == Ok(magnitude) { even } else { shortest };
    let (mantissa, exponent) = scientific.split_once('e').expect("`{:e}` always writes an exponent");
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let exponent: i32 = exponent.parse().expect("`{:e}` writes a decimal exponent");

    // value = 0.d1d2…dk × 10^n, as ECMAScript's Number::toString states it.
    let k = digits.len() as i32;
    let n = exponent + 1;
    let mut out = String::with_capacity(24);
    if value < 0.0 {
        out.push('-');
    }
    if k <= n && n <= 21 {
        out.push_str(&digits);
        out.extend(std::iter::repeat_n('0', (n - k) as usize));
    } else if 0 < n && n <= 21 {
        out.push_str(&digits[..n as usize]);
        out.push('.');
        out.push_str(&digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', (-n) as usize));
        out.push_str(&digits);
    } else {
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        let _ = write!(out, "e{}{}", if n >= 1 { '+' } else { '-' }, (n - 1).abs());
    }
    out
}

fn write_value(out: &mut String, value: &Value, indent: Option<&str>, sorted: bool, depth: usize) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(number) => match number.as_f64() {
            Some(n) if n.is_finite() => out.push_str(&format_number(n)),
            _ => out.push_str("null"),
        },
        Value::String(s) => write_string(out, s),
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, indent, depth + 1);
                write_value(out, item, indent, sorted, depth + 1);
            }
            newline(out, indent, depth);
            out.push(']');
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            for (i, key) in property_order(map, sorted).into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, indent, depth + 1);
                write_string(out, key);
                out.push(':');
                if indent.is_some() {
                    out.push(' ');
                }
                write_value(out, &map[key], indent, sorted, depth + 1);
            }
            newline(out, indent, depth);
            out.push('}');
        }
    }
}

fn newline(out: &mut String, indent: Option<&str>, depth: usize) {
    if let Some(indent) = indent {
        out.push('\n');
        for _ in 0..depth {
            out.push_str(indent);
        }
    }
}

/// The order JavaScript enumerates an object's keys: array indices first, ascending, then the others in insertion order
/// (or sorted, the way `Object.keys(value).sort()` sorts: by UTF-16 code units).
fn property_order(map: &Map<String, Value>, sorted: bool) -> Vec<&String> {
    let mut indices: Vec<(u32, &String)> = Vec::new();
    let mut names: Vec<&String> = Vec::new();
    for key in map.keys() {
        match array_index(key) {
            Some(index) => indices.push((index, key)),
            None => names.push(key),
        }
    }
    indices.sort_by_key(|(index, _)| *index);
    if sorted {
        names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    }
    indices.into_iter().map(|(_, key)| key).chain(names).collect()
}

/// `key` as an ECMAScript array index: a canonical decimal integer below 2^32 − 1.
fn array_index(key: &str) -> Option<u32> {
    let canonical = !key.is_empty()
        && key.bytes().all(|b| b.is_ascii_digit())
        && (key.len() == 1 || !key.starts_with('0'))
        && key.len() <= 10;
    if !canonical {
        return None;
    }
    let value: u64 = key.parse().ok()?;
    (value < u64::from(u32::MAX)).then_some(value as u32)
}

fn write_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
#[path = "json.test.rs"]
mod tests;
