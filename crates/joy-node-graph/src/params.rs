// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Typed parameters: the settings a node stores in the document, as opposed to values that arrive through its ports.

use indexmap::IndexMap;
use serde::{
    Deserialize,
    Deserializer,
    Serialize,
    Serializer,
};
use serde_json::Value;

/// An sRGB color with components in 0…1.
pub type ParamColor = [f64; 3];

/// Seeds are non-negative 31-bit integers, so they survive JSON, f32 packing tricks and every language a file might be
/// read from.
pub const SEED_MAX: u32 = 2_147_483_647;

/// Ramps and curves carry at least two and at most this many points.
pub const POINT_LIMIT: usize = 32;

/// One stop of a color ramp; positions are 0…1 along the ramp.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RampStop {
    /// Where the stop sits along the ramp, from 0 to 1.
    pub position: f64,
    /// The stop's sRGB color.
    pub color: ParamColor,
}

impl RampStop {
    /// A stop of `color` at `position`.
    pub const fn new(position: f64, color: ParamColor) -> Self {
        RampStop {
            position,
            color,
        }
    }
}

/// One control point of a remap curve; both axes are 0…1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CurvePoint {
    /// The input, from 0 to 1.
    pub x: f64,
    /// The output, from 0 to 1.
    pub y: f64,
}

impl CurvePoint {
    /// A point that maps `x` to `y`.
    pub const fn new(x: f64, y: f64) -> Self {
        CurvePoint {
            x,
            y,
        }
    }
}

/// A stored parameter value. Values are plain JSON in documents; the parameter's spec says how to read them, and
/// [`coerce_param`] turns whatever was stored into a valid value of the spec's kind.
#[derive(Clone, Debug, PartialEq)]
pub enum ParamValue {
    /// Float, int and seed parameters (whole numbers for the last two).
    Number(f64),
    /// Bool parameters.
    Bool(bool),
    /// Option ids, asset ids and strings.
    String(String),
    /// Colors (`[r, g, b]`) and vectors (`[x, y]`).
    Numbers(Vec<f64>),
    /// Color ramps.
    Ramp(Vec<RampStop>),
    /// Remap curves.
    Curve(Vec<CurvePoint>),
    /// Anything else a file stored, kept as is: the parameters of a node type this build doesn't know, so saving
    /// doesn't lose them.
    Json(Value),
}

impl ParamValue {
    /// The number, for number values.
    pub fn as_number(&self) -> Option<f64> {
        match self {
            ParamValue::Number(n) => Some(*n),
            _ => None,
        }
    }

    /// The flag, for bool values.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            ParamValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// The text, for string values.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            ParamValue::String(s) => Some(s),
            _ => None,
        }
    }

    /// The components, for colors and vectors.
    pub fn as_numbers(&self) -> Option<&[f64]> {
        match self {
            ParamValue::Numbers(v) => Some(v),
            _ => None,
        }
    }

    /// The stops, for color ramps.
    pub fn as_ramp(&self) -> Option<&[RampStop]> {
        match self {
            ParamValue::Ramp(stops) => Some(stops),
            _ => None,
        }
    }

    /// The points, for remap curves.
    pub fn as_curve(&self) -> Option<&[CurvePoint]> {
        match self {
            ParamValue::Curve(points) => Some(points),
            _ => None,
        }
    }

    /// The value as JSON, the way documents store it.
    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).expect("parameter values are always valid JSON")
    }
}

/// Reads a stored JSON value into the most specific variant that holds it without loss; anything else stays
/// [`ParamValue::Json`].
impl From<Value> for ParamValue {
    fn from(value: Value) -> Self {
        match value {
            Value::Bool(b) => ParamValue::Bool(b),
            Value::Number(n) => match n.as_f64() {
                Some(f) => ParamValue::Number(f),
                None => ParamValue::Json(Value::Number(n)),
            },
            Value::String(s) => ParamValue::String(s),
            Value::Array(items) => {
                if items.iter().all(Value::is_number) {
                    ParamValue::Numbers(items.iter().filter_map(Value::as_f64).collect())
                } else if let Some(stops) = items.iter().map(exact_ramp_stop).collect::<Option<Vec<_>>>() {
                    ParamValue::Ramp(stops)
                } else if let Some(points) = items.iter().map(exact_curve_point).collect::<Option<Vec<_>>>() {
                    ParamValue::Curve(points)
                } else {
                    ParamValue::Json(Value::Array(items))
                }
            }
            other => ParamValue::Json(other),
        }
    }
}

