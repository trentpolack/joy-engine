// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The language's built-in functions: what they accept, what they return, how to evaluate them when every argument is a
//! constant, and how the editor documents them. WGSL lives in `emitter.rs`.

use super::constants::ScriptType::{
    self,
    Rgba as C,
    Scalar as S,
    Vector as V,
};
use super::types::describe_type;
use joy_engine::form::form_noise;
use joy_engine::math::deterministic;
use joy_engine::node_graph::js;
use std::sync::LazyLock;

/// Where a built-in comes from: FORM itself, or Material Lab's pixel extensions (documented as such in the catalog).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinOrigin {
    Form,
    MaterialLab,
}

/// How a built-in's arguments are checked.
///
/// Component-wise: every argument is a scalar or the same vector/color type;
///   scalars broadcast and the result has the widest type (FORM's math only
///   takes scalars; component-wise use is an extension).
/// Fixed: one of the listed overloads. Sample: an input name, then a position (checked by the checker itself).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinShape {
    Componentwise,
    Fixed,
    Sample,
}

pub const SMOOTHSTEP: &str = "smoothstep";
pub const NORMALIZE: &str = "normalize";
pub const RAND: &str = "rand";
pub const SAMPLE: &str = "sample";

#[derive(Clone, Debug)]
pub struct BuiltinParameter {
    pub name: &'static str,
    pub types: &'static [ScriptType],
    pub optional: bool,
}

#[derive(Clone, Debug)]
pub struct BuiltinOverload {
    pub parameters: Vec<BuiltinParameter>,
    pub result: ScriptType,
}

/// What the checker knows about an argument.
#[derive(Clone, Debug)]
pub struct ArgumentInfo {
    pub ty: ScriptType,
    /// Components when the argument is a compile-time constant.
    pub constant: Option<Vec<f64>>,
}

type ScalarFn = fn(&[f64]) -> f64;
type FoldFn = fn(&[Vec<f64>]) -> Vec<f64>;
type ValidateFn = fn(&[ArgumentInfo]) -> Option<String>;

#[derive(Clone, Debug)]
pub struct BuiltinFunction {
    pub name: &'static str,
    pub origin: BuiltinOrigin,
    pub shape: BuiltinShape,
    pub signatures: Vec<String>,
    pub documentation: String,
    /// Component-wise built-ins: argument count and the per-component function.
    pub arity: usize,
    pub scalar: Option<ScalarFn>,
    /// Fixed built-ins: overloads, and evaluation for constant arguments (absent when the function only runs on the
    /// GPU).
    pub overloads: Vec<BuiltinOverload>,
    pub fold: Option<FoldFn>,
    /// A rule constant arguments must satisfy: an error message, or none.
    pub validate: Option<ValidateFn>,
    /// Draws from the per-texel random stream (never constant).
    pub random: bool,
}

/// A resolved call: the result type and, for fixed built-ins, the overload.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedCall {
    pub ty: ScriptType,
    pub overload: usize,
}

/// Why a call doesn't type-check, and which argument is at fault (none for the wrong number of arguments).
#[derive(Clone, Debug, PartialEq)]
pub struct CallProblem {
    pub message: String,
    pub argument: Option<usize>,
}

fn componentwise(
    name: &'static str,
    origin: BuiltinOrigin,
    signature: &str,
    documentation: &str,
    arity: usize,
    scalar: ScalarFn,
    validate: Option<ValidateFn>,
) -> BuiltinFunction {
    BuiltinFunction {
        name,
        origin,
        shape: BuiltinShape::Componentwise,
        signatures: vec![signature.to_owned()],
        documentation: documentation.to_owned(),
        arity,
        scalar: Some(scalar),
        overloads: Vec::new(),
        fold: None,
        validate,
        random: false,
    }
}

fn fixed(
    name: &'static str,
    origin: BuiltinOrigin,
    documentation: impl Into<String>,
    overloads: Vec<BuiltinOverload>,
    fold: Option<FoldFn>,
) -> BuiltinFunction {
    BuiltinFunction {
        name,
        origin,
        shape: BuiltinShape::Fixed,
        signatures: overloads.iter().map(|overload| signature_of(name, overload)).collect(),
        documentation: documentation.into(),
        arity: 0,
        scalar: None,
        overloads,
        fold,
        validate: None,
        random: false,
    }
}

fn parameter(name: &'static str, types: &'static [ScriptType]) -> BuiltinParameter {
    BuiltinParameter {
        name,
        types,
        optional: false,
    }
}

fn optional(name: &'static str, types: &'static [ScriptType]) -> BuiltinParameter {
    BuiltinParameter {
        name,
        types,
        optional: true,
    }
}

