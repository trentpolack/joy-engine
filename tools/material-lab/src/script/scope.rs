// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Lexical scopes. As in FORM, `let` binds in the current scope (a later `let` of the same name replaces it there), and
//! blocks see, but don't change, their parent's names.

use super::constants::ScriptType;
use super::targets::ScriptInput;
use indexmap::{
    IndexMap,
    IndexSet,
};
use std::rc::Rc;

/// What a name can stand for.
#[derive(Clone, Debug)]
pub enum Symbol {
    /// A runtime value the generated code names (let, parameter, loop index).
    Value { ty: ScriptType, local: String },
    /// A compile-time constant (pi, or a let of constants).
    Constant { ty: ScriptType, value: Vec<f64> },
    /// One of the node's inputs.
    Input(&'static ScriptInput),
    /// The wrangle binding (`p` in `wrangle pixels in a as p`).
    Binding,
}

/// One scope; children borrow their parent through an `Rc`.
#[derive(Debug, Default)]
pub struct Scope {
    parent: Option<Rc<std::cell::RefCell<Scope>>>,
    symbols: IndexMap<String, Symbol>,
}

pub type ScopeRef = Rc<std::cell::RefCell<Scope>>;

impl Scope {
    pub fn root() -> ScopeRef {
        Rc::new(std::cell::RefCell::new(Scope::default()))
    }

    pub fn child(parent: &ScopeRef) -> ScopeRef {
        Rc::new(std::cell::RefCell::new(Scope {
            parent: Some(parent.clone()),
            symbols: IndexMap::new(),
        }))
    }

    pub fn lookup(scope: &ScopeRef, name: &str) -> Option<Symbol> {
        let scope = scope.borrow();
        if let Some(symbol) = scope.symbols.get(name) {
            return Some(symbol.clone());
        }
        scope.parent.as_ref().and_then(|parent| Scope::lookup(parent, name))
    }

    /// Bind `name` here; a name bound before keeps its place in the order.
    pub fn define(scope: &ScopeRef, name: &str, symbol: Symbol) {
        scope.borrow_mut().symbols.insert(name.to_owned(), symbol);
    }

    /// Every name visible from here, outermost first, for "did you mean" hints.
    pub fn visible_names(scope: &ScopeRef) -> IndexSet<String> {
        let scope = scope.borrow();
        let mut names = match &scope.parent {
            Some(parent) => Scope::visible_names(parent),
            None => IndexSet::new(),
        };
        for name in scope.symbols.keys() {
            names.insert(name.clone());
        }
        names
    }
}
