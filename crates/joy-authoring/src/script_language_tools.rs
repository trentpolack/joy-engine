// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! UI-free language tools behind the script editor: catalog-driven syntax highlighting, completion entries and
//! filtering, call insertion, symbol lookup for hover documentation, diagnostic positions, and the line edits behind
//! the editor's VS Code-style shortcuts (indent and outdent, toggle comment, and indentation-preserving Enter).
//!
//! Positions are character indices (Unicode scalar values) into the script, as egui's text cursors count them.
//! Diagnostics from FORM and particle scripts carry one-based lines and character columns, which
//! [`ScriptDiagnostic::character_range`] converts.

use std::collections::HashSet;
use std::ops::Range;

use joy_core::scripting::{
    ScriptLanguageCatalog,
    ScriptLanguageSymbol,
    ScriptSymbolKind,
};

/// The line comment prefix FORM and JOYFX scripts are authored with (`//` also reads as a comment).
const LINE_COMMENT: &str = "#";

/// The keyword that declares a FORM parameter.
const FORM_PARAMETER_KEYWORD: &str = "param";

/// What a highlighted span is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    /// Spaces, tabs, and line breaks.
    Whitespace,
    /// `#` and `//` comments to the end of the line.
    Comment,
    /// Quoted text (FORM and JSON).
    String,
    /// Numeric literals.
    Number,
    /// Language keywords.
    Keyword,
    /// Built-in functions.
    Function,
    /// Declared or known parameters.
    Parameter,
    /// A component after `.` (FORM).
    Property,
    /// Any other identifier.
    Variable,
    /// `true`, `false`, and `null`.
    Boolean,
    /// Operators and punctuation.
    Operator,
    /// Text the language rejects outright (FORM `@` names).
    Invalid,
}

/// One highlighted span, as a byte range into the script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    /// Byte range in the source.
    pub range: Range<usize>,
    /// Highlight category.
    pub kind: TokenKind,
}

/// Highlighting rules for one language, built from its catalog.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScriptSyntax {
    keywords: HashSet<String>,
    functions: HashSet<String>,
    parameters: HashSet<String>,
    parameter_keyword: Option<String>,
    strings: bool,
    comments: bool,
    components: bool,
    invalid_sigil: Option<char>,
    json: bool,
}

impl ScriptSyntax {
    /// Highlight a catalog's keywords and functions, with `#` and `//` comments and numbers.
    pub fn from_catalog(catalog: &ScriptLanguageCatalog) -> Self {
        let names = |kind: ScriptSymbolKind| -> HashSet<String> {
            catalog.symbols.iter().filter(|symbol| symbol.kind == kind).map(|symbol| symbol.name.clone()).collect()
        };
        Self {
            keywords: names(ScriptSymbolKind::Keyword),
            functions: names(ScriptSymbolKind::Function),
            comments: true,
            ..Self::default()
        }
    }

    /// A language that shares FORM's syntax, from its own catalog: quoted strings, `param` declarations highlighted as
    /// parameters wherever they are used afterwards, and components after `.`.
    pub fn form_dialect(catalog: &ScriptLanguageCatalog) -> Self {
        Self {
            strings: true,
            components: true,
            parameter_keyword: Some(FORM_PARAMETER_KEYWORD.to_owned()),
            ..Self::from_catalog(catalog)
        }
    }

    /// FORM itself: [`form_dialect`](Self::form_dialect) over the FORM catalog plus attribute-domain keywords, with `@`
    /// names marked invalid (the FORM EDITOR stream language).
    pub fn form() -> Self {
        let mut syntax = Self::form_dialect(&joy_form::form_language_catalog());
        syntax.keywords.extend(joy_form::FORM_ATTRIBUTE_DOMAINS.iter().map(|name| (*name).to_owned()));
        syntax.invalid_sigil = Some('@');
        syntax
    }

    /// JOYFX particle scripts: the particle catalog's keywords and functions (the JOYFX EDITOR stream language).
    pub fn particle() -> Self {
        Self::from_catalog(&joy_fx::particle_language_catalog())
    }

