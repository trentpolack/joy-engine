// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The checked program: every name resolved, every expression typed, constants folded. The WGSL emitter reads only
//! this, never the syntax.

use super::constants::{
    ScriptKind,
    ScriptType,
};
use super::parameters::ScriptParameter;

#[derive(Clone, Debug, PartialEq)]
pub enum IrExpression {
    Constant {
        ty: ScriptType,
        value: Vec<f64>,
    },
    /// A value the generated code names: a let, a parameter or a loop index.
    Local {
        ty: ScriptType,
        name: String,
    },
    Field {
        ty: ScriptType,
        field: String,
    },
    /// An input read at the current texel.
    Input {
        ty: ScriptType,
        input: String,
    },
    Unary {
        ty: ScriptType,
        operand: Box<IrExpression>,
    },
    /// Arithmetic `+ - * / % ^`, component-wise with scalar broadcast.
    Binary {
        ty: ScriptType,
        operator: String,
        left: Box<IrExpression>,
        right: Box<IrExpression>,
    },
    /// A scalar comparison, 1 or 0.
    Compare {
        ty: ScriptType,
        operator: String,
        left: Box<IrExpression>,
        right: Box<IrExpression>,
    },
    /// `.x`, `.r` or the `.rgb` swizzle.
    Component {
        ty: ScriptType,
        object: Box<IrExpression>,
        component: String,
    },
    Call {
        ty: ScriptType,
        name: String,
        overload: usize,
        args: Vec<IrExpression>,
        /// Distinguishes random call sites (rand()) from each other.
        site: u32,
    },
    Sample {
        ty: ScriptType,
        input: String,
        position: Box<IrExpression>,
    },
}

impl IrExpression {
    pub fn ty(&self) -> ScriptType {
        match self {
            IrExpression::Constant {
                ty,
                ..
            }
            | IrExpression::Local {
                ty,
                ..
            }
            | IrExpression::Field {
                ty,
                ..
            }
            | IrExpression::Input {
                ty,
                ..
            }
            | IrExpression::Unary {
                ty,
                ..
            }
            | IrExpression::Binary {
                ty,
                ..
            }
            | IrExpression::Compare {
                ty,
                ..
            }
            | IrExpression::Component {
                ty,
                ..
            }
            | IrExpression::Call {
                ty,
                ..
            }
            | IrExpression::Sample {
                ty,
                ..
            } => *ty,
        }
    }

    /// The components of a folded constant.
    pub fn constant(&self) -> Option<&[f64]> {
        match self {
            IrExpression::Constant {
                value,
                ..
            } => Some(value),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum IrStatement {
    Let {
        name: String,
        value: IrExpression,
    },
    Assign {
        field: String,
        value: IrExpression,
    },
    If {
        condition: IrExpression,
        body: Vec<IrStatement>,
    },
    Repeat {
        /// The loop counter and the scalar index the body sees.
        counter: String,
        index: String,
        /// A constant count is already rounded and clamped; otherwise `count` is evaluated once before the loop and
        /// clamped on the GPU.
        constant_count: Option<f64>,
        count: IrExpression,
        body: Vec<IrStatement>,
    },
}

/// A script that passed every check, ready for the emitter.
#[derive(Clone, Debug)]
pub struct CheckedScript {
    pub kind: ScriptKind,
    pub parameters: Vec<ScriptParameter>,
    /// The generated name each parameter's value is bound to, by index.
    pub parameter_locals: Vec<String>,
    /// The input after `wrangle pixels in`.
    pub wrangle_input: String,
    /// Inputs the script reads (including the wrangled one), in port order.
    pub inputs: Vec<String>,
    /// Fields the script assigns, in field order.
    pub writes: Vec<String>,
    /// Top-level lets, then the wrangle body.
    pub prelude: Vec<IrStatement>,
    pub body: Vec<IrStatement>,
    /// Whether any call draws from the per-texel random stream.
    pub uses_random: bool,
}