fn overload(parameters: Vec<BuiltinParameter>, result: ScriptType) -> BuiltinOverload {
    BuiltinOverload {
        parameters,
        result,
    }
}

fn signature_of(name: &str, overload: &BuiltinOverload) -> String {
    let required: Vec<&str> = overload.parameters.iter().filter(|p| !p.optional).map(|p| p.name).collect();
    let optional: String =
        overload.parameters.iter().filter(|p| p.optional).map(|p| format!("[, {}]", p.name)).collect();
    format!("{name}({}{optional})", required.join(", "))
}

/// FORM's smoothstep, which refuses empty or reversed edges.
fn smoothstep(args: &[f64]) -> f64 {
    let (low, high, value) = (args[0], args[1], args[2]);
    let t = js::max(0.0, js::min(1.0, (value - low) / (high - low)));
    t * t * (3.0 - 2.0 * t)
}

fn component(values: &[f64], index: usize) -> f64 {
    if values.len() == 1 { values[0] } else { values[index] }
}

fn smoothstep_edges(args: &[ArgumentInfo]) -> Option<String> {
    let (Some(low), Some(high)) = (&args[0].constant, &args[1].constant) else { return None };
    let count = low.len().max(high.len());
    (0..count).any(|i| component(high, i) <= component(low, i)).then(|| "smoothstep requires low < high.".to_owned())
}

fn nonzero_vector(args: &[ArgumentInfo]) -> Option<String> {
    let vector = args[0].constant.as_ref()?;
    vector.iter().all(|value| *value == 0.0).then(|| "normalize expects a nonzero vector.".to_owned())
}

/// FORM's normalize scales first so huge or tiny vectors don't overflow.
fn normalize(vector: &[f64]) -> Vec<f64> {
    let scale = js::max_of(&vector.iter().map(|v| v.abs()).collect::<Vec<_>>());
    if scale == 0.0 {
        return vec![0.0, 0.0, 0.0];
    }
    let scaled: Vec<f64> = vector.iter().map(|value| value / scale).collect();
    let length = js::hypot(&scaled);
    scaled.iter().map(|value| value / length).collect()
}

const UV: &[ScriptType] = &[V];
const SCALAR: &[ScriptType] = &[S];

const NOISE_TILING: &str = "Tiles: scale is how many features fit across the tile, rounded to a whole number. The optional seed picks another pattern; the node's seed varies them all.";

fn noise_uv_scale_seed() -> Vec<BuiltinParameter> {
    vec![parameter("uv", UV), parameter("scale", SCALAR), optional("seed", SCALAR)]
}

fn noise_octaves() -> Vec<BuiltinParameter> {
    vec![parameter("uv", UV), parameter("scale", SCALAR), parameter("octaves", SCALAR), optional("seed", SCALAR)]
}

