// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Resolve names, check types and fold constants. The result is everything the WGSL emitter needs; nothing about the
//! source syntax survives.

use super::bounds::{
    Interval,
    interval_of,
};
use super::builtins::{
    ArgumentInfo,
    BuiltinShape,
    builtin,
    builtins,
    fold_call,
    resolve_call,
};
use super::constants::{
    CONSTANTS,
    DOMAIN_PIXELS,
    POWER_OPERATOR,
    ScriptKind,
    ScriptType,
    is_comparison,
    limit,
};
use super::errors::{
    ScriptError,
    ScriptResult,
    SourcePosition,
};
use super::ir::{
    CheckedScript,
    IrExpression,
    IrStatement,
};
use super::lexer::Token;
use super::parameters::{
    ParameterDeclaration,
    ScriptParameter,
    create_script_parameter,
};
use super::scope::{
    Scope,
    ScopeRef,
    Symbol,
};
use super::suggestions::did_you_mean;
use super::syntax::{
    Expression,
    ExpressionNode,
    ScriptSyntax,
    Statement,
    StatementNode,
};
use super::targets::{
    ScriptField,
    ScriptInputKind,
    ScriptTarget,
    color_inputs,
    script_target,
    wrangle_inputs,
};
use super::types::{
    RGB_SWIZZLE,
    component_names,
    conversion_hint,
    describe_type,
};
use joy_engine::math::deterministic;
use joy_engine::node_graph::js;
use std::collections::{
    HashMap,
    HashSet,
};

/// Check a parsed script for a node kind.
pub fn check_script(syntax: &ScriptSyntax, kind: ScriptKind) -> ScriptResult<CheckedScript> {
    Checker::new(script_target(kind)).check(syntax)
}

struct Checker {
    target: &'static ScriptTarget,

    // What the script declares and touches.
    parameters: Vec<ScriptParameter>,
    parameter_locals: Vec<String>,
    inputs_read: HashSet<String>,
    writes: HashSet<String>,
    uses_random: bool,

    // Counters for unique generated names and random call sites.
    serial: u32,
    random_sites: u32,

    // The wrangle being checked, and how many times its current block runs per texel at most (the product of the
    // enclosing repeat counts).
    binding: Option<String>,
    iterations: f64,

    // The range of each named runtime value that has a known one (parameters, lets of them, loop indices), for sizing
    // repeats.
    ranges: HashMap<String, Interval>,
}

fn error<T>(message: impl Into<String>, position: SourcePosition) -> ScriptResult<T> {
    Err(ScriptError::new(message, position))
}

impl Checker {
    fn new(target: &'static ScriptTarget) -> Self {
        Checker {
            target,
            parameters: Vec::new(),
            parameter_locals: Vec::new(),
            inputs_read: HashSet::new(),
            writes: HashSet::new(),
            uses_random: false,
            serial: 0,
            random_sites: 0,
            binding: None,
            iterations: 1.0,
            ranges: HashMap::new(),
        }
    }

