// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Recovery of unsaved work: a copy of the document in the tool's storage, written a moment after each edit and dropped
//! once the work is saved or given up. Only the standalone tool keeps one; Joy Editor owns the files of what it hosts.

use joy_engine::runtime::Storage;
use std::time::{
    Duration,
    Instant,
};

/// Storage key of the recovered document. Stable, so drafts keep loading.
const RECOVERY_STORAGE_KEY: &str = "joy.material-lab.recovery.v1";

/// How long after the last edit the copy is written.
const WRITE_DELAY: Duration = Duration::from_secs(1);

/// The stored copy of unsaved work.
pub struct Recovery {
    storage: Storage,
    /// When the next copy is written, if the document changed since the last.
    due: Option<Instant>,
    warning: Option<String>,
}

impl Recovery {
    pub fn new(storage: Storage) -> Self {
        Recovery {
            storage,
            due: None,
            warning: None,
        }
    }

    /// The document left unsaved last time, as text.
    pub fn read(&self) -> Option<String> {
        self.storage.load(RECOVERY_STORAGE_KEY).ok().flatten()
    }

    /// The document changed: write it once edits pause.
    pub fn document_changed(&mut self) {
        self.due = Some(Instant::now() + WRITE_DELAY);
    }

    /// Write the document when it is due. `serialize` runs only then.
    pub fn update(&mut self, serialize: impl FnOnce() -> String) {
        if self.due.is_some_and(|due| Instant::now() >= due) {
            self.write(&serialize());
        }
    }

    /// Write the document now.
    pub fn write(&mut self, text: &str) {
        self.due = None;
        let written = self.storage.save(RECOVERY_STORAGE_KEY, text);
        self.warning = written.err().map(|error| format!("Unsaved work isn't being recovered: {error}"));
    }

    /// Nothing is unsaved any more.
    pub fn clear(&mut self) {
        self.due = None;
        self.warning = None;
        // A copy that can't be removed is only offered again.
        let _ = self.storage.remove(RECOVERY_STORAGE_KEY);
    }

    /// Why unsaved work wouldn't survive, if it wouldn't.
    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }
}