static DEFINITIONS: LazyLock<Vec<BuiltinFunction>> = LazyLock::new(|| {
    use BuiltinOrigin::{
        Form as FORM,
        MaterialLab as LAB,
    };
    let mut rand = fixed(
        RAND,
        FORM,
        "rand(): a random 0…1 number, new at every call, different at every texel, seeded by the node's seed. rand(x) (an extension): a random 0…1 number hashed from a scalar or vector, the same for the same x, e.g. rand(floor(p.uv*8)) for one value per square.",
        vec![overload(vec![], S), overload(vec![parameter("x", &[S, V])], S)],
        None,
    );
    rand.random = true;
    let mut normalize_builtin = fixed(
        NORMALIZE,
        FORM,
        "v scaled to length 1. A zero vector stays zero on the GPU.",
        vec![overload(vec![parameter("v", &[V])], V)],
        Some(|args| normalize(&args[0])),
    );
    normalize_builtin.validate = Some(nonzero_vector);
    vec![
        // FORM's math, component-wise on vectors and colors.
        componentwise("sin", FORM, "sin(x)", "Sine of x radians.", 1, |a| deterministic::sin(a[0]), None),
        componentwise("cos", FORM, "cos(x)", "Cosine of x radians.", 1, |a| deterministic::cos(a[0]), None),
        componentwise("tan", FORM, "tan(x)", "Tangent of x radians.", 1, |a| deterministic::tan(a[0]), None),
        componentwise("abs", FORM, "abs(x)", "Absolute value.", 1, |a| a[0].abs(), None),
        componentwise("sqrt", FORM, "sqrt(x)", "Square root.", 1, |a| a[0].sqrt(), None),
        componentwise("floor", FORM, "floor(x)", "The whole number at or below x.", 1, |a| a[0].floor(), None),
        componentwise("ceil", FORM, "ceil(x)", "The whole number at or above x.", 1, |a| a[0].ceil(), None),
        componentwise(
            "round",
            FORM,
            "round(x)",
            "The nearest whole number; halves round up, as in FORM.",
            1,
            |a| js::round(a[0]),
            None,
        ),
        componentwise("exp", FORM, "exp(x)", "e raised to x.", 1, |a| deterministic::exp(a[0]), None),
        componentwise("log", FORM, "log(x)", "Natural logarithm.", 1, |a| deterministic::ln(a[0]), None),
        componentwise("min", FORM, "min(a, b)", "The smaller of a and b.", 2, |a| js::min(a[0], a[1]), None),
        componentwise(
            "max",
            FORM,
            "max(a, b)",
            "The larger of a and b. max(a, b) of two 0/1 tests is \"either\".",
            2,
            |a| js::max(a[0], a[1]),
            None,
        ),
        componentwise(
            "pow",
            FORM,
            "pow(a, b)",
            "a raised to b, the same as a^b. A negative a needs a whole-number b.",
            2,
            |a| js_pow(a[0], a[1]),
            None,
        ),
        componentwise(
            "atan2",
            FORM,
            "atan2(y, x)",
            "The angle of (x, y) in radians, -pi…pi.",
            2,
            |a| deterministic::atan2(a[0], a[1]),
            None,
        ),
        componentwise(
            "clamp",
            FORM,
            "clamp(x, min, max)",
            "x limited to min…max.",
            3,
            |a| js::max(a[1], js::min(a[2], a[0])),
            None,
        ),
        componentwise(
            "mix",
            FORM,
            "mix(a, b, t)",
            "Blend from a (t = 0) to b (t = 1). Works on scalars, vectors and colors.",
            3,
            |a| a[0] + (a[1] - a[0]) * a[2],
            None,
        ),
        componentwise(
            SMOOTHSTEP,
            FORM,
            "smoothstep(low, high, value)",
            "A smooth 0…1 ramp as value goes from low to high (low < high).",
            3,
            smoothstep,
            Some(smoothstep_edges),
        ),
        // Pixel helpers.
        componentwise(
            "fract",
            LAB,
            "fract(x)",
            "x minus floor(x): the repeating 0…1 part. fract(p.uv*4) repeats the tile four times.",
            1,
            |a| a[0] - a[0].floor(),
            None,
        ),
        componentwise("sign", LAB, "sign(x)", "-1, 0 or 1 by the sign of x.", 1, |a| js::sign(a[0]), None),
        componentwise(
            "step",
            LAB,
            "step(edge, x)",
            "1 where x ≥ edge, otherwise 0: a hard threshold.",
            2,
            |a| if a[1] >= a[0] { 1.0 } else { 0.0 },
            None,
        ),
        fixed(
            "noise",
            FORM,
            "FORM's smooth value noise, -1…1, on a whole-number lattice. It doesn't tile; use perlin or fbm for seamless textures.",
            vec![overload(vec![parameter("x", SCALAR), parameter("y", SCALAR), parameter("z", SCALAR)], S)],
            Some(|args| vec![form_noise(args[0][0], args[1][0], args[2][0])]),
        ),
        fixed(
            "vector",
            FORM,
            "An XYZ vector.",
            vec![overload(vec![parameter("x", SCALAR), parameter("y", SCALAR), parameter("z", SCALAR)], V)],
            Some(|args| args.iter().map(|arg| arg[0]).collect()),
        ),
        fixed(
            "rgba",
            FORM,
            "A color from red, green, blue and alpha in 0…1 (sRGB, as color pickers show it). rgba(v, alpha) makes one from a vector's x, y, z (an extension).",
            vec![
                overload(
                    vec![
                        parameter("r", SCALAR),
                        parameter("g", SCALAR),
                        parameter("b", SCALAR),
                        parameter("alpha", SCALAR),
                    ],
                    C,
                ),
                overload(vec![parameter("v", &[V]), parameter("alpha", SCALAR)], C),
            ],
            Some(|args| args.iter().flatten().copied().collect()),
        ),
        fixed(
            "length",
            FORM,
            "The length of a vector.",
            vec![overload(vec![parameter("v", &[V])], S)],
            Some(|args| vec![js::hypot(&args[0])]),
        ),
        normalize_builtin,
        fixed(
            "dot",
            FORM,
            "The dot product of two vectors.",
            vec![overload(vec![parameter("a", &[V]), parameter("b", &[V])], S)],
            Some(|args| {
                let (a, b) = (&args[0], &args[1]);
                vec![a[0] * b[0] + a[1] * b[1] + a[2] * b[2]]
            }),
        ),
        fixed(
            "cross",
            FORM,
            "The cross product of two vectors.",
            vec![overload(vec![parameter("a", &[V]), parameter("b", &[V])], V)],
            Some(|args| {
                let (a, b) = (&args[0], &args[1]);
                vec![a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
            }),
        ),
        fixed(
            "distance",
            LAB,
            "The distance between two points. distance(p.uv, vector(0.5, 0.5, 0)) is a radial gradient.",
            vec![overload(vec![parameter("a", &[V]), parameter("b", &[V])], S)],
            Some(|args| {
                let (a, b) = (&args[0], &args[1]);
                vec![js::hypot(&[a[0] - b[0], a[1] - b[1], a[2] - b[2]])]
            }),
        ),
        fixed(
            "luma",
            LAB,
            "The brightness of a color (Rec. 709 weights on its sRGB values), as a gray input would see it. Also accepts a vector of r, g, b.",
            vec![overload(vec![parameter("color", &[C, V])], S)],
            Some(|args| {
                let color = &args[0];
                vec![0.2126 * color[0] + 0.7152 * color[1] + 0.0722 * color[2]]
            }),
        ),
        fixed(
            "perlin",
            LAB,
            format!("Tileable gradient noise, about -1…1, at a texture-space position (x and y are used). {NOISE_TILING}"),
            vec![overload(noise_uv_scale_seed(), S)],
            None,
        ),
        fixed(
            "fbm",
            LAB,
            format!("Tileable fractal noise, about -1…1: perlin noise in 1–10 octaves, each twice as fine and half as strong. {NOISE_TILING}"),
            vec![overload(noise_octaves(), S)],
            None,
        ),
        fixed(
            "ridged",
            LAB,
            format!("Tileable ridged noise, 0…1: sharp crests for veins, cracks and ridges. {NOISE_TILING}"),
            vec![overload(noise_octaves(), S)],
            None,
        ),
        fixed(
            "billow",
            LAB,
            format!("Tileable billow noise, 0…1: puffy lumps with creased valleys. {NOISE_TILING}"),
            vec![overload(noise_octaves(), S)],
            None,
        ),
        fixed(
            "cells",
            LAB,
            format!("Tileable cellular (Worley) noise: the distance to the nearest scattered point, in cells: 0 at the points, about 0.5–1 between them. {NOISE_TILING}"),
            vec![overload(noise_uv_scale_seed(), S)],
            None,
        ),
        fixed(
            "cellEdge",
            LAB,
            format!("The distance to the nearest border between the cells of cells(uv, scale), in cells; 0 on the border. Mortar, cracks, crazing. {NOISE_TILING}"),
            vec![overload(noise_uv_scale_seed(), S)],
            None,
        ),
        fixed(
            "cellId",
            LAB,
            format!("A random 0…1 number for each cell of cells(uv, scale): per-stone color, per-tile wear. {NOISE_TILING}"),
            vec![overload(noise_uv_scale_seed(), S)],
            None,
        ),
        rand,
        BuiltinFunction {
            name: SAMPLE,
            origin: LAB,
            shape: BuiltinShape::Sample,
            signatures: vec!["sample(input, uv)".to_owned()],
            documentation: "Read a color input at another position (bilinear, wrapping around the tile), for blurs, offsets and warps. input is one of the node's color inputs, such as a.".to_owned(),
            arity: 0,
            scalar: None,
            overloads: Vec::new(),
            fold: None,
            validate: None,
            random: false,
        },
    ]
});

/// `a ** b` as JavaScript evaluates it (`1 ** ±Infinity` is NaN there).
fn js_pow(a: f64, b: f64) -> f64 {
    if b.is_infinite() && a.abs() == 1.0 {
        return f64::NAN;
    }
    deterministic::powf(a, b)
}

/// Every built-in function, in declaration order.
pub fn builtins() -> &'static [BuiltinFunction] {
    &DEFINITIONS
}

