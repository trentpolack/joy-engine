// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! FORM's parameter rules: the default's type picks the control (number → scalar, vector(…) → vector, rgba(…) → color).
//! Scalars and vectors need min, max and step, applied to every component; colors default to 0…1 in steps of 0.01 and
//! can't widen that.
//!
//! A script node stores its parameter overrides as JSON text, `{"name": number | number[]}`, written by the inspector.
//! Reading is lenient, like FORM's overrides: unknown names and mistyped entries are ignored so editing the script
//! never breaks the document.

use super::constants::{
    COLOR_PARAMETER_MAX,
    COLOR_PARAMETER_MIN,
    COLOR_PARAMETER_STEP,
    META_KEYS,
    META_MAX,
    META_MIN,
    META_STEP,
    ScriptParameterKind,
    ScriptType,
};
use indexmap::IndexMap;
use joy_engine::node_graph::js;
use serde_json::Value;

/// A script parameter as the inspector renders it and the node packs it. Every vector has one entry per component (1, 3
/// or 4).
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptParameter {
    pub name: String,
    pub kind: ScriptParameterKind,
    pub default: Vec<f64>,
    pub min: Vec<f64>,
    pub max: Vec<f64>,
    pub step: Vec<f64>,
}

/// A declaration whose default and metadata are already constant numbers.
pub struct ParameterDeclaration<'a> {
    pub name: &'a str,
    pub ty: ScriptType,
    pub value: &'a [f64],
    /// Metadata keys and values, in the order written.
    pub metadata: &'a [(String, f64)],
}

/// Why a declaration is invalid, and what to point at: the declaration or one metadata key.
#[derive(Clone, Debug, PartialEq)]
pub struct ParameterProblem {
    pub message: String,
    pub key: Option<&'static str>,
}

/// Validate a declaration and describe its control.
pub fn create_script_parameter(declaration: &ParameterDeclaration) -> Result<ScriptParameter, ParameterProblem> {
    let name = declaration.name;
    let kind = parameter_kind(declaration.ty);
    let is_color = kind == ScriptParameterKind::Color;
    let get = |key: &str| declaration.metadata.iter().find(|(k, _)| k == key).map(|(_, v)| *v);

    let missing: Vec<&str> = META_KEYS.iter().copied().filter(|key| get(key).is_none()).collect();
    if !is_color && !missing.is_empty() {
        return Err(ParameterProblem {
            message: format!(
                "Scalar and vector parameters need meta(min=…, max=…, step=…); '{name}' is missing {}.",
                missing.join(", ")
            ),
            key: None,
        });
    }
    let min = get(META_MIN).unwrap_or(COLOR_PARAMETER_MIN);
    let max = get(META_MAX).unwrap_or(COLOR_PARAMETER_MAX);
    let step = get(META_STEP).unwrap_or(COLOR_PARAMETER_STEP);
    let value = declaration.value;

    if is_color
        && (min < COLOR_PARAMETER_MIN
            || max > COLOR_PARAMETER_MAX
            || value.iter().any(|component| *component < 0.0 || *component > 1.0))
    {
        let key = if min < 0.0 {
            Some(META_MIN)
        } else if max > 1.0 {
            Some(META_MAX)
        } else {
            None
        };
        return Err(ParameterProblem {
            message: format!("Color parameters require components and bounds in 0–1 ('{name}')."),
            key,
        });
    }
    if min > max {
        return Err(ParameterProblem {
            message: format!("Parameter '{name}' requires min ≤ max."),
            key: Some(META_MIN),
        });
    }
    if step <= 0.0 {
        return Err(ParameterProblem {
            message: format!("Parameter '{name}' requires a positive step."),
            key: Some(META_STEP),
        });
    }
    if value.iter().any(|component| *component < min || *component > max) {
        return Err(ParameterProblem {
            message: format!("Parameter '{name}' requires min ≤ default ≤ max."),
            key: None,
        });
    }

    let count = value.len();
    Ok(ScriptParameter {
        name: name.to_owned(),
        kind,
        default: value.to_vec(),
        min: vec![min; count],
        max: vec![max; count],
        step: vec![step; count],
    })
}