// A stop with exactly `position` and a three-number `color`, nothing else.
fn exact_ramp_stop(value: &Value) -> Option<RampStop> {
    let object = value.as_object().filter(|object| object.len() == 2)?;
    let position = object.get("position")?.as_f64()?;
    let color = object.get("color")?.as_array().filter(|color| color.len() == 3)?;
    Some(RampStop::new(position, [color[0].as_f64()?, color[1].as_f64()?, color[2].as_f64()?]))
}

// A point with exactly `x` and `y`, nothing else.
fn exact_curve_point(value: &Value) -> Option<CurvePoint> {
    let object = value.as_object().filter(|object| object.len() == 2)?;
    Some(CurvePoint::new(object.get("x")?.as_f64()?, object.get("y")?.as_f64()?))
}

impl From<f64> for ParamValue {
    fn from(value: f64) -> Self {
        ParamValue::Number(value)
    }
}

impl From<i32> for ParamValue {
    fn from(value: i32) -> Self {
        ParamValue::Number(f64::from(value))
    }
}

impl From<u32> for ParamValue {
    fn from(value: u32) -> Self {
        ParamValue::Number(f64::from(value))
    }
}

impl From<bool> for ParamValue {
    fn from(value: bool) -> Self {
        ParamValue::Bool(value)
    }
}

impl From<&str> for ParamValue {
    fn from(value: &str) -> Self {
        ParamValue::String(value.to_owned())
    }
}

impl From<String> for ParamValue {
    fn from(value: String) -> Self {
        ParamValue::String(value)
    }
}

impl From<Vec<f64>> for ParamValue {
    fn from(value: Vec<f64>) -> Self {
        ParamValue::Numbers(value)
    }
}

impl<const N: usize> From<[f64; N]> for ParamValue {
    fn from(value: [f64; N]) -> Self {
        ParamValue::Numbers(value.to_vec())
    }
}

impl From<Vec<RampStop>> for ParamValue {
    fn from(value: Vec<RampStop>) -> Self {
        ParamValue::Ramp(value)
    }
}

impl From<Vec<CurvePoint>> for ParamValue {
    fn from(value: Vec<CurvePoint>) -> Self {
        ParamValue::Curve(value)
    }
}

impl Serialize for ParamValue {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            ParamValue::Number(n) => serializer.serialize_f64(*n),
            ParamValue::Bool(b) => serializer.serialize_bool(*b),
            ParamValue::String(s) => serializer.serialize_str(s),
            ParamValue::Numbers(v) => v.serialize(serializer),
            ParamValue::Ramp(stops) => stops.serialize(serializer),
            ParamValue::Curve(points) => points.serialize(serializer),
            ParamValue::Json(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for ParamValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Value::deserialize(deserializer).map(ParamValue::from)
    }
}

/// Parameter values keyed by parameter id, in the node type's order.
pub type ParamValues = IndexMap<String, ParamValue>;

/// Builds [`ParamValues`]: `params! { "scale" => 0.5, "mode" => "ridged" }`.
#[macro_export]
macro_rules! params {
    ($($id:expr => $value:expr),* $(,)?) => {{
        #[allow(unused_mut)]
        let mut values = $crate::ParamValues::new();
        $(values.insert(::std::string::String::from($id), $crate::ParamValue::from($value));)*
        values
    }};
}

/// One choice of an option parameter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParamOption {
    /// The value documents store.
    pub id: String,
    /// The name menus show.
    pub title: String,
}

impl ParamOption {
    /// The choice stored as `id` and shown as `title`.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        ParamOption {
            id: id.into(),
            title: title.into(),
        }
    }
}

