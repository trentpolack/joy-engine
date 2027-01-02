// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for the controls: menus, drafts, and drags, built and clicked without a renderer.

use joy_core::math::Vec2;
use joy_game_ui::PageModifiers;

use joy_ui::theme::palettes::JOY;

use super::*;
use crate::{
    Action,
    PageNumber,
    checkbox,
    element,
    menu,
    menu_item,
    popover,
};

/// The page's only region.
const REGION_ID: &str = "app";

const WINDOW: Vec2 = Vec2::new(800.0, 600.0);

const CONTROL: PageModifiers = PageModifiers::NONE.with_ctrl(true);

/// A one-pixel PNG.
const PIXEL_PNG: &[u8] = b"\x89PNG\x0d\x0a\x1a\x0a\x00\x00\x00\x0dIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x02\x00\x00\x00\x90wS\xde\x00\x00\x00\x0cIDATx\x9cc\xf8\xdf\xc0\x00\x00\x04\x01\x01\x80\xc5\x2a\x18\x5d\x00\x00\x00\x00IEND\xaeB\x60\x82";

/// Builds a page the way an application does, one frame per input.
struct Harness {
    page: ControlPage,
    time: f64,
}

impl Harness {
    fn new() -> Self {
        Self {
            page: ControlPage::new("test", &[REGION_ID], &[]),
            time: 0.0,
        }
    }

    fn frame<Output>(&mut self, build: impl FnOnce(&mut PageUi<'_>, &mut PageFields) -> Output) -> Output {
        self.time += 1.0 / 60.0;
        self.page.page().begin_frame(self.time);
        let output = self.page.region(REGION_ID, &JOY, |ui, fields| {
            let (_, output) = element(ui, "div", "panel", "test-panel", |ui| build(ui, fields));
            output
        });
        self.page.finish();
        self.page.page().layout(WINDOW);
        output
    }

    fn center(&self, name: &str) -> Vec2 {
        let center = self.page.rect(name).unwrap_or_else(|| panic!("{name} is shown")).center();
        Vec2::new(center.x, center.y)
    }

    fn press(&mut self, name: &str) {
        let point = self.center(name);
        self.page.page().pointer_move(point);
        self.page.page().pointer_press(point);
    }

    fn click(&mut self, name: &str) {
        self.press(name);
        let point = self.center(name);
        self.page.page().pointer_release(point);
    }
}

#[test]
fn a_menu_stays_open_across_its_items_and_reports_the_chosen_one() {
    let mut harness = Harness::new();
    let build = |ui: &mut PageUi<'_>, _: &mut PageFields| {
        menu(ui, "add", "Add", |ui| [menu_item(ui, "box", "Box", "", false), menu_item(ui, "ball", "Ball", "", true)])
    };
    assert_eq!(harness.frame(build), None, "a menu starts closed");
    harness.click("add");
    assert_eq!(harness.frame(build), Some([false, false]));
    harness.frame(build);

    let item = harness.center("ball");
    harness.page.page().pointer_move(item);
    assert_eq!(harness.frame(build), Some([false, false]), "hovering an item leaves the menu open");
    assert!(harness.frame(build).is_some());
    harness.click("ball");
    assert_eq!(harness.frame(build), Some([false, true]));
    assert_eq!(harness.frame(build), None, "choosing an item closes the menu");
}

