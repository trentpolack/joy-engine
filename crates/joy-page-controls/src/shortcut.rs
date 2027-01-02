// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Keyboard shortcuts: the keys an application acts on itself, after everything on its page has passed on them.

use std::fmt;

use joy_game_ui::{
    PageKeyEvent,
    UnusedKey,
};
use joy_ui::is_apple_platform;

/// A key with the modifier keys it needs, such as Ctrl+Shift+S. [`PageFields::take_shortcut`] tells whether it was
/// pressed, and its text is the way menus and tips write it.
///
/// Ctrl and ⌘ both count as the command key, as they do in a page's text fields. The other modifiers must match exactly,
/// so Ctrl+S is not pressed by Ctrl+Shift+S.
///
/// [`PageFields::take_shortcut`]: crate::PageFields::take_shortcut
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    key: &'static str,
    command: bool,
    shift: bool,
    alt: bool,
}

impl Shortcut {
    /// Saves the open document.
    pub const SAVE: Self = Self::command("s");
    /// Opens a document or project.
    pub const OPEN: Self = Self::command("o");
    /// Runs the script, or applies the edits, at once.
    pub const RUN: Self = Self::command("Enter");

    /// `key` alone, by the name browsers give it: `"s"`, `"Enter"`, `"Escape"`, `"F2"`, or `" "`.
    pub const fn new(key: &'static str) -> Self {
        Self {
            key,
            command: false,
            shift: false,
            alt: false,
        }
    }

    /// `key` with Ctrl, or ⌘ on Apple platforms.
    pub const fn command(key: &'static str) -> Self {
        Self {
            command: true,
            ..Self::new(key)
        }
    }

    /// The same with Shift held too.
    pub const fn with_shift(self) -> Self {
        Self {
            shift: true,
            ..self
        }
    }

    /// The same with Alt (⌥) held too.
    pub const fn with_alt(self) -> Self {
        Self {
            alt: true,
            ..self
        }
    }

    /// Whether pressing `pressed` is this shortcut. Letters go by what the layout types, and by the key's place on
    /// layouts that type another script.
    pub fn matches(&self, pressed: &UnusedKey) -> bool {
        let held = pressed.modifiers;
        let modifiers = ((held.ctrl || held.meta) == self.command)
            && (held.shift == self.shift)
            && (held.alt == self.alt)
            && !held.alt_graph;
        modifiers && (self.key.eq_ignore_ascii_case(&pressed.key) || self.matches_place(pressed))
    }

    /// Whether the key is this shortcut's letter or digit by its place, when what it typed is something else: another
    /// script's letter, or what Alt and a digit type.
    fn matches_place(&self, pressed: &UnusedKey) -> bool {
        let latin = latin_letter(&pressed.key, &pressed.code);
        let digit = pressed.code.strip_prefix("Digit").filter(|_| self.alt);
        latin.is_some_and(|letter| self.key.len() == 1 && self.key.eq_ignore_ascii_case(&letter.to_string()))
            || digit == Some(self.key)
    }
}

/// As the platform's menus write it: `Ctrl+Shift+S`, or `⇧⌘S` on Apple platforms.
impl fmt::Display for Shortcut {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (names, separator) =
            if is_apple_platform() { (["⌥", "⇧", "⌘"], "") } else { (["Alt", "Shift", "Ctrl"], "+") };
        let held = [(self.alt, names[0]), (self.shift, names[1]), (self.command, names[2])];
        // Ctrl comes first elsewhere, and ⌘ last on Apple platforms.
        let in_order: Vec<_> =
            if separator.is_empty() { held.into_iter().collect() } else { held.into_iter().rev().collect() };
        for (_, name) in in_order.into_iter().filter(|(held, _)| *held) {
            write!(formatter, "{name}{separator}")?;
        }
        match self.key {
            " " => formatter.write_str("Space"),
            letter if letter.len() == 1 => formatter.write_str(&letter.to_uppercase()),
            name => formatter.write_str(name),
        }
    }
}

/// A step through an undo history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryStep {
    /// Ctrl+Z, or ⌘Z on Apple platforms.
    Undo,
    /// Ctrl+Shift+Z or Ctrl+Y, with ⌘ on Apple platforms.
    Redo,
}

impl HistoryStep {
    /// The shortcut to show for it.
    pub fn shortcut(self) -> Shortcut {
        match self {
            Self::Undo => UNDO,
            Self::Redo => REDO,
        }
    }
}

/// The keys of each step.
const UNDO: Shortcut = Shortcut::command("z");
const REDO: Shortcut = Shortcut::command("z").with_shift();
const REDO_ALTERNATIVE: Shortcut = Shortcut::command("y");

/// Remove `shortcut` from `keys`; returns whether it was among them.
pub(crate) fn take_shortcut(keys: &mut Vec<UnusedKey>, shortcut: Shortcut) -> bool {
    let before = keys.len();
    keys.retain(|key| !shortcut.matches(key));
    keys.len() != before
}

/// Remove the keys of a step through history from `keys`; returns the step.
pub(crate) fn take_history_step(keys: &mut Vec<UnusedKey>) -> Option<HistoryStep> {
    if take_shortcut(keys, UNDO) {
        return Some(HistoryStep::Undo);
    }
    let redo = take_shortcut(keys, REDO) || take_shortcut(keys, REDO_ALTERNATIVE);
    redo.then_some(HistoryStep::Redo)
}

/// The Latin letter of a key going down, for shortcuts that an element on the page handles itself: what the layout types,
/// or the key's place on layouts that type another script.
pub fn shortcut_letter(key: &PageKeyEvent<'_>) -> Option<char> {
    latin_letter(key.key, key.code)
}

fn latin_letter(key: &str, code: &str) -> Option<char> {
    let single = |text: &str| {
        let mut characters = text.chars();
        characters.next().filter(|letter| letter.is_ascii_alphabetic() && characters.next().is_none())
    };
    let letter = single(key).or_else(|| code.strip_prefix("Key").filter(|_| !key.is_ascii()).and_then(single))?;
    Some(letter.to_ascii_lowercase())
}

#[cfg(test)]
#[path = "shortcut.test.rs"]
mod tests;