impl From<(&str, &str)> for ParamOption {
    fn from((id, title): (&str, &str)) -> Self {
        ParamOption::new(id, title)
    }
}

impl From<&(&str, &str)> for ParamOption {
    fn from((id, title): &(&str, &str)) -> Self {
        ParamOption::new(*id, *title)
    }
}

/// Show a parameter only while another (option or bool) parameter has one of the listed values. Hidden parameters keep
/// their values.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParamCondition {
    /// The id of the parameter it depends on.
    pub param: String,
    /// The values of that parameter that show this one.
    pub is: Vec<ParamValue>,
}

/// A parameter: its id (stored in documents), title, help text, when it's shown, and its kind with the kind's range,
/// default and display hints.
///
/// Serializes to plain JSON objects (`{"id": "scale", "kind": "float", "min": 0, …}`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamSpec {
    /// The key documents store the value under.
    pub id: String,
    /// The label beside the control.
    pub title: String,
    /// A sentence explaining the parameter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    /// When the parameter is shown; always, without a condition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible_when: Option<ParamCondition>,
    /// What the parameter holds.
    #[serde(flatten)]
    pub kind: ParamKind,
}

/// What a parameter holds; decides coercion on read and the inspector control.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum ParamKind {
    /// A number with a fraction.
    Float {
        /// The smallest stored value.
        min: f64,
        /// The largest stored value.
        max: f64,
        /// The value a new node starts with.
        default: f64,
        /// Display hints. The slider may cover a narrower range than the stored limits, and `unit` is shown after the
        /// number (m, °, %).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<f64>,
        /// The unit shown after the number.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unit: Option<String>,
        /// The low end of the slider, when it's above `min`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slider_min: Option<f64>,
        /// The high end of the slider, when it's below `max`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slider_max: Option<f64>,
        /// Whether the slider moves logarithmically.
        #[serde(default, skip_serializing_if = "is_false")]
        logarithmic: bool,
    },
    /// A whole number.
    Int {
        /// The smallest value.
        min: i64,
        /// The largest value.
        max: i64,
        /// The value a new node starts with.
        default: i64,
    },
    /// A switch.
    Bool {
        /// The value a new node starts with.
        default: bool,
    },
    /// One of a list of choices.
    Option {
        /// The choices, in menu order.
        options: Vec<ParamOption>,
        /// The id of the choice a new node starts with.
        default: String,
    },
    /// A random seed, from 0 to [`SEED_MAX`].
    Seed {
        /// The seed a new node starts with.
        default: u32,
    },
    /// An sRGB color.
    Color {
        /// The color a new node starts with.
        default: ParamColor,
    },
    /// Two numbers, such as a position or a size.
    Vector2 {
        /// The smallest value of either component.
        min: f64,
        /// The largest value of either component.
        max: f64,
        /// The value a new node starts with.
        default: [f64; 2],
        /// The increment of the number fields.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<f64>,
    },
    /// A color ramp.
    Ramp {
        /// The stops a new node starts with.
        default: Vec<RampStop>,
    },
    /// A remap curve.
    Curve {
        /// The points a new node starts with.
        default: Vec<CurvePoint>,
    },
    /// A file embedded in the document.
    Asset {
        /// File types the picker offers, as an `accept` list (`image/png,image/jpeg`).
        accept: String,
        /// The asset id a new node starts with, usually empty.
        default: String,
    },
    /// Free text.
    String {
        /// The text a new node starts with.
        default: String,
    },
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Builders for parameter specs, one per kind. Titles default to the id with its first letter capitalized;
/// [`ParamSpec`]'s methods add the rest:
///
/// ```
/// use joy_node_graph::param;
///
/// let scale = param::float("scale", 0.002, 4.0, 0.35).unit("extent").logarithmic().help("Size of the largest features.");
/// let mode = param::option("mode", [("fbm", "Perlin (fBm)"), ("ridged", "Ridged")], "fbm").title("Type");
/// ```
pub mod param {
    use super::{
        CurvePoint,
        ParamColor,
        ParamKind,
        ParamOption,
        ParamSpec,
        RampStop,
    };