#[test]
fn a_rejected_number_stays_with_its_message_until_repaired_or_reverted() {
    let mut harness = Harness::new();
    let mut size = 2.0;
    let mut frame = |harness: &mut Harness| {
        let edit = harness.frame(|ui, fields| PageNumber::new("size", &mut size).range(0.0, 10.0).show(ui, fields));
        (edit, size)
    };
    frame(&mut harness);
    let enter = |harness: &mut Harness, text: &str| {
        harness.click("size");
        let page = harness.page.page();
        page.press_key("a", CONTROL);
        page.type_text(text);
        page.press_key("Enter", PageModifiers::NONE);
    };

    enter(&mut harness, "nope");
    assert_eq!(frame(&mut harness).1, 2.0, "text that is no number never reaches the value");
    assert!(harness.page.fields().has_rejected() && harness.page.fields().require_valid().is_err());

    enter(&mut harness, "4");
    let (edit, value) = frame(&mut harness);
    assert!(edit.changed && edit.committed());
    assert_eq!(value, 4.0);
    assert!(!harness.page.fields().has_rejected());

    // Another document's field of the same name has drafts of its own.
    enter(&mut harness, "bad");
    frame(&mut harness);
    harness.page.fields().set_scope("other");
    assert!(!harness.page.fields().has_rejected());
    harness.page.fields().set_scope("");
    assert!(harness.page.fields().has_rejected());
    harness.page.fields().discard("size");
    assert!(!harness.page.fields().has_rejected());
}

#[test]
fn a_slider_drag_changes_the_value_live_and_commits_once() {
    let mut harness = Harness::new();
    let mut size = 0.0;
    let mut frame = |harness: &mut Harness| {
        let edit = harness.frame(|ui, fields| PageNumber::new("size", &mut size).range(0.0, 10.0).show(ui, fields));
        (edit, size)
    };
    frame(&mut harness);
    harness.press("size:slider");
    let (edit, middle) = frame(&mut harness);
    assert!(edit.changed && !edit.committed(), "the value follows the drag");
    assert!(middle > 3.0 && middle < 7.0, "{middle}");

    let track = harness.page.rect("size:slider").unwrap();
    let end = Vec2::new(track.max.x + 40.0, track.center().y);
    harness.page.page().pointer_move(end);
    let (edit, value) = frame(&mut harness);
    assert!(edit.changed && !edit.committed());
    assert_eq!(value, 10.0);
    harness.page.page().pointer_release(end);
    assert!(frame(&mut harness).0.committed(), "letting go ends the edit");
    assert!(!frame(&mut harness).0.committed());
}

#[test]
fn a_popover_keeps_open_for_its_own_controls_and_closes_on_escape_or_a_press_outside() {
    let mut harness = Harness::new();
    let mut shown = false;
    let mut frame = |harness: &mut Harness| {
        let open = harness.frame(|ui, fields| {
            Action::new("other", "Other").show(ui);
            popover(ui, fields, Action::new("view", "View"), |ui, _| checkbox(ui, "grid", "Grid", &mut shown)).is_some()
        });
        (open, shown)
    };
    frame(&mut harness);
    harness.click("view");
    assert_eq!(frame(&mut harness), (true, false));
    harness.click("grid");
    assert_eq!(frame(&mut harness), (true, true), "its own controls leave it open");
    harness.page.page().press_key("Escape", PageModifiers::NONE);
    frame(&mut harness);
    assert!(!frame(&mut harness).0);

    harness.click("view");
    assert!(frame(&mut harness).0);
    harness.click("other");
    frame(&mut harness);
    assert!(!frame(&mut harness).0, "a press elsewhere closes it");
}

#[test]
fn a_document_picture_is_read_once_and_dropped_when_it_no_longer_shows() {
    let mut harness = Harness::new();
    let mut reads = 0;
    let mut show = |harness: &mut Harness, visible: bool| {
        harness.frame(|ui, fields| {
            let picture = visible.then(|| {
                fields.image(ui, "checker", || {
                    reads += 1;
                    Some(PIXEL_PNG.to_vec())
                })
            });
            picture.flatten().map(str::to_owned)
        })
    };
    let address = show(&mut harness, true).expect("the picture is readable");
    assert_eq!(show(&mut harness, true), Some(address));

    // A closed tab stops asking for its pictures, so showing one again reads it again.
    show(&mut harness, false);
    show(&mut harness, false);
    show(&mut harness, true);
    assert_eq!(reads, 2);

    assert_eq!(harness.frame(|ui, fields| fields.image(ui, "broken", || None).map(str::to_owned)), None);
}
