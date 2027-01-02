// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The script editor's own undo history: the changes an author made to one script, grouped the way they think of them
//! (a run of typing, a run of deleting, or one command). Positions are bytes.

use std::ops::Range;

/// Most undo steps kept.
const CAPACITY: usize = 500;

/// A pause this long between keys, in seconds, starts another step.
const PAUSE_SECONDS: f64 = 1.0;

/// A selection: the end that stays put and the end that moves (the caret).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Selection {
    pub anchor: usize,
    pub caret: usize,
}

impl Selection {
    pub fn at(caret: usize) -> Self {
        Self {
            anchor: caret,
            caret,
        }
    }

    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    pub fn is_empty(self) -> bool {
        self.anchor == self.caret
    }
}

/// One replacement in the script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Change {
    pub at: usize,
    pub removed: String,
    pub inserted: String,
    /// The selection before and after it.
    pub before: Selection,
    pub after: Selection,
}

impl Change {
    /// What turned `old` into `new`, as one replacement; `None` when they are equal.
    pub fn between(old: &str, new: &str, before: Selection, after: Selection) -> Option<Self> {
        if old == new {
            return None;
        }
        let mut prefix = old.bytes().zip(new.bytes()).take_while(|(old, new)| old == new).count();
        while !old.is_char_boundary(prefix) || !new.is_char_boundary(prefix) {
            prefix -= 1;
        }
        let room = old.len().min(new.len()) - prefix;
        let pairs = old.bytes().rev().zip(new.bytes().rev());
        let mut suffix = pairs.take(room).take_while(|(old, new)| old == new).count();
        while !old.is_char_boundary(old.len() - suffix) || !new.is_char_boundary(new.len() - suffix) {
            suffix -= 1;
        }
        Some(Self {
            at: prefix,
            removed: old[prefix..(old.len() - suffix)].to_owned(),
            inserted: new[prefix..(new.len() - suffix)].to_owned(),
            before,
            after,
        })
    }

    /// Add `next` to this change when both are part of one run of typing or deleting.
    fn absorb(&mut self, next: &Self) -> bool {
        let end = self.at + self.inserted.len();
        let typing = next.removed.is_empty() && !self.inserted.is_empty() && (next.at == end);
        if typing {
            // Each word is a step of its own, and so is each line.
            let starts_word =
                self.inserted.ends_with(char::is_whitespace) && !next.inserted.starts_with(char::is_whitespace);
            if starts_word || next.inserted.contains('\n') || self.inserted.contains('\n') {
                return false;
            }
            self.inserted.push_str(&next.inserted);
            self.after = next.after;
            return true;
        }

        let deleting = self.inserted.is_empty() && next.inserted.is_empty();
        if deleting && ((next.at + next.removed.len()) == self.at) {
            // Backspace.
            self.removed.insert_str(0, &next.removed);
            self.at = next.at;
        } else if deleting && (next.at == self.at) {
            self.removed.push_str(&next.removed);
        } else {
            return false;
        }
        self.after = next.after;
        true
    }
}

/// The steps an author can undo and redo.
#[derive(Clone, Debug, Default)]
pub(super) struct History {
    undo: Vec<Change>,
    redo: Vec<Change>,
    /// When the last step last grew, in seconds, while typing can still join it.
    open: Option<f64>,
}

impl History {
    /// Record `change`, made at `now` (seconds). `typed` changes can join the last step.
    pub fn record(&mut self, change: Change, now: f64, typed: bool) {
        self.redo.clear();
        let joins = typed && self.open.is_some_and(|last| (now - last) < PAUSE_SECONDS);
        self.open = typed.then_some(now);
        if joins && self.undo.last_mut().is_some_and(|last| last.absorb(&change)) {
            return;
        }
        if self.undo.len() == CAPACITY {
            self.undo.remove(0);
        }
        self.undo.push(change);
    }

    /// End the last step, so the next change is another.
    pub fn close(&mut self) {
        self.open = None;
    }

    /// Take the last step back; the caller puts `removed` back in place of `inserted`.
    pub fn undo(&mut self) -> Option<Change> {
        self.close();
        let change = self.undo.pop()?;
        self.redo.push(change.clone());
        Some(change)
    }

    /// Make the last undone step again.
    pub fn redo(&mut self) -> Option<Change> {
        self.close();
        let change = self.redo.pop()?;
        self.undo.push(change.clone());
        Some(change)
    }
}
