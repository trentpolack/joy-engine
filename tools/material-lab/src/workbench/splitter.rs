// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The bar between the preview and the inspector: drag it, move it with Up and Down, or double-click it to put it back.

use joy_engine::development::page::{
    self,
    PageFields,
    PageUi,
};
use joy_engine::egui::Rect;
use joy_engine::game_ui::{
    PageEventKind,
    PageKey,
};
use std::ops::RangeInclusive;

/// How much of the column an arrow key moves.
const KEY_STEP: f32 = 0.04;

/// How a column's height is shared between what is above the bar and what is below it.
pub struct Splitter {
    share: f32,
    home: f32,
    range: RangeInclusive<f32>,
    /// The column, as last drawn.
    area: Option<Rect>,
    dragging: bool,
}

impl Splitter {
    /// A bar at `share` of the height, held to `range`; a double click puts it at `home`.
    pub fn new(share: f32, home: f32, range: RangeInclusive<f32>) -> Self {
        Splitter {
            share: share.clamp(*range.start(), *range.end()),
            home,
            range,
            area: None,
            dragging: false,
        }
    }

    /// The upper part's share of the height.
    pub fn share(&self) -> f32 {
        self.share
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    /// Where the column is, in logical points.
    pub fn set_area(&mut self, area: Option<Rect>) {
        self.area = area;
    }

    /// Build the bar, called `name`, and follow the author's moves.
    pub fn build(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, name: &str) {
        let (bar, ()) = page::element(ui, "div", "divider material-splitter", name, |_| {});
        let node = bar.node();
        for (attribute, value) in
            [("role", "separator"), ("aria-orientation", "horizontal"), ("tabindex", "0"), ("navkeys", "app")]
        {
            page::set_attribute(ui, node, attribute, Some(value));
        }
        for event in fields.events_on(ui, node) {
            match event.kind {
                PageEventKind::Press {
                    ..
                } => {
                    if fields.is_double_press(name, ui.document().time()) {
                        self.share = self.home;
                    }
                    self.dragging = true;
                }
                PageEventKind::Drag {
                    y,
                    ..
                } => {
                    if let Some(area) = self.area.filter(Rect::is_positive) {
                        self.move_to((y - area.top()) / area.height());
                    }
                }
                PageEventKind::Release => self.dragging = false,
                PageEventKind::Key {
                    key: PageKey::Up,
                    ..
                } => self.move_to(self.share - KEY_STEP),
                PageEventKind::Key {
                    key: PageKey::Down,
                    ..
                } => self.move_to(self.share + KEY_STEP),
                _ => {}
            }
        }
    }

    fn move_to(&mut self, share: f32) {
        self.share = share.clamp(*self.range.start(), *self.range.end());
    }
}
