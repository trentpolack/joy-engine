// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Material Lab's UI: the node library, graph, preview, and inspector around one document ([`editor::MaterialEditor`]),
//! its dialogs, and the background work that keeps them current, all built from page controls. The renderer's picture
//! shows through the preview's element. The window around it, and the files, belong to the tool (`tool`), because Joy
//! Editor owns them when it hosts one.

pub mod background_work;
mod dialogs;
pub mod editor;
pub mod evaluation;
pub mod export_dialog;
pub mod host;
pub mod preview_panel;
mod script_panel;
mod settings_panel;

pub use settings_panel::NAME_FIELD;

/// A message that stays in the status bar until it is dismissed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    /// Something needs the author's attention, rather than having just happened.
    pub warning: bool,
}

impl Notice {
    pub fn new(text: impl Into<String>, warning: bool) -> Self {
        Notice {
            text: text.into(),
            warning,
        }
    }

    pub fn info(text: impl Into<String>) -> Self {
        Self::new(text, false)
    }

    pub fn warning(text: impl Into<String>) -> Self {
        Self::new(text, true)
    }
}
