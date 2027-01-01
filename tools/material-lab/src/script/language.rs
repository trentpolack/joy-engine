// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The script language's catalog: every keyword, built-in, constant, input, binding field, and component, documented.
//! The script editor's highlighting, completion, and hovers read it, and so does the reference dialog.

use super::builtins::{
    BuiltinOrigin,
    builtins,
};
use super::constants::{
    CONSTANTS,
    DOMAIN_PIXELS,
    META_KEYS,
    ScriptKind,
    ScriptType,
    keyword,
    limit,
};
use super::targets::{
    ScriptTarget,
    script_target,
};
use super::types::{
    RGB_SWIZZLE,
    component_names,
};
use joy_engine::node_graph::js;
use joy_engine::scripting::{
    ScriptLanguageCatalog,
    ScriptLanguageSymbol,
    ScriptSymbolKind,
};
use std::sync::LazyLock;

const EXTENSION: &str = "Material Lab extension to FORM";

fn keyword_documentation() -> Vec<(&'static str, String)> {
    vec![
        (keyword::PARAM, "param name = default meta(min=…, max=…, step=…) declares a control the inspector shows. A number makes a scalar, vector(x, y, z) a vector, rgba(r, g, b, a) a color. Scalars and vectors need min, max and step; colors default to 0…1 in steps of 0.01. Top level only.".to_owned()),
        (keyword::META, "Parameter bounds: meta(min=…, max=…, step=…), in any order. Bounds apply to every component; step is the editor increment.".to_owned()),
        (keyword::LET, "let name = value names a value. Names are immutable; a later let of the same name makes a new value that shadows it (in that block). Only the binding's fields change.".to_owned()),
        (keyword::IF, "if condition { … } runs the block where the condition is nonzero. Comparisons give 1 or 0; combine tests with * (both) and max(a, b) (either). There is no else: follow with a second if that tests the opposite.".to_owned()),
        (keyword::REPEAT, format!(
            "repeat count as i {{ … }} runs the block count times with i = 0, 1, 2…. The count is rounded and clamped to {}…{}; it may be a parameter. Nested repeats run at most {} times per pixel. Accumulate into fields, like p.value = p.value + ….",
            js::number_to_string(limit::REPEAT_MIN),
            js::number_to_string(limit::REPEAT_MAX),
            js::locale_integer(limit::ITERATIONS_PER_TEXEL)
        )),
        (keyword::AS, "Names the loop index (repeat … as i) or the wrangle binding (wrangle … as p).".to_owned()),
        (keyword::WRANGLE, "wrangle pixels in input as p { … } runs the block once for every pixel, in parallel on the GPU, exactly once per script. Read and assign the pixel through the binding's fields (p.color, p.uv…). Params and lets come before it.".to_owned()),
        (keyword::IN, "Names the input a wrangle iterates.".to_owned()),
        (DOMAIN_PIXELS, "The wrangle domain: every pixel of the texture.".to_owned()),
        ("min", "The smallest value a parameter control allows (meta).".to_owned()),
        ("max", "The largest value a parameter control allows (meta).".to_owned()),
        ("step", "The parameter control's increment (meta). It doesn't round the script's maths.".to_owned()),
    ]
}

fn constant_documentation(name: &str) -> &'static str {
    match name {
        "pi" => "π, half a turn in radians.",
        "tau" => "τ = 2π, a full turn in radians.",
        "e" => "Euler's number.",
        _ => "",
    }
}

fn symbol(
    name: &str,
    kind: ScriptSymbolKind,
    detail: impl Into<String>,
    documentation: impl Into<String>,
) -> ScriptLanguageSymbol {
    ScriptLanguageSymbol {
        name: name.to_owned(),
        kind,
        detail: detail.into(),
        documentation: documentation.into(),
        signatures: Vec::new(),
        writable: None,
    }
}

fn catalog(id: &'static str, target: &ScriptTarget) -> ScriptLanguageCatalog {
    let mut symbols = Vec::new();
    for (name, documentation) in keyword_documentation() {
        let detail = if META_KEYS.contains(&name) { "Parameter metadata" } else { "FORM keyword" };
        symbols.push(symbol(name, ScriptSymbolKind::Keyword, detail, documentation));
    }
    for builtin in builtins() {
        let origin = if builtin.origin == BuiltinOrigin::Form { String::new() } else { format!(" ({EXTENSION}.)") };
        let mut function = symbol(
            builtin.name,
            ScriptSymbolKind::Function,
            builtin.signatures.join(" | "),
            format!("{}{origin}", builtin.documentation),
        );
        function.signatures = builtin.signatures.clone();
        symbols.push(function);
    }
    for (name, _) in CONSTANTS {
        symbols.push(symbol(name, ScriptSymbolKind::Variable, "Constant", constant_documentation(name)));
    }
    for input in &target.inputs {
        symbols.push(symbol(
            input.name,
            ScriptSymbolKind::Variable,
            format!("{} input", target.title),
            input.documentation.clone(),
        ));
    }
    for field in &target.fields {
        let detail = format!("Binding field ({}{})", field.ty.id(), if field.writable { "" } else { ", read-only" });
        let mut property = symbol(field.name, ScriptSymbolKind::Property, detail, field.documentation);
        property.writable = Some(field.writable);
        symbols.push(property);
    }
    for name in component_names(ScriptType::Vector) {
        let mut property =
            symbol(name, ScriptSymbolKind::Property, "Vector component", format!("The {name} component of a vector."));
        property.writable = Some(false);
        symbols.push(property);
    }
    for name in component_names(ScriptType::Rgba) {
        let channel = match *name {
            "a" => "alpha",
            "r" => "red",
            "g" => "green",
            _ => "blue",
        };
        let mut property =
            symbol(name, ScriptSymbolKind::Property, "Color channel", format!("The {channel} channel of a color."));
        property.writable = Some(false);
        symbols.push(property);
    }
    let mut swizzle = symbol(
        RGB_SWIZZLE,
        ScriptSymbolKind::Property,
        "Color → vector",
        format!("A color's red, green and blue as a vector; rgba(v, alpha) goes back. ({EXTENSION}.)"),
    );
    swizzle.writable = Some(false);
    symbols.push(swizzle);
    ScriptLanguageCatalog {
        id: id.to_owned(),
        symbols,
    }
}

/// The Pixel Script node's language: FORM syntax over pixels, inputs a–d, fields uv, texel, color and value.
pub static PIXEL_SCRIPT_CATALOG: LazyLock<ScriptLanguageCatalog> =
    LazyLock::new(|| catalog("form-pixel-script", script_target(ScriptKind::Pixel)));

/// The Material Script node's language: the same, wrangling a material.
pub static MATERIAL_SCRIPT_CATALOG: LazyLock<ScriptLanguageCatalog> =
    LazyLock::new(|| catalog("form-material-script", script_target(ScriptKind::Material)));

/// The catalog for a script kind.
pub fn language_catalog(kind: ScriptKind) -> &'static ScriptLanguageCatalog {
    match kind {
        ScriptKind::Material => &MATERIAL_SCRIPT_CATALOG,
        ScriptKind::Pixel => &PIXEL_SCRIPT_CATALOG,
    }
}
