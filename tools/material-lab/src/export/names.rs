// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! File names.

use crate::export::ascii_fold::nfkd_marked;

/// A file-name-safe version of a document name: lowercase words joined by hyphens ("Painted Metal" → "painted-metal").
pub fn slug(name: &str) -> String {
    let mut cleaned = String::new();
    let mut in_run = false;
    for character in nfkd_marked(name).chars().flat_map(char::to_lowercase) {
        if character.is_ascii_lowercase() || character.is_ascii_digit() {
            cleaned.push(character);
            in_run = false;
        } else if !in_run {
            cleaned.push('-');
            in_run = true;
        }
    }
    let cleaned = cleaned.trim_matches('-');
    if cleaned.is_empty() { "material".to_owned() } else { cleaned.to_owned() }
}

#[cfg(test)]
#[path = "names.test.rs"]
mod tests;
