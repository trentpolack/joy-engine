// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Material Lab's FORM-flavored pixel scripts: lexer, parser, checker (types, scopes, constant folding, FORM-style
//! diagnostics with suggestions), WGSL emitter and the language catalog. No GPU: the nodes turn the WGSL into kernels.

pub mod bounds;
pub mod builtins;
pub mod checker;
pub mod constants;
pub mod defaults;
pub mod emitter;
pub mod errors;
pub mod ir;
pub mod kernel_interface;
pub mod language;
pub mod lexer;
pub mod parameters;
pub mod parser;
pub mod scope;
pub mod suggestions;
pub mod syntax;
pub mod targets;
pub mod types;

pub use constants::{
    ScriptKind,
    ScriptParameterKind,
};
pub use defaults::{
    DEFAULT_MATERIAL_SCRIPT,
    DEFAULT_PIXEL_SCRIPT,
};
pub use errors::ScriptError;
pub use kernel_interface::{
    SCRIPT_ENTRY,
    material_channel,
    script_kernel_layout,
};
pub use language::language_catalog;
pub use parameters::{
    ScriptParameter,
    ScriptValue,
    ScriptValues,
    parse_script_values,
    resolve_script_values,
    resolve_script_values_text,
    serialize_script_values,
};

use std::collections::VecDeque;
use std::sync::{
    Arc,
    Mutex,
};

/// A compiled script. The same `Arc` comes back for the same (kind, source) while it stays in the cache, so GPU
/// pipelines keyed by its WGSL are reused.
#[derive(Debug, PartialEq)]
pub struct CompiledPixelScript {
    pub kind: ScriptKind,
    /// The kernel source (without the common and noise libraries it calls).
    pub wgsl: String,
    pub entry: &'static str,
    /// Declared parameters, in declaration (and uniform) order.
    pub parameters: Vec<ScriptParameter>,
    /// Inputs the script reads, including the wrangled one, in port order.
    pub inputs: Vec<String>,
    /// Binding fields the script assigns, in field order.
    pub writes: Vec<String>,
}

// Compiled scripts (or their errors) by kind and source, least recently used first. Big enough for every script node in
// a document.
const CACHE_LIMIT: usize = 128;

type CacheEntry = (ScriptKind, String, Result<Arc<CompiledPixelScript>, ScriptError>);

static CACHE: Mutex<VecDeque<CacheEntry>> = Mutex::new(VecDeque::new());

/// Compile a script to a WGSL compute kernel, with a FORM-style error at a one-based position when it doesn't compile.
pub fn compile_pixel_script(source: &str, kind: ScriptKind) -> Result<Arc<CompiledPixelScript>, ScriptError> {
    let mut cache = CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let found = cache.iter().position(|(k, s, _)| *k == kind && s == source);
    let entry = match found {
        Some(index) => cache.remove(index).expect("cached entry"),
        None => (kind, source.to_owned(), compile_uncached(source, kind)),
    };
    let result = entry.2.clone();
    cache.push_back(entry);
    if cache.len() > CACHE_LIMIT {
        cache.pop_front();
    }
    result
}

/// Check a script without generating code or touching the cache (the editor calls this on every edit). Returns the
/// declared parameters.
pub fn check_pixel_script(source: &str, kind: ScriptKind) -> Result<Vec<ScriptParameter>, ScriptError> {
    let syntax = parser::parse_script(source)?;
    Ok(checker::check_script(&syntax, kind)?.parameters)
}

fn compile_uncached(source: &str, kind: ScriptKind) -> Result<Arc<CompiledPixelScript>, ScriptError> {
    let syntax = parser::parse_script(source)?;
    let checked = checker::check_script(&syntax, kind)?;
    Ok(Arc::new(CompiledPixelScript {
        kind,
        wgsl: emitter::emit_script_kernel(&checked),
        entry: SCRIPT_ENTRY,
        parameters: checked.parameters,
        inputs: checked.inputs,
        writes: checked.writes,
    }))
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
