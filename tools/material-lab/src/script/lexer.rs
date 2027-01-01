// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! FORM's tokenizer: `#` and `//` line comments, numbers with optional exponents, identifiers, two-character
//! comparisons and single-character symbols. Quoted text is tokenized so the parser can explain that pixel scripts
//! don't use it, rather than failing on a stray quote.

use super::constants::limit;
use super::errors::{
    ScriptError,
    ScriptResult,
    SourcePosition,
};
use joy_engine::node_graph::js;

/// Lexical token classes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Number,
    Name,
    Text,
    Symbol,
    End,
}

/// One lexical token with its one-based source position.
#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub text: String,
    pub line: u32,
    pub column: u32,
}

impl Token {
    pub fn position(&self) -> SourcePosition {
        SourcePosition {
            line: self.line,
            column: self.column,
        }
    }
}

const SYMBOLS: &str = "<>+-*/%^=(),{};.[]:";

/// Split source into tokens, ending with one END token.
pub fn tokenize(source: &str) -> ScriptResult<Vec<Token>> {
    if js::utf16_len(source) > limit::SOURCE_CHARACTERS {
        return Err(ScriptError::new(
            format!("Script size limit is {} characters.", js::locale_integer(limit::SOURCE_CHARACTERS as f64)),
            SourcePosition {
                line: 1,
                column: 1,
            },
        ));
    }

    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut offset = 0;
    let mut line = 1u32;
    let mut column = 1u32;
    while offset < chars.len() {
        let char = chars[offset];
        if char == '#' || (char == '/' && chars.get(offset + 1) == Some(&'/')) {
            while offset < chars.len() && chars[offset] != '\n' {
                column += chars[offset].len_utf16() as u32;
                offset += 1;
            }
            continue;
        }
        if is_js_whitespace(char) {
            if char == '\n' {
                line += 1;
                column = 1;
            } else {
                column += char.len_utf16() as u32;
            }
            offset += 1;
            continue;
        }
        let position = SourcePosition {
            line,
            column,
        };
        if char == '@' {
            return Err(ScriptError::new(
                "@attribute syntax isn't used here. Read and write fields through the wrangle binding, like p.color.",
                position,
            ));
        }
        let Some((kind, length)) = match_token(&chars, offset) else {
            return Err(ScriptError::new(format!("Unexpected character '{char}'."), position));
        };
        let text: String = chars[offset..offset + length].iter().collect();
        let width = js::utf16_len(&text) as u32;
        tokens.push(Token {
            kind,
            text,
            line,
            column,
        });
        if tokens.len() > limit::TOKENS {
            return Err(ScriptError::new("Token limit exceeded.", position));
        }
        offset += length;
        column += width;
    }
    tokens.push(Token {
        kind: TokenKind::End,
        text: String::new(),
        line,
        column,
    });
    Ok(tokens)
}

/// The token starting at `offset`, by FORM's token pattern:
/// `"(?:[^"\\\r\n]|\\.)*"|number|identifier|==|!=|<=|>=|[symbols]`.
fn match_token(chars: &[char], offset: usize) -> Option<(TokenKind, usize)> {
    let at = |index: usize| chars.get(index).copied();
    let first = chars[offset];

    // Quoted text; `\\.` doesn't cross a line terminator.
    if first == '"' {
        let mut index = offset + 1;
        while let Some(c) = at(index) {
            match c {
                '"' => return Some((TokenKind::Text, index + 1 - offset)),
                '\\' => match at(index + 1) {
                    Some(next) if !is_line_terminator(next) => index += 2,
                    _ => break,
                },
                '\r' | '\n' => break,
                _ => index += 1,
            }
        }
    }

    // Numbers: `(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?`.
    let digits_from = |mut index: usize| {
        while at(index).is_some_and(|c| c.is_ascii_digit()) {
            index += 1;
        }
        index
    };
    let mut end = None;
    if first.is_ascii_digit() {
        let mut index = digits_from(offset);
        if at(index) == Some('.') {
            index = digits_from(index + 1);
        }
        end = Some(index);
    } else if first == '.' && at(offset + 1).is_some_and(|c| c.is_ascii_digit()) {
        end = Some(digits_from(offset + 1));
    }
    if let Some(mut index) = end {
        if matches!(at(index), Some('e' | 'E')) {
            let mut exponent = index + 1;
            if matches!(at(exponent), Some('+' | '-')) {
                exponent += 1;
            }
            if at(exponent).is_some_and(|c| c.is_ascii_digit()) {
                index = digits_from(exponent);
            }
        }
        return Some((TokenKind::Number, index - offset));
    }

    if first.is_ascii_alphabetic() || first == '_' {
        let mut index = offset + 1;
        while at(index).is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
            index += 1;
        }
        return Some((TokenKind::Name, index - offset));
    }

    if matches!(first, '=' | '!' | '<' | '>') && at(offset + 1) == Some('=') {
        return Some((TokenKind::Symbol, 2));
    }
    if SYMBOLS.contains(first) {
        return Some((TokenKind::Symbol, 1));
    }
    None
}

fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// JavaScript's `\s`.
fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0b}' | '\u{0c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

/// How a token reads in an error message.
pub fn describe_token(token: &Token) -> String {
    if token.kind == TokenKind::End { "the end of the script".to_owned() } else { format!("'{}'", token.text) }
}
