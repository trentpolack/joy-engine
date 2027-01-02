// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for `src/shortcut.rs`.

use joy_game_ui::PageModifiers;

use super::*;

fn pressed(key: &str, code: &str, modifiers: PageModifiers) -> UnusedKey {
    UnusedKey {
        key: key.to_owned(),
        code: code.to_owned(),
        modifiers,
    }
}

#[test]
fn shortcuts_need_their_modifiers_and_no_others() {
    let (save, save_as) = (Shortcut::command("s"), Shortcut::command("s").with_shift());
    let shifted = PageModifiers::CTRL | PageModifiers::SHIFT;
    assert!(
        save.matches(&pressed("s", "KeyS", PageModifiers::CTRL))
            && save.matches(&pressed("s", "KeyS", PageModifiers::META))
    );
    assert!(!save.matches(&pressed("S", "KeyS", shifted)) && save_as.matches(&pressed("S", "KeyS", shifted)));
    assert!(!save.matches(&pressed("s", "KeyS", PageModifiers::NONE)));
    assert!(!Shortcut::new("F2").matches(&pressed("F2", "F2", PageModifiers::ALT)));
}

#[test]
fn shortcuts_follow_the_layout_and_fall_back_to_the_keys_place() {
    let save = Shortcut::command("s");
    // Dvorak types o where QWERTY has s, and Russian types ы.
    assert!(!save.matches(&pressed("o", "KeyS", PageModifiers::CTRL)));
    assert!(save.matches(&pressed("ы", "KeyS", PageModifiers::CTRL)));
    // Option and a digit type a symbol on a Mac.
    assert!(Shortcut::new("1").with_alt().matches(&pressed("¡", "Digit1", PageModifiers::ALT)));
}
