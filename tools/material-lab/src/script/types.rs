// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! What each value type exposes and how messages describe it.

use super::constants::ScriptType;

/// The color-to-vector swizzle (an extension to FORM): `c.rgb`.
pub const RGB_SWIZZLE: &str = "rgb";

/// The component names a type exposes (`x y z`, `r g b a`), in storage order.
pub fn component_names(ty: ScriptType) -> &'static [&'static str] {
    match ty {
        ScriptType::Scalar => &[],
        ScriptType::Vector => &["x", "y", "z"],
        ScriptType::Rgba => &["r", "g", "b", "a"],
    }
}

/// A type as error messages say it: "a scalar", "a vector", "a color (rgba)".
pub fn describe_type(ty: ScriptType) -> &'static str {
    match ty {
        ScriptType::Scalar => "a scalar",
        ScriptType::Vector => "a vector",
        ScriptType::Rgba => "a color (rgba)",
    }
}

/// How to turn a value of type `from` into `to`, for type-mismatch messages.
pub fn conversion_hint(from: ScriptType, to: ScriptType) -> &'static str {
    use ScriptType::*;
    match (from, to) {
        (Vector, Rgba) => " Make a color with rgba(v, 1).",
        (Scalar, Rgba) => " For a gray color, write rgba(x, x, x, 1).",
        (Rgba, Scalar) => " Use luma(c), or one channel like c.r.",
        (Vector, Scalar) => " Use one component like v.x, or length(v).",
        (Rgba, Vector) => " Use c.rgb for the color's red, green and blue.",
        (Scalar, Vector) => " Write vector(x, x, x).",
        _ => "",
    }
}