/// The control kind for a default value's type.
pub fn parameter_kind(ty: ScriptType) -> ScriptParameterKind {
    match ty {
        ScriptType::Scalar => ScriptParameterKind::Scalar,
        ScriptType::Vector => ScriptParameterKind::Vector,
        ScriptType::Rgba => ScriptParameterKind::Color,
    }
}

/// A stored override: one number, or one per component.
#[derive(Clone, Debug, PartialEq)]
pub enum ScriptValue {
    Number(f64),
    Components(Vec<f64>),
}

/// The overrides a node stores, by parameter name, in the order written.
pub type ScriptValues = IndexMap<String, ScriptValue>;

/// The overrides in a node's `values` text; anything unreadable is empty.
pub fn parse_script_values(text: &str) -> ScriptValues {
    let mut values = ScriptValues::new();
    let Ok(Value::Object(object)) = serde_json::from_str::<Value>(text) else { return values };
    for (name, value) in object {
        match value {
            Value::Number(number) => {
                if let Some(number) = number.as_f64().filter(|n| n.is_finite()) {
                    values.insert(name, ScriptValue::Number(number));
                }
            }
            Value::Array(items) => {
                let numbers: Option<Vec<f64>> = items.iter().map(Value::as_f64).collect();
                if let Some(numbers) = numbers {
                    values.insert(name, ScriptValue::Components(numbers));
                }
            }
            _ => {}
        }
    }
    values
}

/// The `values` text for overrides, written as JavaScript's `JSON.stringify` writes it (the format documents store).
pub fn serialize_script_values(values: &ScriptValues) -> String {
    let object: serde_json::Map<String, Value> = values
        .iter()
        .map(|(name, value)| {
            let value = match value {
                ScriptValue::Number(number) => serde_json::json!(number),
                ScriptValue::Components(components) => serde_json::json!(components),
            };
            (name.clone(), value)
        })
        .collect();
    joy_engine::node_graph::json::stringify(&Value::Object(object))
}

/// Each parameter's value, by parameter index: the default, replaced by a well-shaped override and clamped to the
/// declared bounds. A color may be given as RGB (keeping its default alpha); non-finite components keep the default.
pub fn resolve_script_values(parameters: &[ScriptParameter], overrides: &ScriptValues) -> Vec<Vec<f64>> {
    parameters
        .iter()
        .map(|parameter| {
            let mut resolved = parameter.default.clone();
            if let Some(components) = shaped(parameter, overrides.get(&parameter.name)) {
                for (index, component) in components.iter().enumerate() {
                    if component.is_finite() {
                        resolved[index] = *component;
                    }
                }
            }
            resolved
                .iter()
                .enumerate()
                .map(|(index, component)| js::max(parameter.min[index], js::min(parameter.max[index], *component)))
                .collect()
        })
        .collect()
}

/// [`resolve_script_values`] from a node's `values` text.
pub fn resolve_script_values_text(parameters: &[ScriptParameter], text: &str) -> Vec<Vec<f64>> {
    resolve_script_values(parameters, &parse_script_values(text))
}

/// The override's components when its shape suits the parameter.
fn shaped<'a>(parameter: &ScriptParameter, value: Option<&'a ScriptValue>) -> Option<std::borrow::Cow<'a, [f64]>> {
    let count = parameter.default.len();
    match (parameter.kind, value?) {
        (ScriptParameterKind::Scalar, ScriptValue::Number(number)) => Some(std::borrow::Cow::Owned(vec![*number])),
        (ScriptParameterKind::Scalar, _) => None,
        (_, ScriptValue::Number(_)) => None,
        (kind, ScriptValue::Components(components)) => {
            let fits =
                components.len() == count || (kind == ScriptParameterKind::Color && components.len() + 1 == count);
            fits.then_some(std::borrow::Cow::Borrowed(components.as_slice()))
        }
    }
}
