// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for `src/viewport_input.rs`.

use super::*;
use crate::page::EditorPage;
use egui::vec2;
use joy_core::math::Vec2 as PagePoint;

const WINDOW: PagePoint = PagePoint::new(400.0, 300.0);
const START: Pos2 = pos2(200.0, 150.0);

/// A viewport filling a page, with a button over its top left corner.
struct Harness {
    page: EditorPage,
    viewport: ViewportInput,
    time: f64,
}

impl Harness {
    fn new() -> Self {
        let mut harness = Self {
            page: EditorPage::new(&[]),
            viewport: ViewportInput::default(),
            time: 0.0,
        };
        harness.frame();
        harness
    }

    fn frame(&mut self) -> ViewportActions {
        self.time += 1.0 / 60.0;
        self.page.page().begin_frame(self.time);
        let viewport = &mut self.viewport;
        let actions = self.page.build(|ui, fields| {
            ui.style("position: absolute; inset: 0; display: flex");
            let (_, actions) = page::element(ui, "div", "", "stage", |ui| {
                let actions = viewport.build(ui, fields, "view");
                ui.style("position: absolute; left: 0; top: 0; pointer-events: auto");
                page::element(ui, "button", "", "over", |ui| ui.text("Over"));
                actions
            });
            actions
        });
        self.page.page().layout(WINDOW);
        actions
    }

    fn move_to(&mut self, at: Pos2) -> ViewportActions {
        self.page.page().pointer_move(PagePoint::new(at.x, at.y));
        self.frame()
    }

    fn press(&mut self, at: Pos2, button: PageButton) -> ViewportActions {
        self.page.page().button_press(PagePoint::new(at.x, at.y), button);
        self.frame()
    }

    fn release(&mut self, at: Pos2, button: PageButton) -> ViewportActions {
        self.page.page().button_release(PagePoint::new(at.x, at.y), button);
        self.frame()
    }
}

#[test]
fn drags_orbit_or_pan_and_go_on_past_the_edge() {
    let mut harness = Harness::new();
    harness.press(START, PageButton::Primary);
    let mut moved = Vec2::ZERO;
    for step in 1..=3 {
        let (gesture, delta) = harness.move_to(START + vec2(100.0 * step as f32, 0.0)).drag.expect("the drag moves");
        assert_eq!(gesture, ViewportGesture::Orbit);
        moved += delta;
    }
    assert_eq!(moved, vec2(300.0, 0.0), "the whole drag counts, also outside the window");
    let released = harness.release(START + vec2(300.0, 0.0), PageButton::Primary);
    assert!(released.click.is_none() && released.drag.is_none(), "a drag is not a click, and ends");

    // Another button, or Shift, pans.
    harness.press(START, PageButton::Secondary);
    let panned = harness.move_to(START + vec2(0.0, 20.0));
    assert_eq!(panned.drag, Some((ViewportGesture::Pan, vec2(0.0, 20.0))));
    harness.release(START + vec2(0.0, 20.0), PageButton::Secondary);
    harness.page.page().set_modifiers(PageModifiers::NONE.with_shift(true));
    harness.press(START, PageButton::Primary);
    assert_eq!(harness.move_to(START + vec2(9.0, 0.0)).drag.map(|(mode, _)| mode), Some(ViewportGesture::Pan));
    harness.release(START, PageButton::Primary);
}

#[test]
fn clicks_wheels_and_keys_reach_the_viewport_but_not_through_what_lies_over_it() {
    let mut harness = Harness::new();
    harness.press(START, PageButton::Primary);
    let clicked = harness.release(START + vec2(1.0, 0.0), PageButton::Primary);
    assert_eq!((clicked.click, clicked.double_clicked), (Some(START), false));
    harness.press(START, PageButton::Primary);
    assert!(harness.release(START, PageButton::Primary).double_clicked);

    // The press gave it the keyboard.
    for key in ["f", "ArrowLeft", "0"] {
        assert!(harness.page.page().press_key(key, PageModifiers::NONE));
    }
    assert!(!harness.page.page().press_key("x", PageModifiers::NONE), "other keys go on to the editor");
    assert!(harness.page.page().wheel(PagePoint::new(0.0, 32.0)));
    let actions = harness.frame();
    assert_eq!(actions.shortcuts, [ViewportShortcut::Frame, ViewportShortcut::Left, ViewportShortcut::Reset]);
    assert_eq!(actions.zoom, 32.0, "scrolling toward the author zooms out");

    let over = harness.page.rect("over").expect("the button is on the page").center();
    harness.move_to(over);
    harness.press(over, PageButton::Primary);
    harness.page.page().wheel(PagePoint::new(0.0, 32.0));
    let actions = harness.release(over, PageButton::Primary);
    assert!(actions.click.is_none() && (actions.zoom == 0.0), "{actions:?}");
}
