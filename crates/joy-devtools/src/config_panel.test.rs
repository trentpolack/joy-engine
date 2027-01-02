// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for `src/config_panel.rs`.

use joy_core::math::Vec2;
use joy_game_ui::PageModifiers;
use joy_input::{
    KeyModifiers,
    KeyPress,
    key,
};

use super::*;
use crate::config_session::tests::fields;
use crate::dev_page::tests::Harness;

#[test]
fn the_panel_searches_steps_undoes_and_restarts() {
    let options = ConfigEditorOptions {
        title: "Test".into(),
        fields: fields(),
        values: [("speed".to_owned(), 5.5)].into_iter().collect(),
        file: None,
        restart_label: Some("Restart Scenario".into()),
    };
    let mut editor = ConfigEditor::new(options).unwrap();
    let mut harness = Harness::new();
    harness.frame(|tools| editor.show(tools));
    harness.click("dev-open-config");
    for _ in 0..3 {
        harness.frame(|tools| editor.show(tools));
    }
    assert!(!editor.session().dirty() && !editor.session().can_undo(), "showing the panel edits nothing");
    assert_eq!(editor.take_change(), None);

    // Typing a value is one step, which the shortcut undoes while the panel is open.
    harness.click("config:speed");
    harness.page().press_key("a", PageModifiers::NONE.with_ctrl(true));
    harness.page().type_text("6");
    harness.frame(|tools| editor.show(tools));
    harness.plain_key("Enter");
    harness.frame(|tools| editor.show(tools));
    assert_eq!(editor.take_change().map(|values| values["speed"]), Some(6.0));
    harness.click("dev-config");
    harness.frame(|tools| editor.show(tools));
    let undo = KeyPress {
        code: key::KEY_Z,
        modifiers: KeyModifiers {
            ctrl: true,
            ..KeyModifiers::default()
        },
        ..KeyPress::default()
    };
    assert!(harness.key(undo));
    harness.frame(|tools| editor.show(tools));
    assert_eq!(editor.values()["speed"], 5.5);

    harness.click("config-restart");
    harness.frame(|tools| editor.show(tools));
    assert!(editor.take_restart() && !editor.take_restart());

    harness.click("config-search");
    harness.page().type_text("nothing matches");
    harness.frame(|tools| editor.show(tools));
    harness.frame(|tools| editor.show(tools));
    assert!(!harness.shows("config:speed"));
    harness.assert_healthy();
}

#[test]
fn a_slider_drag_is_one_undo_step() {
    let mut session = ConfigSession::new(&fields(), &IndexMap::new()).unwrap();
    let mut panel = ConfigPanel::new("Test", None);
    let mut harness = Harness::new();
    harness.frame(|tools| {
        panel.show(tools, &mut session);
    });
    harness.click("dev-open-config");
    for _ in 0..3 {
        harness.frame(|tools| {
            panel.show(tools, &mut session);
        });
    }
    let before = session.values().clone();
    let start = harness.page().element_center("config:speed:slider").expect("the slider is shown");
    harness.page().pointer_move(start);
    harness.page().pointer_press(start);
    for step in 1..=4 {
        harness.page().pointer_move(start + Vec2::new(step as f32 * 8.0, 0.0));
        harness.frame(|tools| {
            panel.show(tools, &mut session);
        });
    }
    harness.page().pointer_release(start + Vec2::new(32.0, 0.0));
    harness.frame(|tools| {
        panel.show(tools, &mut session);
    });
    assert_ne!(session.values(), &before);
    session.undo();
    assert_eq!(session.values(), &before);
    assert!(!session.can_undo());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn native_editors_load_their_document_and_report_it_once() {
    let directory = std::env::temp_dir().join(format!("joy-config-editor-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("tuning-overrides.json");
    std::fs::write(&path, "{\"version\": 1, \"values\": {\"count\": 6}}").unwrap();
    let options = ConfigEditorOptions {
        title: "Test".into(),
        fields: fields(),
        values: IndexMap::new(),
        file: Some(path),
        restart_label: None,
    };
    let mut editor = ConfigEditor::new(options).unwrap();
    assert!(editor.session().can_save());
    assert_eq!(editor.take_change().map(|values| values["count"]), Some(6.0));
    assert_eq!(editor.take_change(), None);
    editor.session_mut().set_value("speed", 6.0).unwrap();
    editor.session_mut().save().unwrap();
    assert!(!editor.session().dirty());
    std::fs::remove_dir_all(directory).unwrap();

    let missing = ConfigEditorOptions {
        title: "Test".into(),
        fields: fields(),
        values: IndexMap::new(),
        file: Some(std::env::temp_dir().join("joy-missing-config.json")),
        restart_label: None,
    };
    let editor = ConfigEditor::new(missing).unwrap();
    assert!(!editor.session().can_save());
    assert!(editor.panel.status.contains("Cannot load config"));
}