    /// Read-only JSON: strings, signed numbers, and `true`/`false`/`null`.
    pub fn json() -> Self {
        Self {
            strings: true,
            json: true,
            ..Self::default()
        }
    }

    /// Plain text without highlighting.
    pub fn plain() -> Self {
        Self::default()
    }

    /// The prefix that starts a line comment, for Ctrl/Cmd+/ (`None` when the language has no comments).
    pub fn line_comment(&self) -> Option<&'static str> {
        self.comments.then_some(LINE_COMMENT)
    }

    /// Also highlight these names as parameters (for example an effect's named parameters).
    pub fn with_parameters<'a>(mut self, names: impl IntoIterator<Item = &'a str>) -> Self {
        self.parameters = names.into_iter().map(str::to_owned).collect();
        self
    }

    /// Split `source` into highlighted spans covering every byte, in order.
    pub fn tokenize(&self, source: &str) -> Vec<Token> {
        let bytes = source.as_bytes();
        let mut tokens = Vec::new();
        let mut parameters = self.parameters.clone();
        let mut declaring_parameter = false;
        let mut component = false;
        let mut position = 0;
        while position < bytes.len() {
            let start = position;
            let rest = &source[start..];
            let character = rest.chars().next().expect("position is on a character boundary");
            let kind = if character.is_whitespace() {
                position += rest.find(|next: char| !next.is_whitespace()).unwrap_or(rest.len());
                TokenKind::Whitespace
            } else if self.comments && (rest.starts_with('#') || rest.starts_with("//")) {
                position += rest.find('\n').unwrap_or(rest.len());
                TokenKind::Comment
            } else if self.strings && character == '"' {
                position += string_length(rest);
                TokenKind::String
            } else if !self.json && rest.starts_with("..") {
                position += 2;
                component = false;
                TokenKind::Operator
            } else if let Some(length) = number_length(rest, self.json) {
                position += length;
                TokenKind::Number
            } else if self.invalid_sigil == Some(character) && rest[1..].starts_with(is_identifier_start) {
                position += 1 + identifier_length(&rest[1..]);
                TokenKind::Invalid
            } else if is_identifier_start(character) {
                let length = identifier_length(rest);
                position += length;
                let name = &rest[..length];
                if self.json {
                    if matches!(name, "true" | "false" | "null") { TokenKind::Boolean } else { TokenKind::Operator }
                } else if component && self.components {
                    component = false;
                    TokenKind::Property
                } else if declaring_parameter {
                    declaring_parameter = false;
                    parameters.insert(name.to_owned());
                    TokenKind::Parameter
                } else if self.strings && matches!(name, "true" | "false" | "null") {
                    TokenKind::Boolean
                } else if self.parameter_keyword.as_deref() == Some(name) {
                    declaring_parameter = true;
                    TokenKind::Keyword
                } else if self.keywords.contains(name) {
                    TokenKind::Keyword
                } else if parameters.contains(name) {
                    TokenKind::Parameter
                } else if self.functions.contains(name) {
                    TokenKind::Function
                } else {
                    TokenKind::Variable
                }
            } else {
                position += character.len_utf8();
                component = character == '.';
                TokenKind::Operator
            };
            tokens.push(Token {
                range: start..position,
                kind,
            });
        }
        tokens
    }
}

fn is_identifier_start(character: char) -> bool {
    character.is_ascii_alphabetic() || character == '_'
}

fn is_identifier_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}

fn identifier_length(text: &str) -> usize {
    text.find(|character: char| !is_identifier_character(character)).unwrap_or(text.len())
}

/// Length of a quoted string with backslash escapes, running to the end of the line when unterminated.
fn string_length(text: &str) -> usize {
    let mut escaped = false;
    for (index, character) in text.char_indices().skip(1) {
        match character {
            '\n' => return index,
            '\\' if !escaped => escaped = true,
            '"' if !escaped => return index + 1,
            _ => escaped = false,
        }
    }
    text.len()
}

