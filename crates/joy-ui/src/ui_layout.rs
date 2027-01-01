// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Where egui content goes inside an interface laid out elsewhere: an editor page leaves a slot for a canvas or a script
//! editor, and [`show_region`] fills it. Coordinates are logical points.

use egui::{
    InnerResponse,
    Rect,
    Ui,
    UiBuilder,
};

/// Draw egui content inside `rect`, clipping paint and hit tests to the parent and region.
///
/// `id_salt` must identify the region uniquely within its parent, independent of its position or visible siblings.
/// The child inherits style and enabled state, uses top-down layout, and contributes its content size to the parent
/// (including scroll extents). Popups should use egui's popup/window layers, outside this clipped child.
pub fn show_region<R>(
    ui: &mut Ui,
    id_salt: impl egui::AsIdSalt,
    rect: Rect,
    contents: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    // An explicit parent-scoped ID also stabilizes auto-generated widget IDs when another pane is hidden.
    let id = ui.id().with(id_salt);
    ui.scope_builder(UiBuilder::new().id(id).max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)), |child| {
        child.set_clip_rect(child.clip_rect().intersect(rect));
        contents(child)
    })
}

#[cfg(test)]
#[path = "ui_layout.test.rs"]
mod tests;
