// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The bundled examples (`presets/*.materiallab`), in the editor's order. They're written from code by [`generate`]
//! (`materiallab presets`), and the tests check that the files still match it.

pub mod generate;

/// One bundled example document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Example {
    /// The file name without its extension.
    pub file: &'static str,
    /// The document's text.
    pub text: &'static str,
}

impl Example {
    /// The document's name (its metadata name, or the file name).
    pub fn name(&self) -> String {
        serde_json::from_str::<serde_json::Value>(self.text)
            .ok()
            .and_then(|value| value.pointer("/metadata/name").and_then(|name| name.as_str()).map(str::to_owned))
            .unwrap_or_else(|| self.file.to_owned())
    }
}

macro_rules! example {
    ($file:literal) => {
        Example {
            file: $file,
            text: include_str!(concat!("../../presets/", $file, ".materiallab")),
        }
    };
}

/// Every example, in the order the Examples menu lists them.
pub static EXAMPLES: [Example; 10] = [
    example!("painted-metal"),
    example!("old-brick"),
    example!("wet-cobbles"),
    example!("oak-floor"),
    example!("bathroom-tiles"),
    example!("brushed-steel"),
    example!("stucco"),
    example!("denim"),
    example!("lava-rock"),
    example!("form-wrangle"),
];

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