/// Length of a number at the start of `text`: `(\d+(\.\d*)?|\.\d+)([eE][+-]?\d+)?`, or JSON's `-?\d+(\.\d+)?(...)`.
fn number_length(text: &str, json: bool) -> Option<usize> {
    let bytes = text.as_bytes();
    let digits = |from: usize| bytes[from..].iter().take_while(|byte| byte.is_ascii_digit()).count();
    let mut length = 0;
    if json && bytes.first() == Some(&b'-') {
        length = 1;
    }
    let integer = digits(length);
    length += integer;
    if bytes.get(length) == Some(&b'.') && bytes.get(length + 1) != Some(&b'.') {
        let fraction = digits(length + 1);
        if integer == 0 && fraction == 0 {
            return None;
        }
        if !json || fraction > 0 {
            length += 1 + fraction;
        }
    } else if integer == 0 {
        return None;
    }
    if matches!(bytes.get(length), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(length + 1), Some(b'+' | b'-')));
        let exponent = digits(length + 1 + sign);
        if exponent > 0 {
            length += 1 + sign + exponent;
        }
    }
    Some(length)
}

// ---------------------------------------------------------------------------------------------------------------------
// Completion and hover
// ---------------------------------------------------------------------------------------------------------------------

/// One completion entry, from a catalog symbol.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionItem {
    /// The symbol name shown in the list.
    pub label: String,
    /// Symbol category.
    pub kind: ScriptSymbolKind,
    /// One-line summary shown beside the label.
    pub detail: String,
    /// Longer documentation for the selected entry.
    pub documentation: String,
    /// Text inserted in place of the typed word: `name()` for functions.
    pub insert: String,
    /// Where the cursor lands within `insert`, in characters (between the parentheses for functions).
    pub cursor: usize,
}

/// Completion entries for every catalog symbol, in catalog order; functions insert a call with the cursor between the
/// parentheses.
pub fn completion_items(catalog: &ScriptLanguageCatalog) -> Vec<CompletionItem> {
    catalog
        .symbols
        .iter()
        .map(|symbol| {
            let (insert, cursor) = if symbol.kind == ScriptSymbolKind::Function {
                (format!("{}()", symbol.name), symbol.name.chars().count() + 1)
            } else {
                (symbol.name.clone(), symbol.name.chars().count())
            };
            CompletionItem {
                label: symbol.name.clone(),
                kind: symbol.kind,
                detail: symbol.detail.clone(),
                documentation: symbol.documentation.clone(),
                insert,
                cursor,
            }
        })
        .collect()
}

/// Indices of `items` that match `prefix`, best first: case-sensitive prefix matches, then case-insensitive prefix
/// matches, then labels containing the typed characters in order. An empty prefix (an explicit Ctrl+Space request)
/// lists every item in catalog order.
pub fn filter_completions(items: &[CompletionItem], prefix: &str) -> Vec<usize> {
    if prefix.is_empty() {
        return (0..items.len()).collect();
    }
    let lower = prefix.to_lowercase();
    let mut ranked: Vec<(u8, usize)> = items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let label = item.label.to_lowercase();
            let rank = if item.label.starts_with(prefix) {
                0
            } else if label.starts_with(&lower) {
                1
            } else if is_subsequence(&lower, &label) {
                2
            } else {
                return None;
            };
            Some((rank, index))
        })
        .collect();
    ranked.sort();
    ranked.into_iter().map(|(_, index)| index).collect()
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut remaining = haystack.chars();
    needle.chars().all(|character| remaining.any(|candidate| candidate == character))
}

/// The identifier ending at character `cursor`: its starting character index and text (empty when the cursor does
/// not follow an identifier).
pub fn word_before(text: &str, cursor: usize) -> (usize, String) {
    let characters: Vec<char> = text.chars().take(cursor).collect();
    let start =
        characters.iter().rposition(|character| !is_identifier_character(*character)).map_or(0, |index| index + 1);
    let word: String = characters[start..].iter().collect();
    // Identifiers cannot start with a digit; `12ab` is not a word to complete.
    if word.starts_with(|character: char| character.is_ascii_digit()) {
        return (cursor, String::new());
    }
    (start, word)
}

