// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Parse a pixel script into statements. Syntax only: names and types are the checker's business.

use super::constants::{
    META_KEYS,
    POWER_OPERATOR,
    UNARY_PRECEDENCE,
    keyword,
    limit,
    operator_precedence,
};
use super::errors::{
    ScriptError,
    ScriptResult,
};
use super::lexer::{
    Token,
    TokenKind,
    describe_token,
    tokenize,
};
use super::suggestions::did_you_mean;
use super::syntax::{
    Expression,
    ExpressionNode,
    MetaEntry,
    ScriptSyntax,
    Statement,
    StatementNode,
};

/// Words from other languages that start a statement FORM doesn't have, with what to write instead. Only used when the
/// word is followed by something that can't continue an expression, so a variable that happens to be called `const`
/// still works.
fn foreign_statement(word: &str) -> Option<&'static str> {
    Some(match word {
        "else" => "FORM has no 'else'. Follow the if with a second if that tests the opposite condition.",
        "elif" => "FORM has no 'elif'. Write another if with its own condition.",
        "for" => "Loops are written 'repeat count as i { … }'.",
        "while" => "Loops are written 'repeat count as i { … }' with a fixed count.",
        "var" => "Name a value with 'let name = …'. Only fields (like p.value) change after they're set.",
        "const" => "Name a value with 'let name = …'.",
        "return" => "Scripts don't return values; assign the binding's fields instead, like p.color = …",
        _ => return None,
    })
}

fn is_keyword(text: &str) -> bool {
    keyword::ALL.contains(&text)
}

/// Parse a pixel script. Every node keeps its source position.
pub fn parse_script(source: &str) -> ScriptResult<ScriptSyntax> {
    let mut parser = Parser {
        tokens: tokenize(source)?,
        cursor: 0,
        block_depth: 0,
        expression_depth: 0,
    };
    let statements = parser.block(None)?;
    Ok(ScriptSyntax {
        statements,
        end: parser.current().clone(),
    })
}

struct Parser {
    tokens: Vec<Token>,
    cursor: usize,
    block_depth: usize,
    expression_depth: usize,
}

impl Parser {
    fn current(&self) -> &Token {
        &self.tokens[self.cursor]
    }

    fn peek(&self, offset: usize) -> Option<&Token> {
        self.tokens.get(self.cursor + offset)
    }

    fn is_symbol(token: Option<&Token>, text: &str) -> bool {
        token.is_some_and(|token| token.kind == TokenKind::Symbol && token.text == text)
    }

    /// Consume the current token when it is the symbol or keyword `text`.
    fn take(&mut self, text: &str) -> bool {
        let token = self.current();
        if token.kind == TokenKind::End || token.text != text {
            return false;
        }
        self.cursor += 1;
        true
    }

    fn expect(&mut self, text: &str) -> ScriptResult<Token> {
        let token = self.current().clone();
        if !self.take(text) {
            return Err(ScriptError::new(
                format!("Expected '{text}', found {}.", describe_token(&token)),
                token.position(),
            ));
        }
        Ok(token)
    }

    fn name(&mut self) -> ScriptResult<Token> {
        let token = self.current().clone();
        if token.kind != TokenKind::Name {
            return Err(ScriptError::new(
                format!("Expected a name, found {}.", describe_token(&token)),
                token.position(),
            ));
        }
        if is_keyword(&token.text) {
            return Err(ScriptError::new(
                format!("'{}' is a keyword; pick another name.", token.text),
                token.position(),
            ));
        }
        if token.text.len() > limit::NAME_CHARACTERS {
            return Err(ScriptError::new(
                format!("Names can be at most {} characters.", limit::NAME_CHARACTERS),
                token.position(),
            ));
        }
        self.cursor += 1;
        Ok(token)
    }

    /// Statements up to the closing brace of `open`, or to the end of the script for the top level.
    fn block(&mut self, open: Option<&Token>) -> ScriptResult<Vec<Statement>> {
        self.block_depth += 1;
        if self.block_depth > limit::BLOCK_DEPTH {
            return Err(ScriptError::new("Nesting limit exceeded.", self.current().position()));
        }
        let mut statements = Vec::new();
        while self.current().kind != TokenKind::End && !Self::is_symbol(Some(self.current()), "}") {
            if self.take(";") {
                continue;
            }
            statements.push(self.statement()?);
        }
        if let Some(open) = open {
            if self.current().kind == TokenKind::End {
                return Err(ScriptError::new("This '{' is never closed; add a matching '}'.", open.position()));
            }
            self.expect("}")?;
        } else if Self::is_symbol(Some(self.current()), "}") {
            return Err(ScriptError::new("Unexpected '}'.", self.current().position()));
        }
        self.block_depth -= 1;
        Ok(statements)
    }