/// A built-in by name.
pub fn builtin(name: &str) -> Option<&'static BuiltinFunction> {
    DEFINITIONS.iter().find(|builtin| builtin.name == name)
}

/// Check a call's argument types.
pub fn resolve_call(builtin: &BuiltinFunction, args: &[ArgumentInfo]) -> Result<ResolvedCall, CallProblem> {
    if builtin.shape == BuiltinShape::Componentwise {
        return resolve_componentwise(builtin, args);
    }
    resolve_fixed(builtin, args)
}

fn resolve_componentwise(builtin: &BuiltinFunction, args: &[ArgumentInfo]) -> Result<ResolvedCall, CallProblem> {
    let arity = builtin.arity;
    if args.len() != arity {
        return Err(CallProblem {
            message: format!(
                "{} expects {arity} argument{}: {}; received {}.",
                builtin.name,
                if arity == 1 { "" } else { "s" },
                builtin.signatures[0],
                args.len()
            ),
            argument: None,
        });
    }
    let mut wide = ScriptType::Scalar;
    for (i, arg) in args.iter().enumerate() {
        if arg.ty == ScriptType::Scalar {
            continue;
        }
        if wide != ScriptType::Scalar && arg.ty != wide {
            return Err(CallProblem {
                message: format!(
                    "{} can't mix a vector and a color. Convert one with rgba(v, alpha) or c.rgb.",
                    builtin.name
                ),
                argument: Some(i),
            });
        }
        wide = arg.ty;
    }
    Ok(ResolvedCall {
        ty: wide,
        overload: 0,
    })
}