/// The identifier around character `index` (the hovered word), as a character range and text.
pub fn word_at(text: &str, index: usize) -> Option<(Range<usize>, String)> {
    let characters: Vec<char> = text.chars().collect();
    if characters.is_empty() {
        return None;
    }
    let index = index.min(characters.len());
    let mut start = index;
    while start > 0 && is_identifier_character(characters[start - 1]) {
        start -= 1;
    }
    let mut end = index;
    while end < characters.len() && is_identifier_character(characters[end]) {
        end += 1;
    }
    let word: String = characters[start..end].iter().collect();
    (!word.is_empty() && word.starts_with(is_identifier_start)).then_some((start..end, word))
}

/// The catalog symbol named exactly `word`, for hover documentation.
pub fn find_symbol<'a>(catalog: &'a ScriptLanguageCatalog, word: &str) -> Option<&'a ScriptLanguageSymbol> {
    catalog.symbol(word)
}

/// The hover heading for a symbol: its signatures joined with ` | `, or its name.
pub fn symbol_heading(symbol: &ScriptLanguageSymbol) -> String {
    if symbol.signatures.is_empty() { symbol.name.clone() } else { symbol.signatures.join(" | ") }
}

/// Replace the characters `start..end` of `text` with `item`'s insertion, returning the cursor's new character index.
pub fn apply_completion(text: &mut String, start: usize, end: usize, item: &CompletionItem) -> usize {
    let byte = |index: usize| text.char_indices().nth(index).map_or(text.len(), |(offset, _)| offset);
    let (from, to) = (byte(start), byte(end.max(start)));
    text.replace_range(from..to, &item.insert);
    start + item.cursor
}

// ---------------------------------------------------------------------------------------------------------------------
// Positions and diagnostics
// ---------------------------------------------------------------------------------------------------------------------

/// How serious a diagnostic is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    /// The script cannot run.
    #[default]
    Error,
    /// The script runs but something is suspicious.
    Warning,
}

/// A located message to mark in the editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptDiagnostic {
    /// One-based line.
    pub line: usize,
    /// One-based column in characters, as FORM and particle diagnostics report it.
    pub column: usize,
    /// The message shown on hover and in status lines.
    pub message: String,
    /// Severity.
    pub severity: DiagnosticSeverity,
}

impl ScriptDiagnostic {
    /// An error at a one-based line and character column.
    pub fn error(line: usize, column: usize, message: impl Into<String>) -> Self {
        Self {
            line,
            column,
            message: message.into(),
            severity: DiagnosticSeverity::Error,
        }
    }

    /// The characters to underline: the word or number at the diagnostic, or one character (the line break at the end
    /// of a line), clamped into the text.
    pub fn character_range(&self, text: &str) -> Range<usize> {
        let start = character_at(text, self.line, self.column);
        let characters: Vec<char> = text.chars().collect();
        let mut end = start;
        while end < characters.len() && is_identifier_character(characters[end]) {
            end += 1;
        }
        if end == start {
            end = (start + 1).min(characters.len().max(start));
        }
        start..end
    }
}

impl From<&joy_form::Diagnostic> for ScriptDiagnostic {
    fn from(diagnostic: &joy_form::Diagnostic) -> Self {
        Self::error(diagnostic.line, diagnostic.column, diagnostic.message.clone())
    }
}

impl From<&joy_fx::ParticleScriptError> for ScriptDiagnostic {
    fn from(error: &joy_fx::ParticleScriptError) -> Self {
        Self::error(error.line as usize, error.column as usize, error.message.clone())
    }
}

