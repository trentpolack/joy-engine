// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for `src/theme_build.rs`, and for the assets reaching `src/theme.rs`.

use super::*;

const THEME: &str = include_str!("../../../assets/ui/theme-default.json");
const LAYOUT: &str = include_str!("../../../assets/ui/layout.json");

#[test]
fn invalid_assets_fail_before_they_can_ship_a_broken_ui() {
    let theme: Value = serde_json::from_str(THEME).unwrap();
    let layout: Value = serde_json::from_str(LAYOUT).unwrap();
    for (pointer, value, field) in [
        ("/editor/panel", Value::from("#abcdef;"), "theme-default.json.editor.panel"),
        ("/fonts/code", Value::from("Missing Font"), "theme-default.json.fonts.code"),
    ] {
        let mut invalid = theme.clone();
        *invalid.pointer_mut(pointer).unwrap() = value;
        let error = generate(&invalid.to_string(), LAYOUT, &[]).unwrap_err();
        assert!(error.contains(field), "{error}");
    }
    for (pointer, value) in [("/space/md", Value::from(-1)), ("/control_height", Value::from("30px"))] {
        let mut invalid = layout.clone();
        *invalid.pointer_mut(pointer).unwrap() = value;
        assert!(generate(THEME, &invalid.to_string(), &[]).is_err(), "accepted {pointer}");
    }
    let mut invalid = theme.clone();
    invalid.as_object_mut().unwrap().remove("fonts");
    assert!(generate(&invalid.to_string(), LAYOUT, &[]).unwrap_err().contains("theme-default.json.fonts"));
}

#[test]
fn palettes_can_repeat_but_cannot_override_shared_fonts() {
    let theme: Value = serde_json::from_str(THEME).unwrap();
    let mut palette = serde_json::json!({"name": "Test", "dark": true, "editor": theme["editor"]});
    let compile = |palette: &Value| generate(THEME, LAYOUT, &[("test.json", &palette.to_string())]);
    let inherited = compile(&palette).unwrap();
    palette["fonts"] = theme["fonts"].clone();
    assert_eq!(compile(&palette).unwrap(), inherited);
    palette["fonts"]["code"] = Value::from("Missing Font");
    assert!(compile(&palette).unwrap_err().contains("test.json.fonts"));
}

/// Read independently from the generated constants: an edit to an asset must reach the style sheets.
#[test]
fn asset_values_reach_the_style_sheets() {
    let theme: Value = serde_json::from_str(THEME).unwrap();
    let layout: Value = serde_json::from_str(LAYOUT).unwrap();
    let panel = theme["editor"]["panel"].as_str().unwrap();
    assert!(crate::theme::palettes::JOY.style().contains(&format!("--joy-color-panel: {panel}")));
    let tokens = crate::theme::STYLE_TOKENS;
    assert!(tokens.contains(&format!("--joy-type-sm: {}px;", layout["type"]["sm"])), "{tokens}");
    assert!(tokens.contains(&format!("--joy-type-code: \"{}\"", theme["fonts"]["code"].as_str().unwrap())));
}
