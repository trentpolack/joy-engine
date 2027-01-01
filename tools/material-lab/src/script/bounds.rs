// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The range an expression can take, from the bounds of the parameters (and lets, and loop indices) it uses. The
//! checker sizes nested repeats with it, so `repeat radius*2 + 1 as i` costs what `radius`'s max allows rather than the
//! worst case of every runtime count.

use super::ir::IrExpression;
use joy_engine::node_graph::js;
use std::collections::HashMap;

/// A closed range of values; infinite ends mean "unknown".
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interval {
    pub low: f64,
    pub high: f64,
}

const UNBOUNDED: Interval = Interval {
    low: f64::NEG_INFINITY,
    high: f64::INFINITY,
};

/// The range of `expression` given the ranges of named values. Any component of a vector or color falls within the
/// range.
pub fn interval_of(expression: &IrExpression, known: &HashMap<String, Interval>) -> Interval {
    match expression {
        IrExpression::Constant {
            value,
            ..
        } => Interval {
            low: js::min_of(value),
            high: js::max_of(value),
        },
        IrExpression::Local {
            name,
            ..
        } => known.get(name).copied().unwrap_or(UNBOUNDED),
        IrExpression::Component {
            object,
            ..
        } => interval_of(object, known),
        IrExpression::Unary {
            operand,
            ..
        } => {
            let operand = interval_of(operand, known);
            Interval {
                low: -operand.high,
                high: -operand.low,
            }
        }
        IrExpression::Binary {
            operator,
            left,
            right,
            ..
        } => binary(operator, interval_of(left, known), interval_of(right, known)),
        IrExpression::Call {
            name,
            args,
            ..
        } => {
            let args: Vec<Interval> = args.iter().map(|arg| interval_of(arg, known)).collect();
            call(name, &args)
        }
        _ => UNBOUNDED,
    }
}

fn binary(operator: &str, a: Interval, b: Interval) -> Interval {
    match operator {
        "+" => checked(a.low + b.low, a.high + b.high),
        "-" => checked(a.low - b.high, a.high - b.low),
        "*" => extremes(&[a.low * b.low, a.low * b.high, a.high * b.low, a.high * b.high]),
        "/" => {
            if b.low <= 0.0 && b.high >= 0.0 {
                return UNBOUNDED;
            }
            extremes(&[a.low / b.low, a.low / b.high, a.high / b.low, a.high / b.high])
        }
        _ => UNBOUNDED,
    }
}

/// Monotonic built-ins keep their bounds; anything else is unknown.
fn call(name: &str, args: &[Interval]) -> Interval {
    match name {
        "floor" => checked(args[0].low.floor(), args[0].high.floor()),
        "ceil" => checked(args[0].low.ceil(), args[0].high.ceil()),
        "round" => checked(js::round(args[0].low), js::round(args[0].high)),
        "min" => checked(js::min(args[0].low, args[1].low), js::min(args[0].high, args[1].high)),
        "max" => checked(js::max(args[0].low, args[1].low), js::max(args[0].high, args[1].high)),
        "clamp" => checked(
            js::max(args[1].low, js::min(args[2].low, args[0].low)),
            js::max(args[1].high, js::min(args[2].high, args[0].high)),
        ),
        "abs" => {
            let x = args[0];
            let high = js::max(x.low.abs(), x.high.abs());
            let low = if x.low <= 0.0 && x.high >= 0.0 { 0.0 } else { js::min(x.low.abs(), x.high.abs()) };
            checked(low, high)
        }
        _ => UNBOUNDED,
    }
}

fn extremes(values: &[f64]) -> Interval {
    checked(js::min_of(values), js::max_of(values))
}

/// NaN (∞ - ∞, 0 × ∞) means the range is unknown.
fn checked(low: f64, high: f64) -> Interval {
    if low.is_nan() || high.is_nan() {
        return UNBOUNDED;
    }
    Interval {
        low,
        high,
    }
}