/// The character index of one-based `line` and one-based character `column`, clamped to the line and the text.
pub fn character_at(text: &str, line: usize, column: usize) -> usize {
    let mut index = 0;
    for (number, content) in text.split('\n').enumerate() {
        if number + 1 == line.max(1) {
            return index + column.saturating_sub(1).min(content.chars().count());
        }
        index += content.chars().count() + 1;
    }
    text.chars().count()
}

/// The character index where one-based `line` starts (the end of the text past the last line).
pub fn line_start(text: &str, line: usize) -> usize {
    character_at(text, line, 1)
}

/// The one-based line and column (in characters) of character `index`.
pub fn line_and_column(text: &str, index: usize) -> (usize, usize) {
    let mut line = 1;
    let mut column = 1;
    for character in text.chars().take(index) {
        if character == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}

/// Number of lines (an empty script has one).
pub fn line_count(text: &str) -> usize {
    text.split('\n').count()
}

// ---------------------------------------------------------------------------------------------------------------------
// Line editing
// ---------------------------------------------------------------------------------------------------------------------

/// A whole-text edit the script editor applies as one undo step: the new text and the selection afterwards (character
/// indices; `anchor` stays put while `cursor` moves, as when extending a selection with Shift).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineEdit {
    /// The whole text after the edit.
    pub text: String,
    /// The selection end that stays put.
    pub anchor: usize,
    /// The selection end that moves (the caret).
    pub cursor: usize,
}

/// One line's change: remove `removed` characters at `column`, then insert `inserted` there.
struct LineChange {
    column: usize,
    removed: usize,
    inserted: String,
}

/// Indent (or outdent) every line the selection `anchor..cursor` touches by one `indent`, as Tab and Shift+Tab do with a
/// multi-line selection. Indenting skips blank lines; outdenting removes up to one indent's worth of leading spaces.
pub fn shift_lines(text: &str, anchor: usize, cursor: usize, indent: &str, outdent: bool) -> LineEdit {
    let indent_width = indent.chars().count();
    let lines: Vec<&str> = text.split('\n').collect();
    let touched = touched_lines(text, anchor, cursor);
    let changes = lines
        .iter()
        .enumerate()
        .map(|(number, line)| {
            if !touched.contains(&number) {
                return None;
            }
            if outdent {
                let removed = line.chars().take(indent_width).take_while(|character| *character == ' ').count();
                let removed = if removed == 0 && line.starts_with('\t') { 1 } else { removed };
                return (removed > 0).then(|| LineChange {
                    column: 0,
                    removed,
                    inserted: String::new(),
                });
            }
            let blank = line.trim().is_empty();
            (!blank || touched.len() == 1).then(|| LineChange {
                column: 0,
                removed: 0,
                inserted: indent.to_owned(),
            })
        })
        .collect();
    apply_line_changes(&lines, changes, anchor, cursor)
}

/// Comment or uncomment every line the selection touches with `prefix`, as Ctrl/Cmd+/ does. When every non-blank line
/// is already commented, the prefix (and one following space) is removed; otherwise `prefix ` is inserted at the
/// shallowest indentation so the block keeps its shape.
pub fn toggle_line_comment(text: &str, anchor: usize, cursor: usize, prefix: &str) -> LineEdit {
    let lines: Vec<&str> = text.split('\n').collect();
    let touched = touched_lines(text, anchor, cursor);
    let leading = |line: &str| line.chars().take_while(|character| character.is_whitespace()).count();
    let content: Vec<usize> = touched.clone().filter(|number| !lines[*number].trim().is_empty()).collect();
    // A single blank line still takes a comment, so Ctrl/Cmd+/ on an empty line starts one.
    let content = if content.is_empty() { vec![touched.start] } else { content };
    let commented = content.iter().all(|number| lines[*number].trim_start().starts_with(prefix));
    let column = content.iter().map(|number| leading(lines[*number])).min().unwrap_or(0);
    let prefix_width = prefix.chars().count();

    let changes = lines
        .iter()
        .enumerate()
        .map(|(number, line)| {
            if !content.contains(&number) {
                return None;
            }
            if commented {
                let start = leading(line);
                let after: String = line.chars().skip(start + prefix_width).take(1).collect();
                return Some(LineChange {
                    column: start,
                    removed: prefix_width + usize::from(after == " "),
                    inserted: String::new(),
                });
            }
            Some(LineChange {
                column,
                removed: 0,
                inserted: format!("{prefix} "),
            })
        })
        .collect();
    apply_line_changes(&lines, changes, anchor, cursor)
}

