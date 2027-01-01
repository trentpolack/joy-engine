// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The parsed script. Every node keeps its source position: `token` is the token an error about the node points at (the
//! operator, the function name), `start` where the whole expression begins, for errors about its value.

use super::errors::SourcePosition;
use super::lexer::Token;

#[derive(Clone, Debug)]
pub struct Expression {
    pub token: Token,
    pub start: SourcePosition,
    pub node: ExpressionNode,
}

#[derive(Clone, Debug)]
pub enum ExpressionNode {
    Number(f64),
    Variable(String),
    Component { object: Box<Expression>, name: String },
    Unary { operator: String, operand: Box<Expression> },
    Binary { operator: String, left: Box<Expression>, right: Box<Expression> },
    Call { name: String, args: Vec<Expression> },
}

/// One `key = value` inside `meta(…)`.
#[derive(Clone, Debug)]
pub struct MetaEntry {
    pub key: Token,
    pub value: Expression,
}

/// A statement; `token` is its first token.
#[derive(Clone, Debug)]
pub struct Statement {
    pub token: Token,
    pub node: StatementNode,
}

#[derive(Clone, Debug)]
pub enum StatementNode {
    Param { name: Token, value: Expression, metadata: Vec<(String, MetaEntry)> },
    Let { name: Token, value: Expression },
    If { condition: Expression, body: Vec<Statement> },
    Repeat { count: Expression, name: Token, body: Vec<Statement> },
    Wrangle { domain: Token, source: Expression, binding: Token, body: Vec<Statement> },
    Assign { binding: Token, field: Token, value: Expression },
    Expression(Expression),
}

impl StatementNode {
    /// The statement's kind by name ("param", "if"…).
    pub fn kind(&self) -> &'static str {
        match self {
            StatementNode::Param {
                ..
            } => "param",
            StatementNode::Let {
                ..
            } => "let",
            StatementNode::If {
                ..
            } => "if",
            StatementNode::Repeat {
                ..
            } => "repeat",
            StatementNode::Wrangle {
                ..
            } => "wrangle",
            StatementNode::Assign {
                ..
            } => "assign",
            StatementNode::Expression(_) => "expression",
        }
    }
}

/// A parsed script: its top-level statements and the end-of-script token (where "missing" errors point).
#[derive(Clone, Debug)]
pub struct ScriptSyntax {
    pub statements: Vec<Statement>,
    pub end: Token,
}