    fn check(mut self, syntax: &ScriptSyntax) -> ScriptResult<CheckedScript> {
        let builtins_scope = Scope::root();
        for (name, value) in CONSTANTS {
            Scope::define(
                &builtins_scope,
                name,
                Symbol::Constant {
                    ty: ScriptType::Scalar,
                    value: vec![value],
                },
            );
        }
        for input in &self.target.inputs {
            Scope::define(&builtins_scope, input.name, Symbol::Input(input));
        }
        let top = Scope::child(&builtins_scope);

        let mut prelude = Vec::new();
        let mut wrangle: Option<(String, Vec<IrStatement>)> = None;
        for statement in &syntax.statements {
            if wrangle.is_some() {
                let message = if matches!(statement.node, StatementNode::Wrangle { .. }) {
                    "Only one wrangle block is allowed; merge them into one."
                } else {
                    "The wrangle block must come last; declare params and lets before it."
                };
                return error(message, statement.token.position());
            }
            match &statement.node {
                StatementNode::Param {
                    name,
                    value,
                    metadata,
                } => self.param(statement, name, value, metadata, &top)?,
                StatementNode::Let {
                    name,
                    value,
                } => prelude.extend(self.let_statement(name, value, &top)?),
                StatementNode::Wrangle {
                    domain,
                    source,
                    binding,
                    body,
                } => {
                    wrangle = Some(self.wrangle(domain, source, binding, body, &top)?);
                }
                StatementNode::Assign {
                    binding,
                    field,
                    ..
                } => {
                    return error(
                        format!(
                            "{}.{} = … belongs inside the wrangle block, where {} is the binding.",
                            binding.text, field.text, binding.text
                        ),
                        statement.token.position(),
                    );
                }
                StatementNode::If {
                    ..
                }
                | StatementNode::Repeat {
                    ..
                } => {
                    return error(
                        format!(
                            "{} blocks belong inside the wrangle block, where the binding's fields can change.",
                            statement.node.kind()
                        ),
                        statement.token.position(),
                    );
                }
                StatementNode::Expression(expression) => return Err(self.unused(expression, &top)),
            }
        }
        let Some((wrangle_input, body)) = wrangle else {
            return error(
                format!(
                    "A {} needs a wrangle block, like: wrangle pixels in {} as p {{ … }}",
                    self.target.title.to_lowercase(),
                    wrangle_inputs(self.target)[0].name
                ),
                syntax.end.position(),
            );
        };

        let inputs = self
            .target
            .inputs
            .iter()
            .map(|input| input.name.to_owned())
            .filter(|name| self.inputs_read.contains(name))
            .collect();
        let writes = self
            .target
            .fields
            .iter()
            .map(|field| field.name.to_owned())
            .filter(|name| self.writes.contains(name))
            .collect();
        Ok(CheckedScript {
            kind: self.target.kind,
            parameters: self.parameters,
            parameter_locals: self.parameter_locals,
            wrangle_input,
            inputs,
            writes,
            prelude,
            body,
            uses_random: self.uses_random,
        })
    }

    fn param(
        &mut self,
        statement: &Statement,
        name: &Token,
        value: &Expression,
        metadata: &[(String, super::syntax::MetaEntry)],
        scope: &ScopeRef,
    ) -> ScriptResult<()> {
        if self.parameters.len() >= limit::PARAMETERS {
            return error(
                format!("A script can declare at most {} parameters.", limit::PARAMETERS),
                statement.token.position(),
            );
        }
        if self.parameters.iter().any(|parameter| parameter.name == name.text) {
            return error(format!("Duplicate parameter '{}'.", name.text), name.position());
        }
        self.check_declarable(name)?;

        let checked = self.expression(value, scope)?;
        let IrExpression::Constant {
            ty,
            value: default,
        } = checked
        else {
            return error(
                "Parameter defaults must be constants, like 0.5, vector(0, 1, 0) or rgba(0.9, 0.4, 0.2, 1).",
                value.start,
            );
        };
        let mut bounds: Vec<(String, f64)> = Vec::new();
        for (key, entry) in metadata {
            let bound = self.expression(&entry.value, scope)?;
            match bound {
                IrExpression::Constant {
                    ty: ScriptType::Scalar,
                    value,
                } => bounds.push((key.clone(), value[0])),
                _ => return error(format!("meta {key} must be a constant number."), entry.value.start),
            }
        }

        let declaration = ParameterDeclaration {
            name: &name.text,
            ty,
            value: &default,
            metadata: &bounds,
        };
        let parameter = match create_script_parameter(&declaration) {
            Ok(parameter) => parameter,
            Err(problem) => {
                let at = problem
                    .key
                    .and_then(|key| metadata.iter().find(|(k, _)| k == key))
                    .map(|(_, entry)| entry.key.position())
                    .unwrap_or_else(|| name.position());
                return error(problem.message, at);
            }
        };
        let local = self.local_name(&name.text);
        self.ranges.insert(
            local.clone(),
            Interval {
                low: parameter.min[0],
                high: parameter.max[0],
            },
        );
        self.parameters.push(parameter);
        self.parameter_locals.push(local.clone());
        Scope::define(
            scope,
            &name.text,
            Symbol::Value {
                ty,
                local,
            },
        );
        Ok(())
    }