/// The text Enter inserts at `cursor`: a newline plus the current line's indentation, one `indent` deeper after an
/// opening `{`, `(`, or `[`.
pub fn newline_with_indent(text: &str, cursor: usize, indent: &str) -> String {
    let (line, column) = line_and_column(text, cursor);
    let before: String = text.split('\n').nth(line - 1).unwrap_or_default().chars().take(column - 1).collect();
    let whitespace: String = before.chars().take_while(|character| *character == ' ' || *character == '\t').collect();
    let opens_block = before.trim_end().ends_with(['{', '(', '[']);
    format!("\n{whitespace}{}", if opens_block { indent } else { "" })
}

/// How many characters to remove before `cursor` when `}` is typed, so a closing brace on an otherwise blank line
/// lines up with its block: one `indent` when only spaces precede the cursor on its line, otherwise none.
pub fn closing_brace_outdent(text: &str, cursor: usize, indent: &str) -> usize {
    let (line, column) = line_and_column(text, cursor);
    let before: String = text.split('\n').nth(line - 1).unwrap_or_default().chars().take(column - 1).collect();
    let indent_width = indent.chars().count();
    if before.chars().count() >= indent_width && before.chars().all(|character| character == ' ') {
        indent_width
    } else {
        0
    }
}

/// The zero-based lines `anchor..cursor` touches. A selection that ends at the very start of a line leaves that line
/// out, as in VS Code, so selecting whole lines with Shift+Down does not also shift the next one.
fn touched_lines(text: &str, anchor: usize, cursor: usize) -> Range<usize> {
    let (start, end) = (anchor.min(cursor), anchor.max(cursor));
    let (first, _) = line_and_column(text, start);
    let (last, last_column) = line_and_column(text, end);
    let last = if (last > first) && (last_column == 1) { last - 1 } else { last };
    (first - 1)..last
}

/// Rebuild `lines` with `changes` (one optional change per line) and carry the selection through them.
fn apply_line_changes(lines: &[&str], changes: Vec<Option<LineChange>>, anchor: usize, cursor: usize) -> LineEdit {
    let mut text = String::new();
    let mut old_start = 0;
    let mut new_anchor = anchor;
    let mut new_cursor = cursor;
    for (number, (line, change)) in lines.iter().zip(changes).enumerate() {
        if number > 0 {
            text.push('\n');
        }
        let width = line.chars().count();
        let new_start = text.chars().count();
        let map = |position: usize, change: &Option<LineChange>| -> usize {
            let column = position - old_start;
            let column = match change {
                None => column,
                Some(change) if column < change.column => column,
                Some(change) if column >= (change.column + change.removed) => {
                    column - change.removed + change.inserted.chars().count()
                }
                Some(change) => change.column + change.inserted.chars().count(),
            };
            new_start + column
        };
        let in_line = |position: usize| (position >= old_start) && (position <= old_start + width);
        if in_line(anchor) {
            new_anchor = map(anchor, &change);
        }
        if in_line(cursor) {
            new_cursor = map(cursor, &change);
        }
        match &change {
            Some(change) => {
                let kept_before: String = line.chars().take(change.column).collect();
                let kept_after: String = line.chars().skip(change.column + change.removed).collect();
                text.push_str(&kept_before);
                text.push_str(&change.inserted);
                text.push_str(&kept_after);
            }
            None => text.push_str(line),
        }
        old_start += width + 1;
    }
    LineEdit {
        text,
        anchor: new_anchor,
        cursor: new_cursor,
    }
}

#[cfg(test)]
#[path = "script_language_tools.test.rs"]
mod tests;
