// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// The bundled examples are written from code (`presets::generate`, run by `materiallab presets`): the files in
// `presets/` must be exactly what it writes, and nothing else.

use crate::constants::MATERIAL_EXTENSION;
use crate::nodes::create_registry;
use crate::presets::EXAMPLES;
use crate::presets::generate::create_presets;
use std::path::PathBuf;

#[test]
fn the_presets_are_exactly_what_their_code_writes() {
    let presets = create_presets(&create_registry());
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("presets");
    let mut files: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.ends_with(&format!(".{MATERIAL_EXTENSION}")))
        .collect();
    files.sort();
    let mut generated: Vec<String> =
        presets.iter().map(|preset| format!("{}.{MATERIAL_EXTENSION}", preset.name)).collect();
    generated.sort();
    assert_eq!(files, generated, "every file in presets/ comes from presets::generate");

    // The editor's Examples menu lists them in the generator's order.
    let order: Vec<&str> = presets.iter().map(|preset| preset.name).collect();
    let examples: Vec<&str> = EXAMPLES.iter().map(|example| example.file).collect();
    assert_eq!(order, examples);
    for preset in &presets {
        let text = std::fs::read_to_string(folder.join(format!("{}.{MATERIAL_EXTENSION}", preset.name))).unwrap();
        assert!(
            text == preset.text,
            "presets/{}.{MATERIAL_EXTENSION} differs from presets::generate; run `materiallab presets` from \
             tools/material-lab (or update the code to match an edit made in the editor)",
            preset.name
        );
    }
}