    fn statement(&mut self) -> ScriptResult<Statement> {
        let token = self.current().clone();
        if token.kind == TokenKind::Name {
            match token.text.as_str() {
                keyword::PARAM => {
                    self.cursor += 1;
                    return self.param(token);
                }
                keyword::LET => {
                    self.cursor += 1;
                    let name = self.name()?;
                    self.expect("=")?;
                    let value = self.expression(0)?;
                    return Ok(Statement {
                        token,
                        node: StatementNode::Let {
                            name,
                            value,
                        },
                    });
                }
                keyword::IF => {
                    self.cursor += 1;
                    let condition = self.expression(0)?;
                    let open = self.expect("{")?;
                    let body = self.block(Some(&open))?;
                    return Ok(Statement {
                        token,
                        node: StatementNode::If {
                            condition,
                            body,
                        },
                    });
                }
                keyword::REPEAT => {
                    self.cursor += 1;
                    let count = self.expression(0)?;
                    self.expect(keyword::AS)?;
                    let name = self.name()?;
                    let open = self.expect("{")?;
                    let body = self.block(Some(&open))?;
                    return Ok(Statement {
                        token,
                        node: StatementNode::Repeat {
                            count,
                            name,
                            body,
                        },
                    });
                }
                keyword::WRANGLE => {
                    self.cursor += 1;
                    let domain = self.name()?;
                    self.expect(keyword::IN)?;
                    let source = self.expression(0)?;
                    self.expect(keyword::AS)?;
                    let binding = self.name()?;
                    let open = self.expect("{")?;
                    let body = self.block(Some(&open))?;
                    return Ok(Statement {
                        token,
                        node: StatementNode::Wrangle {
                            domain,
                            source,
                            binding,
                            body,
                        },
                    });
                }
                _ => {}
            }
        }

        // `binding.field = value`, recognized the way FORM does: by the shape of the next four tokens.
        if Self::is_symbol(self.peek(1), ".") && Self::is_symbol(self.peek(3), "=") {
            let binding = self.name()?;
            self.expect(".")?;
            let field = self.name()?;
            self.expect("=")?;
            let value = self.expression(0)?;
            return Ok(Statement {
                token: binding.clone(),
                node: StatementNode::Assign {
                    binding,
                    field,
                    value,
                },
            });
        }

        let foreign = if token.kind == TokenKind::Name { foreign_statement(&token.text) } else { None };
        let next = self.peek(1);
        if let Some(message) = foreign
            && !Self::is_symbol(next, "=")
            && !Self::is_symbol(next, ".")
            && !Self::is_symbol(next, "(")
        {
            return Err(ScriptError::new(message, token.position()));
        }

        let expression = self.expression(0)?;
        if Self::is_symbol(Some(self.current()), "=") {
            return Err(ScriptError::new(assignment_problem(&expression), expression.start));
        }
        Ok(Statement {
            token,
            node: StatementNode::Expression(expression),
        })
    }

    fn param(&mut self, token: Token) -> ScriptResult<Statement> {
        let name = self.name()?;
        self.expect("=")?;
        let value = self.expression(0)?;
        if Self::is_symbol(Some(self.current()), ",") {
            return Err(ScriptError::new(
                "Write parameter bounds as meta(min=…, max=…, step=…) after the default.",
                self.current().position(),
            ));
        }

        let mut metadata: Vec<(String, MetaEntry)> = Vec::new();
        if self.take(keyword::META) {
            self.expect("(")?;
            if !self.take(")") {
                loop {
                    let key = self.current().clone();
                    if key.kind != TokenKind::Name || !META_KEYS.contains(&key.text.as_str()) {
                        let hint = if key.kind == TokenKind::Name {
                            did_you_mean(&key.text, META_KEYS)
                        } else {
                            String::new()
                        };
                        return Err(ScriptError::new(
                            format!(
                                "Unknown parameter metadata {}; use min, max and step.{hint}",
                                describe_token(&key)
                            ),
                            key.position(),
                        ));
                    }
                    if metadata.iter().any(|(existing, _)| *existing == key.text) {
                        return Err(ScriptError::new(format!("Duplicate metadata '{}'.", key.text), key.position()));
                    }
                    self.cursor += 1;
                    self.expect("=")?;
                    let value = self.expression(0)?;
                    metadata.push((
                        key.text.clone(),
                        MetaEntry {
                            key,
                            value,
                        },
                    ));
                    if !self.take(",") {
                        break;
                    }
                }
                self.expect(")")?;
            }
        }
        Ok(Statement {
            token,
            node: StatementNode::Param {
                name,
                value,
                metadata,
            },
        })
    }

