// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Vocabulary of the FORM-flavored pixel script language. Data only: the lexer, parser, checker, WGSL generator and the
//! editor catalog all read these instead of repeating strings.

use std::f64::consts::{
    E,
    PI,
};

/// Which node a script runs in. Pixel scripts work on color inputs and write a color and a gray; material scripts
/// wrangle a whole material.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScriptKind {
    Pixel,
    Material,
}

impl ScriptKind {
    /// The kind's id ("pixel", "material"), also the word the generated kernel's header comment uses.
    pub fn id(self) -> &'static str {
        match self {
            ScriptKind::Pixel => "pixel",
            ScriptKind::Material => "material",
        }
    }
}

/// Value types. Scalars are f32, vectors vec3f (x, y, z) and colors vec4f (r, g, b, a). FORM's names: `vector(…)` and
/// `rgba(…)` build them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScriptType {
    Scalar,
    Vector,
    Rgba,
}

impl ScriptType {
    /// "scalar", "vector", "rgba": the catalog's spelling.
    pub fn id(self) -> &'static str {
        match self {
            ScriptType::Scalar => "scalar",
            ScriptType::Vector => "vector",
            ScriptType::Rgba => "rgba",
        }
    }
}

/// Kinds of script parameter, as the inspector renders them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScriptParameterKind {
    Scalar,
    Vector,
    Color,
}

/// Language keywords. The same words FORM uses, minus the geometry-only ones.
pub mod keyword {
    pub const PARAM: &str = "param";
    pub const META: &str = "meta";
    pub const LET: &str = "let";
    pub const IF: &str = "if";
    pub const REPEAT: &str = "repeat";
    pub const AS: &str = "as";
    pub const WRANGLE: &str = "wrangle";
    pub const IN: &str = "in";

    /// Every keyword, in declaration order.
    pub const ALL: [&str; 8] = [PARAM, META, LET, IF, REPEAT, AS, WRANGLE, IN];
}

/// The only wrangle domain a texture has.
pub const DOMAIN_PIXELS: &str = "pixels";

/// Parameter metadata keys accepted inside `meta(…)`, in order.
pub const META_MIN: &str = "min";
pub const META_MAX: &str = "max";
pub const META_STEP: &str = "step";
pub const META_KEYS: [&str; 3] = [META_MIN, META_MAX, META_STEP];

/// Binary operator precedence, exactly FORM's: comparisons bind loosest and `^` tightest (right-associative). Unary +/-
/// sits between `*` and `^`, so `-x^2` is `-(x^2)`.
pub fn operator_precedence(symbol: &str) -> Option<u32> {
    match symbol {
        "==" | "!=" | "<" | ">" | "<=" | ">=" => Some(5),
        "+" | "-" => Some(10),
        "*" | "/" | "%" => Some(20),
        "^" => Some(40),
        _ => None,
    }
}

pub const UNARY_PRECEDENCE: u32 = 30;
pub const POWER_OPERATOR: &str = "^";

/// Whether an operator is a comparison (they return 1 or 0).
pub fn is_comparison(operator: &str) -> bool {
    matches!(operator, "==" | "!=" | "<" | ">" | "<=" | ">=")
}

/// Named constants, as in FORM, in declaration order.
pub const CONSTANTS: [(&str, f64); 3] = [("pi", PI), ("tau", PI * 2.0), ("e", E)];

/// Bounds that keep scripts small and shaders quick. Source, token and nesting limits are FORM's; the rest exist
/// because every statement runs once per texel on the GPU.
pub mod limit {
    pub const SOURCE_CHARACTERS: usize = 200_000;
    pub const TOKENS: usize = 40_000;
    pub const BLOCK_DEPTH: usize = 48;
    pub const EXPRESSION_DEPTH: usize = 64;
    pub const NAME_CHARACTERS: usize = 64;
    pub const PARAMETERS: usize = 64;

    /// `repeat` counts are rounded and clamped to this range.
    pub const REPEAT_MIN: f64 = 1.0;
    pub const REPEAT_MAX: f64 = 64.0;

    /// The most iterations nested repeats may run per texel: a 32 × 32 blur. Keeps one dispatch well inside GPU
    /// watchdog limits at full resolution.
    pub const ITERATIONS_PER_TEXEL: f64 = 1024.0;
}

/// Default metadata for color parameters (FORM's rule): 0…1 in hundredths.
pub const COLOR_PARAMETER_MIN: f64 = 0.0;
pub const COLOR_PARAMETER_MAX: f64 = 1.0;
pub const COLOR_PARAMETER_STEP: f64 = 0.01;
