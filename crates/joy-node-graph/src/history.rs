// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use std::time::Duration;

use web_time::Instant;

/// One undo or redo step: the state to go back to, and what changed.
#[derive(Clone, Debug)]
struct Entry<S> {
    snapshot: S,
    label: String,
}

/// Snapshot undo and redo for any state that clones (a graph, or a graph with its settings and metadata).
///
/// Call [`History::record`] with the state *before* a change. Changes that share a coalescing key within the coalescing
/// window fold into one step, so a slider drag or a node drag undoes in one go.
#[derive(Clone, Debug)]
pub struct History<S> {
    undo_stack: Vec<Entry<S>>,
    redo_stack: Vec<Entry<S>>,
    limit: usize,
    coalesce: Duration,
    // The last recorded change, for coalescing.
    last_key: Option<String>,
    last_time: Option<Instant>,
}

impl<S: Clone> Default for History<S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S: Clone> History<S> {
    /// 200 steps, coalescing within 800 ms.
    pub fn new() -> Self {
        Self::with_limits(200, Duration::from_millis(800))
    }

    /// A history of at most `limit` steps, in which edits sharing a key within `coalesce` of each other become one
    /// step.
    pub fn with_limits(limit: usize, coalesce: Duration) -> Self {
        History {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            limit,
            coalesce,
            last_key: None,
            last_time: None,
        }
    }

    /// Remembers `before` as the state to return to on undo. `label` is shown in Undo and Redo tooltips ("Move node");
    /// changes with the same `coalesce_key` in quick succession merge into one step.
    pub fn record(&mut self, before: &S, label: impl Into<String>, coalesce_key: Option<&str>) {
        self.record_at(before, label, coalesce_key, Instant::now());
    }

    /// [`History::record`] with the clock passed in, for tests.
    pub fn record_at(&mut self, before: &S, label: impl Into<String>, coalesce_key: Option<&str>, now: Instant) {
        let merge = coalesce_key.is_some()
            && coalesce_key == self.last_key.as_deref()
            && self.last_time.is_some_and(|last| now.saturating_duration_since(last) <= self.coalesce)
            && !self.undo_stack.is_empty();
        self.last_key = coalesce_key.map(str::to_owned);
        self.last_time = Some(now);
        self.redo_stack.clear();
        if merge {
            return;
        }
        self.undo_stack.push(Entry {
            snapshot: before.clone(),
            label: label.into(),
        });
        if self.undo_stack.len() > self.limit {
            self.undo_stack.remove(0);
        }
    }

    /// Stops the current change from merging with the next one (pointer up).
    pub fn break_coalescing(&mut self) {
        self.last_key = None;
    }

    /// Steps back: the state to restore, or `None` when there's nothing to undo. `current` is kept for redo.
    pub fn undo(&mut self, current: &S) -> Option<S> {
        let entry = self.undo_stack.pop()?;
        self.redo_stack.push(Entry {
            snapshot: current.clone(),
            label: entry.label,
        });
        self.last_key = None;
        Some(entry.snapshot)
    }

    /// Steps forward again after an undo. `current` is kept for undo.
    pub fn redo(&mut self, current: &S) -> Option<S> {
        let entry = self.redo_stack.pop()?;
        self.undo_stack.push(Entry {
            snapshot: current.clone(),
            label: entry.label,
        });
        self.last_key = None;
        Some(entry.snapshot)
    }

    /// What the next undo would take back.
    pub fn undo_label(&self) -> Option<&str> {
        self.undo_stack.last().map(|entry| entry.label.as_str())
    }

    /// What the next redo would bring back.
    pub fn redo_label(&self) -> Option<&str> {
        self.redo_stack.last().map(|entry| entry.label.as_str())
    }

    /// Forget every step, as when another document opens.
    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.last_key = None;
    }
}