    /// Precedence climbing over FORM's operator table: unary +/- parse their operand above `*`, `^` is
    /// right-associative, everything else is left.
    fn expression(&mut self, minimum: u32) -> ScriptResult<Expression> {
        self.expression_depth += 1;
        if self.expression_depth > limit::EXPRESSION_DEPTH {
            return Err(ScriptError::new("Expression nesting limit exceeded.", self.current().position()));
        }
        let mut left = self.primary()?;
        while Self::is_symbol(Some(self.current()), ".") {
            self.cursor += 1;
            let name = self.name()?;
            let start = left.start;
            left = Expression {
                start,
                node: ExpressionNode::Component {
                    object: Box::new(left),
                    name: name.text.clone(),
                },
                token: name,
            };
        }

        loop {
            let operator = self.current().clone();
            let precedence =
                if operator.kind == TokenKind::Symbol { operator_precedence(&operator.text) } else { None };
            let Some(precedence) = precedence.filter(|p| *p >= minimum) else { break };
            self.cursor += 1;
            let right = self.expression(if operator.text == POWER_OPERATOR { precedence } else { precedence + 1 })?;
            let start = left.start;
            left = Expression {
                start,
                node: ExpressionNode::Binary {
                    operator: operator.text.clone(),
                    left: Box::new(left),
                    right: Box::new(right),
                },
                token: operator,
            };
        }
        self.expression_depth -= 1;
        Ok(left)
    }

    fn primary(&mut self) -> ScriptResult<Expression> {
        let token = self.current().clone();
        if token.kind == TokenKind::Text {
            return Err(ScriptError::new(
                "Quoted text isn't part of pixel scripts; they work with numbers, vectors and colors.",
                token.position(),
            ));
        }
        if Self::is_symbol(Some(&token), "-") || Self::is_symbol(Some(&token), "+") {
            self.cursor += 1;
            let operand = self.expression(UNARY_PRECEDENCE)?;
            return Ok(Expression {
                start: token.position(),
                node: ExpressionNode::Unary {
                    operator: token.text.clone(),
                    operand: Box::new(operand),
                },
                token,
            });
        }
        if Self::is_symbol(Some(&token), "(") {
            self.cursor += 1;
            let inner = self.expression(0)?;
            self.expect(")")?;
            return Ok(inner);
        }
        if token.kind == TokenKind::Number {
            self.cursor += 1;
            let value: f64 = token.text.parse().unwrap_or(f64::NAN);
            return Ok(Expression {
                start: token.position(),
                node: ExpressionNode::Number(value),
                token,
            });
        }
        if token.kind == TokenKind::Name && !is_keyword(&token.text) {
            self.cursor += 1;
            if !self.take("(") {
                return Ok(Expression {
                    start: token.position(),
                    node: ExpressionNode::Variable(token.text.clone()),
                    token,
                });
            }
            let mut args = Vec::new();
            if !self.take(")") {
                loop {
                    args.push(self.expression(0)?);
                    if !self.take(",") {
                        break;
                    }
                }
                self.expect(")")?;
            }
            return Ok(Expression {
                start: token.position(),
                node: ExpressionNode::Call {
                    name: token.text.clone(),
                    args,
                },
                token,
            });
        }
        Err(ScriptError::new(format!("Expected an expression, found {}.", describe_token(&token)), token.position()))
    }
}

/// Why `expression = …` isn't an assignment the language allows.
fn assignment_problem(target: &Expression) -> String {
    match &target.node {
        ExpressionNode::Variable(name) => {
            format!(
                "'{name}' can't be reassigned. Make a new value with let {name} = …, or assign a field like p.value."
            )
        }
        ExpressionNode::Component {
            object,
            name,
        } if matches!(object.node, ExpressionNode::Component { .. }) => {
            format!(
                "Assign whole fields: .{name} can't be set on its own. Build the whole value instead, like p.color = rgba(…)."
            )
        }
        _ => "Only fields can be assigned, like p.value = …".to_owned(),
    }
}
