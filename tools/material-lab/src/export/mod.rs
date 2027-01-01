// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Exports: the engine material, FORM instance swatch, PNG maps, MaterialX, and the document, as files or a ZIP.

pub mod ascii_fold;
pub mod build;
pub mod engine_material;
pub mod form_instance;
pub mod maps;
pub mod materialx;
pub mod names;

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
