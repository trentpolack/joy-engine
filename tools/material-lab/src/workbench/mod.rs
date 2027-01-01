// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Material Lab's UI: the node library, graph, preview, and inspector around one document ([`editor::MaterialEditor`]),
//! its dialogs, and the background work that keeps them current. Panels and dialogs are page controls; the graph, the
//! script source, and the preview draw with egui or the renderer, in slots the page leaves. The window around it, and the files, belong to the
//! tool (`tool`), because Joy Editor owns them when it hosts one.

pub mod background_work;
mod dialogs;
pub mod editor;
pub mod evaluation;
pub mod export_dialog;
pub mod host;
pub mod preview_panel;
mod script_panel;
mod settings_panel;
mod splitter;

pub use settings_panel::NAME_FIELD;

use joy_engine::development::page::{
    self,
    PageUi,
};

/// A drop-down called `name` of `options`, by their titles.
fn title_menu<T: Copy + PartialEq>(
    ui: &mut PageUi<'_>,
    name: &str,
    current: &mut T,
    options: &[T],
    title: impl Fn(T) -> String,
) {
    let titles: Vec<String> = options.iter().map(|option| title(*option)).collect();
    let shown = title(*current);
    let choices = titles.iter().map(|title| (title.as_str(), title.as_str()));
    let chosen = page::choice(ui, name, &shown, choices);
    if let Some(index) = chosen.and_then(|chosen| titles.iter().position(|title| title == chosen)) {
        *current = options[index];
    }
}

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