    /// A let of constants stays a constant (so it can size a repeat); any other let becomes a fresh immutable value.
    /// Either way the name is bound after its value is checked, so `let x = x + 1` reads the outer x.
    fn let_statement(&mut self, name: &Token, value: &Expression, scope: &ScopeRef) -> ScriptResult<Vec<IrStatement>> {
        self.check_declarable(name)?;
        let value = self.expression(value, scope)?;
        if let IrExpression::Constant {
            ty,
            value,
        } = &value
        {
            Scope::define(
                scope,
                &name.text,
                Symbol::Constant {
                    ty: *ty,
                    value: value.clone(),
                },
            );
            return Ok(Vec::new());
        }
        let local = self.local_name(&name.text);
        self.ranges.insert(local.clone(), interval_of(&value, &self.ranges));
        Scope::define(
            scope,
            &name.text,
            Symbol::Value {
                ty: value.ty(),
                local: local.clone(),
            },
        );
        Ok(vec![IrStatement::Let {
            name: local,
            value,
        }])
    }

    /// Names may shadow inputs and constants, as lets shadow in FORM (input slots like `sample(a, …)` and `in a` always
    /// name the input itself). The binding can't be shadowed, or its fields would become unreachable.
    fn check_declarable(&self, token: &Token) -> ScriptResult<()> {
        if self.binding.as_deref() == Some(token.text.as_str()) {
            return error(format!("'{}' is the wrangle binding; pick another name.", token.text), token.position());
        }
        Ok(())
    }

    fn local_name(&mut self, name: &str) -> String {
        let local = format!("s{}_{name}", self.serial);
        self.serial += 1;
        local
    }

    /// The wrangled input's name and the checked body.
    fn wrangle(
        &mut self,
        domain: &Token,
        source: &Expression,
        binding: &Token,
        body: &[Statement],
        scope: &ScopeRef,
    ) -> ScriptResult<(String, Vec<IrStatement>)> {
        if domain.text != DOMAIN_PIXELS {
            return error(
                format!(
                    "Unknown wrangle domain '{}'; Material Lab scripts wrangle pixels.{}",
                    domain.text,
                    did_you_mean(&domain.text, [DOMAIN_PIXELS])
                ),
                domain.position(),
            );
        }
        let choices = wrangle_inputs(self.target);
        let source_name = match &source.node {
            ExpressionNode::Variable(name) if choices.iter().any(|input| input.name == name) => name.clone(),
            _ => {
                let message = if self.target.kind == ScriptKind::Material {
                    "A material script wrangles its material: wrangle pixels in material as p.".to_owned()
                } else {
                    let names: Vec<&str> = choices.iter().map(|input| input.name).collect();
                    format!("wrangle pixels in … takes one of this node's inputs: {}.", list_names(&names, "or"))
                };
                return error(message, source.start);
            }
        };
        self.inputs_read.insert(source_name.clone());

        let inner = Scope::child(scope);
        Scope::define(&inner, &binding.text, Symbol::Binding);
        self.binding = Some(binding.text.clone());
        let body = self.block(body, &inner)?;
        self.binding = None;
        Ok((source_name, body))
    }

    fn block(&mut self, statements: &[Statement], scope: &ScopeRef) -> ScriptResult<Vec<IrStatement>> {
        let mut checked = Vec::new();
        for statement in statements {
            match &statement.node {
                StatementNode::Param {
                    ..
                } => {
                    return error(
                        "Parameters must be declared at the top level, outside wrangle, if and repeat blocks.",
                        statement.token.position(),
                    );
                }
                StatementNode::Wrangle {
                    ..
                } => {
                    return error("Only one wrangle block is allowed, at the top level.", statement.token.position());
                }
                StatementNode::Let {
                    name,
                    value,
                } => checked.extend(self.let_statement(name, value, scope)?),
                StatementNode::Assign {
                    binding,
                    field,
                    value,
                } => {
                    checked.push(self.assign(statement, binding, field, value, scope)?);
                }
                StatementNode::If {
                    condition,
                    body,
                } => {
                    let checked_condition = self.expression(condition, scope)?;
                    if checked_condition.ty() != ScriptType::Scalar {
                        let ty = checked_condition.ty();
                        return error(
                            format!(
                                "if needs a scalar condition (nonzero is true); received {}.{}",
                                describe_type(ty),
                                conversion_hint(ty, ScriptType::Scalar)
                            ),
                            condition.start,
                        );
                    }
                    let body = self.block(body, &Scope::child(scope))?;

                    // A constant condition keeps or drops its block here. The block's names were scoped while checking,
                    // so keeping it inline is safe.
                    if let IrExpression::Constant {
                        value,
                        ..
                    } = &checked_condition
                    {
                        if value[0] != 0.0 {
                            checked.extend(body);
                        }
                        continue;
                    }
                    checked.push(IrStatement::If {
                        condition: checked_condition,
                        body,
                    });
                }
                StatementNode::Repeat {
                    count,
                    name,
                    body,
                } => {
                    checked.push(self.repeat(statement, count, name, body, scope)?);
                }
                StatementNode::Expression(expression) => return Err(self.unused(expression, scope)),
            }
        }
        Ok(checked)
    }

