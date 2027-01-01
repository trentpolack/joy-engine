// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! What the editor still draws with egui: fixed regions in the slots its page leaves, and the names of the controls
//! in them.

use std::collections::HashMap;
use std::hash::Hash;

use joy_engine::egui::{
    self,
    Color32,
    Id,
    Order,
    Rect,
    Response,
    Ui,
    UiBuilder,
};

/// Named control rectangles from the latest frame, so tests (and accessibility tooling) can find controls by name.
#[derive(Clone, Debug, Default)]
pub struct ControlMap {
    rects: HashMap<String, Rect>,
}

impl ControlMap {
    /// Forget last frame's controls.
    pub fn clear(&mut self) {
        self.rects.clear();
    }

    /// Record a control's visible, interactive rectangle (clipped by scroll areas) under `name` and return the
    /// response unchanged.
    pub fn mark(&mut self, name: impl Into<String>, response: Response) -> Response {
        self.rects.insert(name.into(), response.interact_rect);
        response
    }

    /// Record a rectangle under `name`.
    pub fn insert(&mut self, name: impl Into<String>, rect: Rect) {
        self.rects.insert(name.into(), rect);
    }

    /// The rectangle of a named control, in logical points.
    pub fn get(&self, name: &str) -> Option<Rect> {
        self.rects.get(name).copied()
    }

    /// Every recorded name, sorted.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.rects.keys().cloned().collect();
        names.sort();
        names
    }
}

/// Show `add_contents` in a fixed window region filled with `fill`.
///
/// Regions are egui areas, so presses inside them belong to the editor and never reach a hosted tool's input; the area
/// between regions stays free for the tool.
pub fn region<R>(
    context: &egui::Context,
    id: impl Hash + std::fmt::Debug,
    rect: Rect,
    fill: Color32,
    order: Order,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    egui::Area::new(Id::new(id))
        .fixed_pos(rect.min)
        .order(order)
        .constrain(false)
        .movable(false)
        .show(context, |ui| {
            ui.set_min_size(rect.size());
            ui.set_max_size(rect.size());
            ui.set_clip_rect(rect);
            if fill != Color32::TRANSPARENT {
                ui.painter().rect_filled(rect, 0.0, fill);
            }
            ui.scope_builder(UiBuilder::new().max_rect(rect), add_contents).inner
        })
        .inner
}