    fn spec(id: impl Into<String>, kind: ParamKind) -> ParamSpec {
        let id = id.into();
        ParamSpec {
            title: title_from_id(&id),
            id,
            help: None,
            visible_when: None,
            kind,
        }
    }

    /// A number with a fraction, from `min` to `max`.
    pub fn float(id: impl Into<String>, min: f64, max: f64, default: f64) -> ParamSpec {
        let kind = ParamKind::Float {
            min,
            max,
            default,
            step: None,
            unit: None,
            slider_min: None,
            slider_max: None,
            logarithmic: false,
        };
        spec(id, kind)
    }

    /// A whole number from `min` to `max`.
    pub fn int(id: impl Into<String>, min: i64, max: i64, default: i64) -> ParamSpec {
        spec(
            id,
            ParamKind::Int {
                min,
                max,
                default,
            },
        )
    }

    /// A switch.
    pub fn bool(id: impl Into<String>, default: bool) -> ParamSpec {
        spec(
            id,
            ParamKind::Bool {
                default,
            },
        )
    }

    /// One of `options`, given as `(id, title)` pairs; `default` is an id.
    pub fn option<O: Into<ParamOption>>(
        id: impl Into<String>,
        options: impl IntoIterator<Item = O>,
        default: impl Into<String>,
    ) -> ParamSpec {
        spec(
            id,
            ParamKind::Option {
                options: options.into_iter().map(Into::into).collect(),
                default: default.into(),
            },
        )
    }

    /// The node's random seed: `seed`, 0 by default.
    pub fn seed() -> ParamSpec {
        spec(
            "seed",
            ParamKind::Seed {
                default: 0,
            },
        )
    }

    /// An sRGB color.
    pub fn color(id: impl Into<String>, default: ParamColor) -> ParamSpec {
        spec(
            id,
            ParamKind::Color {
                default,
            },
        )
    }

    /// Two numbers, each from `min` to `max`.
    pub fn vector2(id: impl Into<String>, min: f64, max: f64, default: [f64; 2]) -> ParamSpec {
        spec(
            id,
            ParamKind::Vector2 {
                min,
                max,
                default,
                step: None,
            },
        )
    }

    /// A color ramp, given as its default stops.
    pub fn ramp(id: impl Into<String>, default: impl Into<Vec<RampStop>>) -> ParamSpec {
        spec(
            id,
            ParamKind::Ramp {
                default: default.into(),
            },
        )
    }

    /// A remap curve, given as its default points.
    pub fn curve(id: impl Into<String>, default: impl Into<Vec<CurvePoint>>) -> ParamSpec {
        spec(
            id,
            ParamKind::Curve {
                default: default.into(),
            },
        )
    }

    /// An embedded file (a document asset id), empty by default.
    pub fn asset(id: impl Into<String>, accept: impl Into<String>) -> ParamSpec {
        spec(
            id,
            ParamKind::Asset {
                accept: accept.into(),
                default: String::new(),
            },
        )
    }

    /// Free text.
    pub fn string(id: impl Into<String>, default: impl Into<String>) -> ParamSpec {
        spec(
            id,
            ParamKind::String {
                default: default.into(),
            },
        )
    }

    /// JavaScript's `id.charAt(0).toUpperCase() + id.slice(1)`.
    fn title_from_id(id: &str) -> String {
        let mut chars = id.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => String::new(),
        }
    }
}

impl ParamSpec {
    /// The label beside the control.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// A sentence explaining the parameter, shown as the label's tooltip.
    pub fn help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// Show this parameter only while `param` has one of the values in `is`: `.visible_when("mode", ["radial"])`.
    pub fn visible_when<V: Into<ParamValue>>(
        mut self,
        param: impl Into<String>,
        is: impl IntoIterator<Item = V>,
    ) -> Self {
        self.visible_when = Some(ParamCondition {
            param: param.into(),
            is: is.into_iter().map(Into::into).collect(),
        });
        self
    }

