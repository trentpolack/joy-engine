// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Base64 for binary assets embedded in JSON documents: [`joy_core::encode_base64`] for writing, and a reader as
//! forgiving as the browser's `atob`, which saved documents were written against.

use joy_core::{
    decode_base64,
    encode_base64,
};

/// The text isn't base64.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("The data isn't valid base64.")]
pub struct Base64Error;

/// Standard, padded base64 (what the browser's `btoa` writes).
pub fn bytes_to_base64(bytes: &[u8]) -> String {
    encode_base64(bytes)
}

/// Bytes from base64, accepting what `atob` accepts: padding is optional and ASCII whitespace is ignored.
pub fn base64_to_bytes(text: &str) -> Result<Vec<u8>, Base64Error> {
    let mut compact: String = text.chars().filter(|c| !matches!(c, ' ' | '\t' | '\n' | '\u{c}' | '\r')).collect();
    while !compact.len().is_multiple_of(4) && compact.len() % 4 != 1 {
        compact.push('=');
    }
    decode_base64(&compact).ok_or(Base64Error)
}