    fn assign(
        &mut self,
        statement: &Statement,
        binding: &Token,
        field: &Token,
        value: &Expression,
        scope: &ScopeRef,
    ) -> ScriptResult<IrStatement> {
        if !matches!(Scope::lookup(scope, &binding.text), Some(Symbol::Binding)) {
            let hint = match &self.binding {
                Some(binding) => format!(" The binding here is '{binding}'."),
                None => String::new(),
            };
            return error(format!("Unknown wrangle binding '{}'.{hint}", binding.text), statement.token.position());
        }
        let target_field = self.field(&binding.text, &field.text, field)?;
        if !target_field.writable {
            return error(format!("{}.{} is read-only.", binding.text, target_field.name), field.position());
        }
        let checked = self.expression(value, scope)?;
        if checked.ty() != target_field.ty {
            return error(
                format!(
                    "{}.{} is {}, but this is {}.{}",
                    binding.text,
                    target_field.name,
                    describe_type(target_field.ty),
                    describe_type(checked.ty()),
                    conversion_hint(checked.ty(), target_field.ty)
                ),
                value.start,
            );
        }
        self.writes.insert(target_field.name.to_owned());
        Ok(IrStatement::Assign {
            field: target_field.name.to_owned(),
            value: checked,
        })
    }

    fn repeat(
        &mut self,
        statement: &Statement,
        count: &Expression,
        name: &Token,
        body: &[Statement],
        scope: &ScopeRef,
    ) -> ScriptResult<IrStatement> {
        let checked_count = self.expression(count, scope)?;
        if checked_count.ty() != ScriptType::Scalar {
            return error(
                format!("repeat needs a scalar count; received {}.", describe_type(checked_count.ty())),
                count.start,
            );
        }
        // A computed count costs its largest possible value, when its inputs' ranges bound it, or the most a repeat can
        // run.
        let constant_count = checked_count.constant().map(|value| clamp_count(value[0]));
        let range = interval_of(&checked_count, &self.ranges);
        let worst =
            constant_count.unwrap_or(if range.high.is_finite() { clamp_count(range.high) } else { limit::REPEAT_MAX });
        if self.iterations * worst > limit::ITERATIONS_PER_TEXEL {
            return error(
                format!(
                    "Nested repeats could run {} times per texel; keep the total at most {}.",
                    js::locale_integer(self.iterations * worst),
                    js::locale_integer(limit::ITERATIONS_PER_TEXEL)
                ),
                statement.token.position(),
            );
        }
        self.check_declarable(name)?;

        let id = self.serial;
        self.serial += 1;
        let index = format!("s{id}_{}", name.text);
        let inner = Scope::child(scope);
        Scope::define(
            &inner,
            &name.text,
            Symbol::Value {
                ty: ScriptType::Scalar,
                local: index.clone(),
            },
        );
        self.ranges.insert(
            index.clone(),
            Interval {
                low: 0.0,
                high: worst - 1.0,
            },
        );

        let outer = self.iterations;
        self.iterations = outer * worst;
        let body = self.block(body, &inner)?;
        self.iterations = outer;
        Ok(IrStatement::Repeat {
            counter: format!("r{id}"),
            index,
            constant_count,
            count: checked_count,
            body,
        })
    }

    /// Check an expression statement for errors, then explain that it does nothing.
    fn unused(&mut self, expression: &Expression, scope: &ScopeRef) -> ScriptError {
        if let Err(problem) = self.expression(expression, scope) {
            return problem;
        }
        ScriptError::new(
            "This value isn't used. Assign it to a field (like p.value = …) or name it with let.",
            expression.start,
        )
    }

