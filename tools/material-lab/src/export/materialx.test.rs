// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use super::*;

#[test]
fn maps_and_constants() {
    let textured = create_materialx(
        "Old_Brick",
        &MaterialXMaps {
            base_color: Some("old-brick_basecolor.png".into()),
            normal: Some("old-brick_normal.png".into()),
            orm: Some("old-brick_orm.png".into()),
            emissive: None,
        },
        &MaterialXConstants {
            base_color: [1.0; 3],
            metallic: 0.0,
            roughness: 1.0,
            emissive: [0.0; 3],
            alpha: 1.0,
        },
    );
    assert!(textured.contains("<materialx version=\"1.39\""));
    assert!(textured.contains("gltf_pbr"));
    for file in ["old-brick_basecolor.png", "old-brick_normal.png", "old-brick_orm.png"] {
        assert!(textured.contains(&format!("value=\"{file}\"")), "{file}");
    }
    let plain = create_materialx(
        "Plain",
        &MaterialXMaps::default(),
        &MaterialXConstants {
            base_color: [0.5, 0.25, 0.125],
            metallic: 1.0,
            roughness: 0.3,
            emissive: [0.0; 3],
            alpha: 1.0,
        },
    );
    assert!(!plain.contains("<image"));
    assert!(plain.contains("0.5, 0.25, 0.125"));
}
