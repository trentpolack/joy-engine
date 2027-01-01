// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! What every authoring host's chrome says the same way: a document's type glyph and tool name, how a status reads, and
//! the saved theme. The chrome itself is built on the page (see [`page`](crate::page)).

use joy_storage::Storage;

/// The short type glyph shown before a document's name in its tab (`F`, `M`, `FX`, `L`, `O`), from its file extension.
pub fn document_glyph(path: &str) -> &'static str {
    let extension = path.rsplit('.').next().unwrap_or_default();
    match extension {
        "form" | "forminst" => "F",
        "materiallab" => "M",
        "joyfx" => "FX",
        "joylevel" => "L",
        "joyobject" => "O",
        "joyproject" => "P",
        _ => "·",
    }
}

/// The tool name a document opens in, shown in the toolbar (`FORM`, `MATERIAL`, `JOYFX`, `LEVEL`, `OBJECT`,
/// `SOURCE`).
pub fn document_tool_name(path: &str) -> &'static str {
    let extension = path.rsplit('.').next().unwrap_or_default();
    match extension {
        "form" | "forminst" => "FORM",
        "materiallab" => "MATERIAL",
        "joyfx" => "JOYFX",
        "joylevel" => "LEVEL",
        "joyobject" => "OBJECT",
        _ => "SOURCE",
    }
}

/// How a status label reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusTone {
    /// Everything is current (saved, preview up to date).
    Good,
    /// Something waits on the author (unsaved edits, a stale preview).
    Pending,
    /// Something needs attention (a disk conflict, a failed build).
    Problem,
    /// Informational.
    Quiet,
}

/// Storage key of the editors' chosen palette (its name), shared by Joy Editor and the standalone tool editors.
pub const THEME_STORAGE_KEY: &str = "joy.editor.theme";

/// Apply the saved palette from `storage` (Joy when none is saved or storage is unavailable) and the editor look.
/// Call once, during an editor's first UI pass.
pub fn restore_theme(context: &egui::Context, storage: Option<&Storage>) {
    let saved = storage.and_then(|storage| storage.load(THEME_STORAGE_KEY).ok().flatten());
    let palette = saved.as_deref().and_then(joy_ui::theme::palette_named).unwrap_or(joy_ui::theme::palettes::JOY);
    joy_ui::theme::set_palette(context, palette);
}