    /// The unit shown after a float's value (`m`, `°`, `%`, or a host's own).
    ///
    /// # Panics
    /// On parameters other than floats, like every float- or vector-only modifier below: that's a mistake in a node
    /// table.
    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        match &mut self.kind {
            ParamKind::Float {
                unit: slot,
                ..
            } => *slot = Some(unit.into()),
            _ => panic!("unit() is for float parameters; {} isn't one", self.id),
        }
        self
    }

    /// The low end of a float's slider, when it's narrower than `min`.
    pub fn slider_min(mut self, value: f64) -> Self {
        match &mut self.kind {
            ParamKind::Float {
                slider_min,
                ..
            } => *slider_min = Some(value),
            _ => panic!("slider_min() is for float parameters; {} isn't one", self.id),
        }
        self
    }

    /// The high end of a float's slider, when it's narrower than `max`.
    pub fn slider_max(mut self, value: f64) -> Self {
        match &mut self.kind {
            ParamKind::Float {
                slider_max,
                ..
            } => *slider_max = Some(value),
            _ => panic!("slider_max() is for float parameters; {} isn't one", self.id),
        }
        self
    }

    /// A float whose slider moves logarithmically (scales, frequencies).
    pub fn logarithmic(mut self) -> Self {
        match &mut self.kind {
            ParamKind::Float {
                logarithmic,
                ..
            } => *logarithmic = true,
            _ => panic!("logarithmic() is for float parameters; {} isn't one", self.id),
        }
        self
    }

    /// The increment of a float's or vector's number fields.
    pub fn step(mut self, value: f64) -> Self {
        match &mut self.kind {
            ParamKind::Float {
                step,
                ..
            }
            | ParamKind::Vector2 {
                step,
                ..
            } => *step = Some(value),
            _ => panic!("step() is for float and vector2 parameters; {} isn't one", self.id),
        }
        self
    }
}

/// A valid value for `spec` from whatever was stored (`None` when nothing was). Numbers are clamped (ints and seeds
/// rounded half up, like JavaScript's `Math.round`), unknown options and wrong types fall back to the default, and
/// ramps and curves keep their well-formed points (up to [`POINT_LIMIT`]), clamped and sorted. Never fails, so old or
/// hand-edited files keep loading when a parameter changes.
pub fn coerce_param(spec: &ParamSpec, raw: Option<&ParamValue>) -> ParamValue {
    match &spec.kind {
        ParamKind::Float {
            min,
            max,
            default,
            ..
        } => ParamValue::Number(clamp(finite_number(raw).unwrap_or(*default), *min, *max)),
        ParamKind::Int {
            min,
            max,
            default,
        } => {
            let value = js_round(finite_number(raw).unwrap_or(*default as f64));
            ParamValue::Number(clamp(value, *min as f64, *max as f64))
        }
        ParamKind::Bool {
            default,
        } => ParamValue::Bool(raw.and_then(ParamValue::as_bool).unwrap_or(*default)),
        ParamKind::Option {
            options,
            default,
        } => match raw {
            Some(ParamValue::String(id)) if options.iter().any(|option| option.id == *id) => {
                ParamValue::String(id.clone())
            }
            _ => ParamValue::String(default.clone()),
        },
        ParamKind::Seed {
            default,
        } => {
            let value = js_round(finite_number(raw).unwrap_or(f64::from(*default)));
            ParamValue::Number(clamp(value, 0.0, f64::from(SEED_MAX)))
        }
        ParamKind::Color {
            default,
        } => ParamValue::Numbers(coerce_color(number_items(raw), *default).to_vec()),
        ParamKind::Vector2 {
            min,
            max,
            default,
            ..
        } => match number_items(raw) {
            Some(items) if items.len() == 2 => ParamValue::Numbers(vec![
                clamp(items[0].unwrap_or(default[0]), *min, *max),
                clamp(items[1].unwrap_or(default[1]), *min, *max),
            ]),
            _ => ParamValue::Numbers(default.to_vec()),
        },
        ParamKind::Ramp {
            default,
        } => ParamValue::Ramp(coerce_ramp(raw, default)),
        ParamKind::Curve {
            default,
        } => ParamValue::Curve(coerce_curve(raw, default)),
        ParamKind::Asset {
            default,
            ..
        }
        | ParamKind::String {
            default,
        } => match raw {
            Some(ParamValue::String(s)) => ParamValue::String(s.clone()),
            _ => ParamValue::String(default.clone()),
        },
    }
}

