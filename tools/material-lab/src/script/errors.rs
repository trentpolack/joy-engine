// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

/// A one-based source position, like FORM's diagnostics. Columns count UTF-16 code units, as FORM's do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourcePosition {
    pub line: u32,
    pub column: u32,
}

/// A script problem at a source position: syntax, an unknown name, a type mismatch. Mirrors FORM's `ScriptError`
/// (message plus one-based line and column), so FORM tooling can show either.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct ScriptError {
    pub message: String,
    pub line: u32,
    pub column: u32,
}

impl ScriptError {
    pub fn new(message: impl Into<String>, position: SourcePosition) -> Self {
        ScriptError {
            message: message.into(),
            line: position.line,
            column: position.column,
        }
    }

    /// The text a node shows for a script problem: `Line 4, column 9: Unknown function 'fmb'. Did you mean 'fbm'?`
    pub fn formatted(&self) -> String {
        format!("Line {}, column {}: {}", self.line, self.column, self.message)
    }
}

pub type ScriptResult<T> = Result<T, ScriptError>;
