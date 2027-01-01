// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use joy_core::math::Vec2;
use joy_game_ui::PageModifiers;

use super::*;
use crate::page::EditorPage;

fn storage(name: &str) -> (Storage, std::path::PathBuf) {
    let directory = std::env::temp_dir().join(format!("joy-panel-layout-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    (Storage::in_directory(&directory), directory)
}

/// Builds `layout` in an editor page `width` points wide, one frame per call.
fn frame(page: &mut EditorPage, layout: &mut PanelLayout, width: f32, seconds: f64) {
    page.page().begin_frame(seconds);
    page.build(|ui, fields| layout.build(ui, fields, &mut (), |_, _, _| {}, |_, _, _| {}, |_, _, _| {}));
    page.page().layout(Vec2::new(width, 600.0));
}

#[test]
fn panes_share_the_page_without_changing_preferences() {
    let mut page = EditorPage::new(&[]);
    let options = PanelLayoutOptions {
        center_collapsible: true,
        ..Default::default()
    };
    let mut layout = PanelLayout::new(options, None);
    for width in [1400.0, 600.0] {
        frame(&mut page, &mut layout, width, 0.0);
        let panes = ["pane-left", "pane-center", "pane-right"].map(|name| page.rect(name).expect("every pane shows"));
        assert_eq!((panes[0].left(), panes[2].right()), (0.0, width), "the panes fill the page");
        assert!(panes[0].right() <= panes[1].left() && panes[1].right() <= panes[2].left(), "{panes:?}");
        assert!(panes[0].width() <= (width * layout.options.left_fraction) + 0.01);
    }
    assert_eq!(layout.widths(), (280.0, 260.0), "preferences are untouched");

    // The side panels fill a page without its center, and the center one without them.
    layout.set_collapsed(PaneSide::Center, true);
    frame(&mut page, &mut layout, 1000.0, 0.0);
    assert!(page.rect("pane-center").is_none());
    assert_eq!(page.rect("pane-right").unwrap().right(), 1000.0);
    layout.set_collapsed(PaneSide::Center, false);
    layout.set_collapsed(PaneSide::Left, true);
    layout.set_collapsed(PaneSide::Right, true);
    frame(&mut page, &mut layout, 1000.0, 0.0);
    assert_eq!(page.rect("pane-center").unwrap().width(), 1000.0);
}

#[test]
fn preferences_persist_and_never_collapse_every_pane() {
    let (storage, directory) = storage("persist");
    let options = PanelLayoutOptions {
        storage_key: "joy-editor-panels-test-v2".to_owned(),
        ..Default::default()
    };
    let mut layout = PanelLayout::new(options.clone(), Some(storage.clone()));
    layout.set_widths(900.0, 300.0);
    assert!(layout.toggle(PaneSide::Left));
    assert!(!layout.set_collapsed(PaneSide::Center, true), "the center is not collapsible here");
    assert!(layout.toggle(PaneSide::Right));
    let reopened = PanelLayout::new(options.clone(), Some(storage.clone()));
    assert_eq!(reopened.widths(), (600.0, 300.0), "widths clamp to their limits");
    assert!(reopened.is_collapsed(PaneSide::Left) && reopened.is_collapsed(PaneSide::Right));
    let saved = storage.load("joy-editor-panels-test-v2").unwrap().unwrap();
    assert!(saved.contains("\"leftCollapsed\":true"), "camelCase document key names: {saved}");

    let collapsible = PanelLayoutOptions {
        center_collapsible: true,
        ..options.clone()
    };
    let mut layout = PanelLayout::new(collapsible, None);
    assert!(layout.toggle(PaneSide::Left) && layout.toggle(PaneSide::Right));
    assert!(!layout.set_collapsed(PaneSide::Center, true), "the last visible pane stays");
    // Unreadable preferences fall back to defaults.
    storage.save("joy-editor-panels-test-v2", "{not json").unwrap();
    assert_eq!(PanelLayout::new(options, Some(storage)).widths(), (280.0, 260.0));
    let _ = std::fs::remove_dir_all(directory);
}

#[test]
fn dividers_resize_by_drag_and_keys_and_reset_on_a_double_click() {
    let mut page = EditorPage::new(&[]);
    let mut layout = PanelLayout::new(PanelLayoutOptions::default(), None);
    let mut seconds = 0.0;
    let mut step = |page: &mut EditorPage, layout: &mut PanelLayout, after: f64| {
        seconds += after;
        frame(page, layout, 1400.0, seconds);
    };
    let divider = |page: &EditorPage| {
        let center = page.rect("divider-left").expect("the divider shows").center();
        Vec2::new(center.x, center.y)
    };
    step(&mut page, &mut layout, 1.0);

    let start = divider(&page);
    page.page().pointer_move(start);
    page.page().pointer_press(start);
    step(&mut page, &mut layout, 1.0);
    let end = Vec2::new(340.0, start.y);
    page.page().pointer_move(end);
    step(&mut page, &mut layout, 1.0);
    page.page().pointer_release(end);
    step(&mut page, &mut layout, 1.0);
    assert_eq!(layout.widths().0, 340.0);

    page.page().focus("divider-left");
    page.page().press_key("ArrowLeft", PageModifiers::NONE);
    step(&mut page, &mut layout, 1.0);
    assert_eq!(layout.widths().0, 340.0 - DIVIDER_KEY_STEP, "a focused divider steps");

    for _ in 0..2 {
        let point = divider(&page);
        page.page().pointer_move(point);
        page.page().pointer_press(point);
        page.page().pointer_release(point);
        step(&mut page, &mut layout, 0.1);
    }
    assert_eq!(layout.widths().0, 280.0, "a double click restores the default");
}