/// Every parameter of `specs`, with defaults filled in and stored values coerced. Values for parameters `specs` doesn't
/// declare are dropped.
pub fn resolve_params(specs: &[ParamSpec], stored: &ParamValues) -> ParamValues {
    specs.iter().map(|spec| (spec.id.clone(), coerce_param(spec, stored.get(&spec.id)))).collect()
}

/// Whether `spec` should be shown given the node's resolved values.
pub fn is_param_visible(spec: &ParamSpec, values: &ParamValues) -> bool {
    let Some(condition) = &spec.visible_when else { return true };
    let current = values.get(&condition.param);
    condition.is.iter().any(|candidate| Some(candidate) == current)
}

/// Typed, read-only access to a node's resolved parameters, for evaluation code: `params.number("scale")`,
/// `params.ramp("ramp")`.
///
/// Every getter panics when the node doesn't declare `id` or it holds another kind of value. Resolved values always
/// match their specs, so either is a mistake in the node's own code, which evaluating each node type once in a test
/// catches.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParamReader {
    values: ParamValues,
}

impl ParamReader {
    /// A reader over resolved values (see [`resolve_params`]).
    pub fn new(values: ParamValues) -> Self {
        ParamReader {
            values,
        }
    }

    /// Every value, by parameter id.
    pub fn values(&self) -> &ParamValues {
        &self.values
    }

    /// Float, int and seed parameters.
    pub fn number(&self, id: &str) -> f64 {
        self.read(id).as_number().unwrap_or_else(|| wrong_kind(id, "a number"))
    }

    /// Int and seed parameters, which coercion keeps whole.
    pub fn int(&self, id: &str) -> i64 {
        self.number(id) as i64
    }

    /// Bool parameters.
    pub fn bool(&self, id: &str) -> bool {
        self.read(id).as_bool().unwrap_or_else(|| wrong_kind(id, "a bool"))
    }

    /// Option, asset and string parameters.
    pub fn string(&self, id: &str) -> &str {
        self.read(id).as_str().unwrap_or_else(|| wrong_kind(id, "a string"))
    }

    /// Vector parameters, as `[x, y]`.
    pub fn vector2(&self, id: &str) -> [f64; 2] {
        match self.read(id).as_numbers() {
            Some(&[x, y]) => [x, y],
            _ => wrong_kind(id, "a vector2"),
        }
    }

    /// Color parameters, as sRGB from 0 to 1.
    pub fn color(&self, id: &str) -> ParamColor {
        match self.read(id).as_numbers() {
            Some(&[r, g, b]) => [r, g, b],
            _ => wrong_kind(id, "a color"),
        }
    }

    /// Color ramp parameters, sorted by position.
    pub fn ramp(&self, id: &str) -> &[RampStop] {
        self.read(id).as_ramp().unwrap_or_else(|| wrong_kind(id, "a ramp"))
    }

    /// Remap curve parameters, sorted by input.
    pub fn curve(&self, id: &str) -> &[CurvePoint] {
        self.read(id).as_curve().unwrap_or_else(|| wrong_kind(id, "a curve"))
    }

    fn read(&self, id: &str) -> &ParamValue {
        self.values.get(id).unwrap_or_else(|| panic!("Unknown parameter \"{id}\"."))
    }
}

fn wrong_kind(id: &str, kind: &str) -> ! {
    panic!("Parameter \"{id}\" isn't {kind}.")
}

const BLACK: ParamColor = [0.0, 0.0, 0.0];

fn finite_number(raw: Option<&ParamValue>) -> Option<f64> {
    raw.and_then(ParamValue::as_number).filter(|n| n.is_finite())
}

fn finite_json(value: &Value) -> Option<f64> {
    value.as_f64().filter(|n| n.is_finite())
}