fn resolve_fixed(builtin: &BuiltinFunction, args: &[ArgumentInfo]) -> Result<ResolvedCall, CallProblem> {
    let overloads = &builtin.overloads;
    let candidates: Vec<usize> = (0..overloads.len())
        .filter(|index| {
            let parameters = &overloads[*index].parameters;
            let required = parameters.iter().filter(|p| !p.optional).count();
            args.len() >= required && args.len() <= parameters.len()
        })
        .collect();
    if candidates.is_empty() {
        return Err(CallProblem {
            message: format!(
                "{} expects {}: {}; received {}.",
                builtin.name,
                describe_counts(overloads),
                builtin.signatures.join(" or "),
                args.len()
            ),
            argument: None,
        });
    }

    for &index in &candidates {
        let parameters = &overloads[index].parameters;
        if args.iter().enumerate().all(|(position, arg)| parameters[position].types.contains(&arg.ty)) {
            return Ok(ResolvedCall {
                ty: overloads[index].result,
                overload: index,
            });
        }
    }

    // Report the first argument that no candidate accepts.
    let first = &overloads[candidates[0]].parameters;
    for (position, arg) in args.iter().enumerate() {
        let mut accepted: Vec<ScriptType> = Vec::new();
        for &index in &candidates {
            for ty in overloads[index].parameters[position].types {
                if !accepted.contains(ty) {
                    accepted.push(*ty);
                }
            }
        }
        if !accepted.contains(&arg.ty) {
            let what = if candidates.len() == 1 {
                format!("{}'s {}", builtin.name, first[position].name)
            } else {
                format!("Argument {} of {}", position + 1, builtin.name)
            };
            let types: Vec<&str> = accepted.iter().map(|ty| describe_type(*ty)).collect();
            return Err(CallProblem {
                message: format!("{what} must be {}; received {}.", types.join(" or "), describe_type(arg.ty)),
                argument: Some(position),
            });
        }
    }
    Err(CallProblem {
        message: format!("These arguments don't match {}.", builtin.signatures.join(" or ")),
        argument: None,
    })
}

fn describe_counts(overloads: &[BuiltinOverload]) -> String {
    let mut counts: Vec<usize> = Vec::new();
    for overload in overloads {
        let required = overload.parameters.iter().filter(|p| !p.optional).count();
        for count in required..=overload.parameters.len() {
            if !counts.contains(&count) {
                counts.push(count);
            }
        }
    }
    counts.sort_unstable();
    let last = counts[counts.len() - 1];
    let text = if counts.len() == 1 {
        last.to_string()
    } else {
        let head: Vec<String> = counts[..counts.len() - 1].iter().map(usize::to_string).collect();
        format!("{} or {last}", head.join(", "))
    };
    let plural = if counts.len() == 1 && last == 1 { "" } else { "s" };
    format!("{text} argument{plural}")
}

/// Evaluate a call whose arguments are all constants, or `None` when the function only runs on the GPU.
pub fn fold_call(builtin: &BuiltinFunction, args: &[Vec<f64>]) -> Option<Vec<f64>> {
    if builtin.random || builtin.shape == BuiltinShape::Sample {
        return None;
    }
    if builtin.shape == BuiltinShape::Componentwise
        && let Some(scalar) = builtin.scalar
    {
        let count = args.iter().map(Vec::len).max().unwrap_or(0);
        return Some(
            (0..count)
                .map(|i| {
                    let components: Vec<f64> = args.iter().map(|arg| component(arg, i)).collect();
                    scalar(&components)
                })
                .collect(),
        );
    }
    builtin.fold.map(|fold| fold(args))
}
