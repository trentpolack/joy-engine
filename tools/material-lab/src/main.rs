// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! MATERIAL LAB's entry point: `material-lab [document.materiallab]`.

fn main() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let document = std::env::args_os().nth(1).map(std::path::PathBuf::from);
        if let Err(error) = material_lab::run(document.as_deref()) {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}