/// An array value's elements as finite numbers (`None` for any other element), or `None` when the value isn't an array.
fn number_items(raw: Option<&ParamValue>) -> Option<Vec<Option<f64>>> {
    match raw? {
        ParamValue::Numbers(v) => Some(v.iter().map(|n| Some(*n).filter(|n| n.is_finite())).collect()),
        ParamValue::Ramp(stops) => Some(vec![None; stops.len()]),
        ParamValue::Curve(points) => Some(vec![None; points.len()]),
        ParamValue::Json(Value::Array(items)) => Some(items.iter().map(finite_json).collect()),
        _ => None,
    }
}

fn coerce_color(items: Option<Vec<Option<f64>>>, fallback: ParamColor) -> ParamColor {
    match items {
        Some(items) if items.len() >= 3 => [0, 1, 2].map(|i| clamp(items[i].unwrap_or(fallback[i]), 0.0, 1.0)),
        _ => fallback,
    }
}

fn coerce_ramp(raw: Option<&ParamValue>, fallback: &[RampStop]) -> Vec<RampStop> {
    // Keep well-formed stops only; a ramp needs at least two to interpolate.
    let mut stops: Vec<RampStop> = match raw {
        Some(ParamValue::Ramp(stops)) => stops
            .iter()
            .take(POINT_LIMIT)
            .filter(|stop| stop.position.is_finite())
            .map(|stop| {
                let items = stop.color.iter().map(|c| Some(*c).filter(|c| c.is_finite())).collect();
                RampStop::new(clamp(stop.position, 0.0, 1.0), coerce_color(Some(items), BLACK))
            })
            .collect(),
        Some(ParamValue::Json(Value::Array(items))) => items
            .iter()
            .take(POINT_LIMIT)
            .filter_map(|entry| {
                let record = entry.as_object()?;
                let position = record.get("position").and_then(finite_json)?;
                let color = record.get("color").and_then(Value::as_array).map(|c| c.iter().map(finite_json).collect());
                Some(RampStop::new(clamp(position, 0.0, 1.0), coerce_color(color, BLACK)))
            })
            .collect(),
        _ => Vec::new(),
    };
    if stops.len() < 2 {
        return fallback.to_vec();
    }
    stops.sort_by(|a, b| compare(a.position, b.position));
    stops
}

fn coerce_curve(raw: Option<&ParamValue>, fallback: &[CurvePoint]) -> Vec<CurvePoint> {
    let mut points: Vec<CurvePoint> = match raw {
        Some(ParamValue::Curve(points)) => points
            .iter()
            .take(POINT_LIMIT)
            .filter(|point| point.x.is_finite() && point.y.is_finite())
            .map(|point| CurvePoint::new(clamp(point.x, 0.0, 1.0), clamp(point.y, 0.0, 1.0)))
            .collect(),
        Some(ParamValue::Json(Value::Array(items))) => items
            .iter()
            .take(POINT_LIMIT)
            .filter_map(|entry| {
                let record = entry.as_object()?;
                let x = record.get("x").and_then(finite_json)?;
                let y = record.get("y").and_then(finite_json)?;
                Some(CurvePoint::new(clamp(x, 0.0, 1.0), clamp(y, 0.0, 1.0)))
            })
            .collect(),
        _ => Vec::new(),
    };
    if points.len() < 2 {
        return fallback.to_vec();
    }
    points.sort_by(|a, b| compare(a.x, b.x));
    points
}

/// `a - b` as an ordering, as JavaScript's sort comparator (so `-0` and `0` tie and the stable sort keeps their order).
fn compare(a: f64, b: f64) -> std::cmp::Ordering {
    a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
}

/// `Math.min(max, Math.max(min, value))`.
fn clamp(value: f64, min: f64, max: f64) -> f64 {
    max.min(min.max(value))
}

/// JavaScript's `Math.round`: halves round up (towards +∞), unlike `f64::round`.
pub(crate) fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 { floor + 1.0 } else { floor }
}

#[cfg(test)]
#[path = "params.test.rs"]
mod tests;
