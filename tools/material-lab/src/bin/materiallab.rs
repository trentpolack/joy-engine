// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! `materiallab`: build MATERIAL LAB documents without the editor, for asset pipelines. See
//! [`material_lab::command_line`] for the arguments.

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    material_lab::command_line::run(std::env::args().skip(1))
}

/// The command line is native only; browser workspace checks still compile this file.
#[cfg(target_arch = "wasm32")]
fn main() {}
