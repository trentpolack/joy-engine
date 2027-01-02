// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for `src/post_process_editor.rs`.

use joy_game_ui::PageModifiers;
use joy_input::key;

use super::*;
use crate::dev_page::tests::Harness;
use joy_renderer::post_process::ToneMapper;
use serde_json::json;

fn level() -> Value {
    json!({"version": 1, "name": "Test", "entities": [
        {"id": "room", "transform": {"position": [0, 0, 0]}, "components": {"postProcess": {"shape": "box", "halfExtents": [2, 2, 2], "priority": 5, "exposure": 3}}},
        {"id": "look", "components": {"postProcess": {"unbounded": true, "exposure": 2}}}
    ]})
}

fn editor() -> PostProcessEditor {
    PostProcessEditor::new(PostProcessEditorOptions {
        title: "Test".into(),
        level: level(),
        ..Default::default()
    })
    .unwrap()
}

/// A value entered in the field of the setting called `key`.
fn typed(key: &'static str, value: f64) -> Request {
    let edit = PageEdit {
        changed: true,
        phase: EditPhase::Committed,
        component: None,
    };
    Request::Number(key, value, edit)
}

fn volumes() -> PostProcessVolumes {
    let level = joy_gameplay::LevelData::from_json(&level()).unwrap();
    PostProcessVolumes::from_level(&level).unwrap()
}

#[test]
fn previews_resolve_the_draft_without_changing_it() {
    let mut editor = editor();
    assert_eq!(editor.entity(), "look", "the global volume is edited by default");
    let mut volumes = volumes();
    let outside = Vec3::new(10.0, 0.0, 0.0);
    assert_eq!(editor.preview(&mut volumes, outside).exposure, 2.0);
    assert_eq!(editor.preview(&mut volumes, Vec3::ZERO).exposure, 3.0, "the room volume applies on top");

    editor.perform(typed("exposure", 1.5));
    assert_eq!(editor.preview(&mut volumes, outside).exposure, 1.5);
    editor.perform(Request::CompareSaved(true));
    assert_eq!(editor.preview(&mut volumes, outside).exposure, 2.0);
    editor.perform(Request::Bypass(true));
    let bypassed = editor.preview(&mut volumes, outside);
    assert_eq!((bypassed.tone_mapper, bypassed.bloom_strength, bypassed.exposure), (ToneMapper::None, 0.0, 1.0));
    assert_eq!(editor.session().settings().exposure, 1.5);
    assert!(!editor.can_save());
}

#[test]
fn invalid_imports_and_edits_report_errors_without_changing_the_draft() {
    let mut editor = editor();
    editor.import_text = "{".to_owned();
    editor.perform(Request::Import);
    assert!(editor.error.contains("not valid JSON"));
    editor.import_text = json!({"glow": 1}).to_string();
    editor.perform(Request::Import);
    assert!(!editor.error.is_empty());
    editor.perform(typed("exposure", -1.0));
    assert!(!editor.error.is_empty());
    assert_eq!(editor.session().settings().exposure, 2.0);
    editor.import_text = json!({"unbounded": false, "vignetteStrength": 0.2}).to_string();
    editor.perform(Request::Import);
    assert!(editor.error.is_empty());
    assert_eq!(editor.session().draft().record().keys().collect::<Vec<_>>(), ["vignetteStrength"]);
}

#[test]
fn levels_without_a_global_volume_cannot_be_edited_unless_one_is_named() {
    let mut level = level();
    level["entities"].as_array_mut().unwrap().pop();
    let options = |entity: Option<&str>| PostProcessEditorOptions {
        level: level.clone(),
        entity: entity.map(str::to_owned),
        ..Default::default()
    };
    assert!(matches!(PostProcessEditor::new(options(None)), Err(PostProcessEditorError::NoVolume(_))));
    assert_eq!(PostProcessEditor::new(options(Some("room"))).unwrap().entity(), "room");
}

#[test]
fn the_panel_edits_copies_pastes_and_pauses() {
    let mut editor = editor();
    let mut harness = Harness::new();
    harness.frame(|tools| editor.show(tools));
    harness.click("dev-open-post-processing");
    for _ in 0..3 {
        harness.frame(|tools| editor.show(tools));
    }
    assert!(!editor.session().dirty(), "showing the panel edits nothing: {:?}", editor.session().draft());

    harness.click("post:exposure");
    harness.page().press_key("a", PageModifiers::NONE.with_ctrl(true));
    harness.page().type_text("1.25");
    harness.frame(|tools| editor.show(tools));
    harness.plain_key("Enter");
    harness.frame(|tools| editor.show(tools));
    assert_eq!(editor.session().settings().exposure, 1.25);

    // Settings go out through the clipboard and come back through the text field.
    harness.click("post-export");
    harness.frame(|tools| editor.show(tools));
    harness.click("post-revert");
    harness.frame(|tools| editor.show(tools));
    assert_eq!(editor.session().settings().exposure, 2.0);
    harness.click("post-import-open");
    harness.frame(|tools| editor.show(tools));
    harness.frame(|tools| editor.show(tools));
    harness.click("post-import-text");
    harness.page().press_key("v", PageModifiers::NONE.with_ctrl(true));
    harness.frame(|tools| editor.show(tools));
    harness.frame(|tools| editor.show(tools));
    harness.click("post-import");
    harness.frame(|tools| editor.show(tools));
    assert_eq!(editor.error, "");
    assert_eq!(editor.session().settings().exposure, 1.25);

    // P pauses, and belongs to the editor rather than the game; while someone types, it is a letter.
    harness.click("dev-post-processing");
    harness.frame(|tools| editor.show(tools));
    assert!(harness.plain_key(key::KEY_P));
    harness.frame(|tools| editor.show(tools));
    assert!(editor.paused());
    harness.assert_healthy();
}

#[test]
fn the_render_clock_holds_while_paused() {
    let mut editor = editor();
    assert_eq!(editor.render_time(0.5), 0.5);
    editor.toggle_paused();
    assert_eq!(editor.render_time(0.5), 0.5);
    assert!(editor.paused());
}
