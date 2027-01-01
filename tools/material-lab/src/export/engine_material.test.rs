// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use super::*;

#[test]
fn names() {
    assert_eq!(engine_material_name("Painted Metal (old)"), "Painted_Metal_old");
    assert_eq!(engine_material_name("3rd coat"), "M_3rd_coat");
    assert_eq!(engine_material_name("Ölfarbe"), "Olfarbe");
    assert_eq!(engine_material_name("Default"), "Default_Material");
    assert_eq!(engine_material_name("★"), "Material");
    assert_eq!(engine_material_name(&"x".repeat(80)).len(), engine_limits::NAME_LENGTH);
}

#[test]
fn byte_counts() {
    assert_eq!(format_bytes(4_000_000), "4.0 MB");
    assert_eq!(format_bytes(12), "1 KB");
    assert_eq!(format_bytes(2_600), "3 KB");
    assert_eq!(data_url_byte_length("data:image/png;base64,AAAA"), 3);
    assert_eq!(data_url_byte_length("data:image/png;base64,AA=="), 1);
}