    fn expression(&mut self, expression: &Expression, scope: &ScopeRef) -> ScriptResult<IrExpression> {
        match &expression.node {
            ExpressionNode::Number(value) => constant(ScriptType::Scalar, vec![*value], expression.token.position()),
            ExpressionNode::Variable(name) => self.variable(expression, name, scope),
            ExpressionNode::Component {
                object,
                name,
            } => self.component(expression, object, name, scope),
            ExpressionNode::Unary {
                operator,
                operand,
            } => {
                let operand = self.expression(operand, scope)?;
                if operator == "+" {
                    return Ok(operand);
                }
                if let IrExpression::Constant {
                    ty,
                    value,
                } = &operand
                {
                    return constant(*ty, value.iter().map(|v| -v).collect(), expression.token.position());
                }
                Ok(IrExpression::Unary {
                    ty: operand.ty(),
                    operand: Box::new(operand),
                })
            }
            ExpressionNode::Binary {
                operator,
                left,
                right,
            } => self.binary(expression, operator, left, right, scope),
            ExpressionNode::Call {
                name,
                args,
            } => self.call(expression, name, args, scope),
        }
    }

    fn variable(&mut self, expression: &Expression, name: &str, scope: &ScopeRef) -> ScriptResult<IrExpression> {
        let Some(symbol) = Scope::lookup(scope, name) else {
            return error(self.unknown_variable(name, scope), expression.token.position());
        };
        match symbol {
            Symbol::Value {
                ty,
                local,
            } => Ok(IrExpression::Local {
                ty,
                name: local,
            }),
            Symbol::Constant {
                ty,
                value,
            } => Ok(IrExpression::Constant {
                ty,
                value,
            }),
            Symbol::Input(input) => {
                if input.kind == ScriptInputKind::Material {
                    return error(
                        format!(
                            "'{name}' is the wrangled material; read its channels through the binding, like p.roughness."
                        ),
                        expression.token.position(),
                    );
                }
                self.inputs_read.insert(name.to_owned());
                Ok(IrExpression::Input {
                    ty: ScriptType::Rgba,
                    input: name.to_owned(),
                })
            }
            Symbol::Binding => {
                let example = self.target.fields.iter().find(|field| field.writable).map_or("", |field| field.name);
                error(
                    format!("'{name}' is the wrangle binding; read one of its fields, like {name}.{example}."),
                    expression.token.position(),
                )
            }
        }
    }

    fn unknown_variable(&self, name: &str, scope: &ScopeRef) -> String {
        if let Some(builtin) = builtin(name) {
            return format!("'{name}' is a function; call it like {}.", builtin.signatures[0]);
        }
        if name == "true" || name == "false" {
            return "Use 1 and 0 for true and false; if treats any nonzero value as true.".to_owned();
        }
        if let Some(binding) = &self.binding
            && self.target.fields.iter().any(|field| field.name == name)
        {
            return format!("Unknown variable '{name}'. Did you mean '{binding}.{name}'?");
        }
        let visible = Scope::visible_names(scope);
        format!("Unknown variable '{name}'.{}", did_you_mean(name, visible.iter().map(String::as_str)))
    }

