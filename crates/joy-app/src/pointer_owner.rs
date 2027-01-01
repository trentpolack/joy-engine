// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Which layer a mouse gesture belongs to when an app's page is drawn over its egui areas.
//!
//! The layer that takes the first button down keeps the pointer until the last button comes up, so orbiting a viewport
//! carries on across a panel, and dragging a panel's slider carries on across the viewport.

/// A layer that can hold the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PointerLayer {
    /// The app's page.
    Page,
    /// Everything under the page: egui areas and gameplay.
    Beneath,
}

/// Tracks the layer holding the pointer.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PointerOwner {
    owner: Option<PointerLayer>,
    buttons_down: u8,
}

impl PointerOwner {
    /// The layer whose press holds the pointer, or `None` while no button is down.
    pub(crate) fn owner(self) -> Option<PointerLayer> {
        self.owner
    }

    /// Record a button going down that `page_took` or left; returns the layer the press belongs to.
    pub(crate) fn press(&mut self, page_took: bool) -> PointerLayer {
        self.buttons_down = self.buttons_down.saturating_add(1);
        let pressed = if page_took { PointerLayer::Page } else { PointerLayer::Beneath };
        *self.owner.get_or_insert(pressed)
    }

    /// Record a button coming up; returns the layer that should hear it.
    pub(crate) fn release(&mut self) -> PointerLayer {
        let owner = self.owner.unwrap_or(PointerLayer::Beneath);
        self.buttons_down = self.buttons_down.saturating_sub(1);
        if self.buttons_down == 0 {
            self.owner = None;
        }
        owner
    }
}

#[cfg(test)]
#[path = "pointer_owner.test.rs"]
mod tests;
