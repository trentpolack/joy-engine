// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use super::*;

#[test]
fn the_first_press_keeps_the_pointer_until_every_button_is_up() {
    let mut pointer = PointerOwner::default();
    assert_eq!(pointer.press(false), PointerLayer::Beneath);
    assert_eq!(pointer.press(true), PointerLayer::Beneath, "a second button joins the gesture under way");
    assert_eq!(pointer.release(), PointerLayer::Beneath);
    assert_eq!(pointer.owner(), Some(PointerLayer::Beneath));
    assert_eq!(pointer.release(), PointerLayer::Beneath);
    assert_eq!(pointer.owner(), None);

    assert_eq!(pointer.press(true), PointerLayer::Page);
    assert_eq!(pointer.release(), PointerLayer::Page);
    assert_eq!(pointer.release(), PointerLayer::Beneath, "a stray release reaches gameplay");
}