    fn field(&self, binding: &str, name: &str, token: &Token) -> ScriptResult<&'static ScriptField> {
        match self.target.fields.iter().find(|candidate| candidate.name == name) {
            Some(field) => Ok(field),
            None => {
                let names: Vec<&str> = self.target.fields.iter().map(|candidate| candidate.name).collect();
                error(
                    format!(
                        "{binding} has no field '{name}'.{} Its fields are {}.",
                        did_you_mean(name, names.iter().copied()),
                        list_names(&names, "and")
                    ),
                    token.position(),
                )
            }
        }
    }

    fn component(
        &mut self,
        expression: &Expression,
        object: &Expression,
        name: &str,
        scope: &ScopeRef,
    ) -> ScriptResult<IrExpression> {
        if let ExpressionNode::Variable(object_name) = &object.node
            && matches!(Scope::lookup(scope, object_name), Some(Symbol::Binding))
        {
            let field = self.field(object_name, name, &expression.token)?;
            return Ok(IrExpression::Field {
                ty: field.ty,
                field: field.name.to_owned(),
            });
        }

        let value = self.expression(object, scope)?;
        let position = expression.token.position();
        let ty = value.ty();
        if ty == ScriptType::Scalar {
            return error(format!("A scalar has no components; .{name} needs a vector or a color."), position);
        }
        if ty == ScriptType::Rgba && name == RGB_SWIZZLE {
            if let IrExpression::Constant {
                value,
                ..
            } = &value
            {
                return constant(ScriptType::Vector, value[..3].to_vec(), position);
            }
            return Ok(IrExpression::Component {
                ty: ScriptType::Vector,
                object: Box::new(value),
                component: name.to_owned(),
            });
        }
        let names = component_names(ty);
        let Some(index) = names.iter().position(|candidate| *candidate == name) else {
            let message = if ty == ScriptType::Vector {
                format!("Vectors have components x, y and z; found .{name}.")
            } else {
                format!("Colors have channels r, g, b and a (and .rgb); found .{name}.")
            };
            let mut candidates: Vec<&str> = names.to_vec();
            if ty == ScriptType::Rgba {
                candidates.push(RGB_SWIZZLE);
            }
            return error(format!("{message}{}", did_you_mean(name, candidates)), position);
        };
        if let IrExpression::Constant {
            value,
            ..
        } = &value
        {
            return constant(ScriptType::Scalar, vec![value[index]], position);
        }
        Ok(IrExpression::Component {
            ty: ScriptType::Scalar,
            object: Box::new(value),
            component: name.to_owned(),
        })
    }

    fn binary(
        &mut self,
        expression: &Expression,
        operator: &str,
        left: &Expression,
        right: &Expression,
        scope: &ScopeRef,
    ) -> ScriptResult<IrExpression> {
        let left = self.expression(left, scope)?;
        let right = self.expression(right, scope)?;
        let position = expression.token.position();

        if is_comparison(operator) {
            if left.ty() != ScriptType::Scalar || right.ty() != ScriptType::Scalar {
                return error("Comparisons work on scalars; compare components such as v.x or c.r.", position);
            }
            if let (Some(a), Some(b)) = (left.constant(), right.constant()) {
                return constant(ScriptType::Scalar, vec![compare(operator, a[0], b[0])], position);
            }
            return Ok(IrExpression::Compare {
                ty: ScriptType::Scalar,
                operator: operator.to_owned(),
                left: Box::new(left),
                right: Box::new(right),
            });
        }

        let Some(ty) = arithmetic_type(left.ty(), right.ty()) else {
            return error(
                format!(
                    "'{operator}' can't combine {} and {}. Convert one with rgba(v, alpha) or c.rgb.",
                    describe_type(left.ty()),
                    describe_type(right.ty())
                ),
                position,
            );
        };
        if let (Some(a), Some(b)) = (left.constant(), right.constant()) {
            let count = a.len().max(b.len());
            let values = (0..count).map(|i| arithmetic(operator, pick(a, i), pick(b, i))).collect();
            return constant(ty, values, position);
        }
        Ok(IrExpression::Binary {
            ty,
            operator: operator.to_owned(),
            left: Box::new(left),
            right: Box::new(right),
        })
    }

    fn call(
        &mut self,
        expression: &Expression,
        name: &str,
        args: &[Expression],
        scope: &ScopeRef,
    ) -> ScriptResult<IrExpression> {
        let position = expression.token.position();
        let Some(function) = builtin(name) else {
            let message = if Scope::lookup(scope, name).is_some() {
                format!("'{name}' is a value, not a function.")
            } else {
                format!("Unknown function '{name}'.{}", did_you_mean(name, builtins().iter().map(|b| b.name)))
            };
            return error(message, position);
        };
        if function.shape == BuiltinShape::Sample {
            return self.sample(expression, args, scope);
        }

        let mut checked = Vec::with_capacity(args.len());
        for arg in args {
            checked.push(self.expression(arg, scope)?);
        }
        let infos: Vec<ArgumentInfo> = checked
            .iter()
            .map(|arg| ArgumentInfo {
                ty: arg.ty(),
                constant: arg.constant().map(<[f64]>::to_vec),
            })
            .collect();
        let resolved = match resolve_call(function, &infos) {
            Ok(resolved) => resolved,
            Err(problem) => {
                let at = problem.argument.map_or(position, |index| args[index].start);
                return error(problem.message, at);
            }
        };
        if let Some(invalid) = function.validate.and_then(|validate| validate(&infos)) {
            return error(invalid, position);
        }

        if infos.iter().all(|info| info.constant.is_some()) {
            let constants: Vec<Vec<f64>> = infos.iter().map(|info| info.constant.clone().unwrap_or_default()).collect();
            if let Some(folded) = fold_call(function, &constants) {
                return constant(resolved.ty, folded, position);
            }
        }
        let mut site = 0;
        if function.random {
            self.uses_random = true;
            site = self.random_sites;
            self.random_sites += 1;
        }
        Ok(IrExpression::Call {
            ty: resolved.ty,
            name: function.name.to_owned(),
            overload: resolved.overload,
            args: checked,
            site,
        })
    }

    fn sample(&mut self, expression: &Expression, args: &[Expression], scope: &ScopeRef) -> ScriptResult<IrExpression> {
        if args.len() != 2 {
            return error(
                format!("sample expects 2 arguments: sample(input, uv); received {}.", args.len()),
                expression.token.position(),
            );
        }
        let (source, position) = (&args[0], &args[1]);
        let inputs: Vec<&str> = color_inputs(self.target).iter().map(|input| input.name).collect();
        let source_name = match &source.node {
            ExpressionNode::Variable(name) if inputs.contains(&name.as_str()) => name.clone(),
            _ => {
                let material = matches!(&source.node, ExpressionNode::Variable(name)
                    if name == wrangle_inputs(self.target)[0].name && self.target.kind == ScriptKind::Material);
                let hint = if material { " Material channels are read through the binding." } else { "" };
                return error(
                    format!("sample reads one of this node's color inputs: {}.{hint}", list_names(&inputs, "or")),
                    source.start,
                );
            }
        };
        let uv = self.expression(position, scope)?;
        if uv.ty() != ScriptType::Vector {
            return error(
                format!(
                    "sample's uv must be a vector, like p.uv + vector(0.01, 0, 0); received {}.",
                    describe_type(uv.ty())
                ),
                position.start,
            );
        }
        self.inputs_read.insert(source_name.clone());
        Ok(IrExpression::Sample {
            ty: ScriptType::Rgba,
            input: source_name,
            position: Box::new(uv),
        })
    }
}

/// A folded constant, which must be finite as an f32 (FORM's rule, and WGSL rejects constants that overflow).
fn constant(ty: ScriptType, value: Vec<f64>, position: SourcePosition) -> ScriptResult<IrExpression> {
    if !value.iter().all(|component| js::fround(*component).is_finite()) {
        return error("Expression must produce a finite number.", position);
    }
    Ok(IrExpression::Constant {
        ty,
        value,
    })
}

/// Scalars broadcast; vectors and colors combine only with their own kind.
fn arithmetic_type(left: ScriptType, right: ScriptType) -> Option<ScriptType> {
    if left == ScriptType::Scalar {
        return Some(right);
    }
    if right == ScriptType::Scalar || right == left {
        return Some(left);
    }
    None
}

fn arithmetic(operator: &str, a: f64, b: f64) -> f64 {
    match operator {
        "+" => a + b,
        "-" => a - b,
        "*" => a * b,
        "/" => a / b,
        "%" => a % b,
        POWER_OPERATOR => {
            if b.is_infinite() && a.abs() == 1.0 {
                f64::NAN
            } else {
                deterministic::powf(a, b)
            }
        }
        _ => unreachable!("unhandled operator '{operator}'"),
    }
}

fn compare(operator: &str, a: f64, b: f64) -> f64 {
    let result = match operator {
        "==" => a == b,
        "!=" => a != b,
        "<" => a < b,
        ">" => a > b,
        "<=" => a <= b,
        _ => a >= b,
    };
    if result { 1.0 } else { 0.0 }
}

fn pick(values: &[f64], index: usize) -> f64 {
    if values.len() == 1 { values[0] } else { values[index] }
}

/// Repeat counts round like FORM's round() and stay in the GPU-friendly range.
fn clamp_count(count: f64) -> f64 {
    js::max(limit::REPEAT_MIN, js::min(limit::REPEAT_MAX, js::round(count)))
}

/// "a, b, c or d" (or "… and d").
pub fn list_names(names: &[&str], conjunction: &str) -> String {
    if names.len() <= 1 {
        return names.join("");
    }
    format!("{} {conjunction} {}", names[..names.len() - 1].join(", "), names[names.len() - 1])
}
