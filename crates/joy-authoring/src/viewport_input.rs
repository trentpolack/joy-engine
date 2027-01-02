// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Viewports in editors: an element of the page that the renderer's picture shows through, and the camera gestures over
//! it. One captured drag orbits with the primary button and pans with Shift or any other button; the wheel zooms; a press
//! without movement clicks; and F frames, 0 resets, and the arrows orbit while the viewport has the keyboard, which a
//! press on it gives it.
//!
//! The reader owns only the gesture in progress; cameras and authored state stay with the caller, which maps the
//! reported actions onto its camera.

use std::cell::RefCell;
use std::rc::Rc;

use egui::{
    Pos2,
    Rect,
    Vec2,
    pos2,
};
use joy_game_ui::{
    PageButton,
    PageDocument,
    PageKeyEvent,
    PageModifiers,
    PageSurface,
    PageUi,
    SurfaceEvent,
};

use crate::page::{
    self,
    DOUBLE_CLICK_DISTANCE,
    DOUBLE_CLICK_SECONDS,
    DRAG_THRESHOLD,
    PageFields,
};

/// What a drag does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewportGesture {
    /// Primary-button drag without Shift: orbit.
    Orbit,
    /// Shift + primary drag, or a secondary or middle drag: pan.
    Pan,
}

/// A viewport keyboard shortcut (pressed without modifiers while the viewport has the keyboard).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewportShortcut {
    /// F: frame the content.
    Frame,
    /// 0: reset the camera.
    Reset,
    /// Arrow left.
    Left,
    /// Arrow right.
    Right,
    /// Arrow up.
    Up,
    /// Arrow down.
    Down,
}

impl ViewportShortcut {
    /// The shortcut for a key going down, if it is one. Frame and reset ignore auto-repeat; arrows keep orbiting while
    /// held.
    fn from_key(key: &PageKeyEvent<'_>) -> Option<Self> {
        if !key.down || (key.mods != PageModifiers::NONE) {
            return None;
        }
        match key.key {
            "f" | "F" if !key.repeat => Some(Self::Frame),
            "0" if !key.repeat => Some(Self::Reset),
            "ArrowLeft" => Some(Self::Left),
            "ArrowRight" => Some(Self::Right),
            "ArrowUp" => Some(Self::Up),
            "ArrowDown" => Some(Self::Down),
            _ => None,
        }
    }
}

/// What the author did in a viewport since the last frame. Positions are on the page, in logical pixels.
#[derive(Clone, Debug, Default)]
pub struct ViewportActions {
    /// Where the viewport was last drawn; `None` until the page has been laid out with it.
    pub rect: Option<Rect>,
    /// The captured drag's mode and how far it moved, in logical pixels.
    pub drag: Option<(ViewportGesture, Vec2)>,
    /// Wheel movement in page pixels; positive (the DOM `deltaY` sign) when scrolling toward the author, zooming out.
    pub zoom: f32,
    /// Shortcuts pressed, in order.
    pub shortcuts: Vec<ViewportShortcut>,
    /// A primary click without modifiers or movement.
    pub click: Option<Pos2>,
    /// The click was the second of a double click.
    pub double_clicked: bool,
}

/// One viewport of an editor and the gesture in progress over it.
#[derive(Default)]
pub struct ViewportInput {
    heard: Rc<RefCell<ViewportEvents>>,
    press: Option<Press>,
    /// Where and when the last click was, in the page's seconds.
    last_click: Option<(Pos2, f64)>,
}

/// A button held down in the viewport.
#[derive(Clone, Copy, Debug)]
struct Press {
    button: PageButton,
    gesture: ViewportGesture,
    origin: Pos2,
    /// Where the pointer was last.
    at: Pos2,
    /// No modifier keys were held.
    plain: bool,
    /// It moved far enough to be a drag.
    dragged: bool,
}

/// Input over the viewport that it has not acted on yet.
#[derive(Debug, Default)]
struct ViewportEvents(Vec<ViewportEvent>);

#[derive(Clone, Copy, Debug)]
enum ViewportEvent {
    Move(Pos2),
    Press { at: Pos2, button: PageButton, modifiers: PageModifiers },
    Release { at: Pos2, button: PageButton },
    Wheel(f32),
    Shortcut(ViewportShortcut),
    Cancel,
}

impl PageSurface for ViewportEvents {
    fn input(&mut self, _page: &mut PageDocument, event: &SurfaceEvent<'_>) -> bool {
        self.0.push(match *event {
            SurfaceEvent::Move {
                at,
            } => ViewportEvent::Move(pos2(at.x, at.y)),
            SurfaceEvent::Press {
                at,
                button,
                modifiers,
            } => ViewportEvent::Press {
                at: pos2(at.x, at.y),
                button,
                modifiers,
            },
            SurfaceEvent::Release {
                at,
                button,
                ..
            } => ViewportEvent::Release {
                at: pos2(at.x, at.y),
                button,
            },
            // With Ctrl or ⌘ held it is the browser's or the system's zoom.
            SurfaceEvent::Wheel {
                delta,
                modifiers,
                ..
            } if !modifiers.ctrl && !modifiers.meta => ViewportEvent::Wheel(delta.y),
            SurfaceEvent::Key(key) => match ViewportShortcut::from_key(key) {
                Some(shortcut) => ViewportEvent::Shortcut(shortcut),
                None => return false,
            },
            SurfaceEvent::Cancel => ViewportEvent::Cancel,
            _ => return false,
        });
        true
    }
}

impl ViewportInput {
    /// Build the viewport as the element called `name`, filling the space its parent gives it, and report what the author
    /// did over it since the last frame. What is built after it in the same parent can lie over it.
    pub fn build(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, name: &str) -> ViewportActions {
        let (viewport, ()) = page::element(ui, "div", "viewport", name, |_| {});
        let node = viewport.node();
        for (attribute, value) in [("tabindex", "0"), ("role", "application"), ("aria-label", "Viewport")] {
            page::set_attribute(ui, node, attribute, Some(value));
        }
        fields.add_surface(node, self.heard.clone());

        let now = ui.document().time();
        let mut actions = ViewportActions {
            rect: page::drawn_rect(ui, node).filter(Rect::is_positive),
            ..ViewportActions::default()
        };
        let events = std::mem::take(&mut self.heard.borrow_mut().0);
        for event in events {
            self.take_event(event, now, &mut actions);
        }
        actions
    }

    fn take_event(&mut self, event: ViewportEvent, now: f64, actions: &mut ViewportActions) {
        match event {
            ViewportEvent::Move(at) => self.pointer_moved(at, actions),
            ViewportEvent::Press {
                at,
                button,
                modifiers,
            } => {
                // The gesture is fixed when the drag begins, and one button makes it.
                let orbits = (button == PageButton::Primary) && !modifiers.shift;
                self.press.get_or_insert(Press {
                    button,
                    gesture: if orbits { ViewportGesture::Orbit } else { ViewportGesture::Pan },
                    origin: at,
                    at,
                    plain: modifiers == PageModifiers::NONE,
                    dragged: false,
                });
            }
            ViewportEvent::Release {
                at,
                button,
            } => {
                self.pointer_moved(at, actions);
                let released = self.press.take_if(|press| press.button == button);
                let clicked = |press: &Press| !press.dragged && press.plain && (button == PageButton::Primary);
                let Some(press) = released.filter(clicked) else {
                    return;
                };
                let doubles = |(last, time): (Pos2, f64)| {
                    ((now - time) < DOUBLE_CLICK_SECONDS) && (last.distance(press.origin) < DOUBLE_CLICK_DISTANCE)
                };
                actions.click = Some(press.origin);
                actions.double_clicked = self.last_click.take().is_some_and(doubles);
                if !actions.double_clicked {
                    self.last_click = Some((press.origin, now));
                }
            }
            ViewportEvent::Wheel(delta) => actions.zoom += delta,
            ViewportEvent::Shortcut(shortcut) => actions.shortcuts.push(shortcut),
            ViewportEvent::Cancel => self.press = None,
        }
    }

    fn pointer_moved(&mut self, at: Pos2, actions: &mut ViewportActions) {
        let Some(press) = &mut self.press else {
            return;
        };
        if !press.dragged && (press.origin.distance(at) < DRAG_THRESHOLD) {
            return;
        }
        press.dragged = true;
        let moved = at - std::mem::replace(&mut press.at, at);
        if moved == Vec2::ZERO {
            return;
        }
        // Two drags in one frame are rare; the later one's mode stands for both.
        let before = actions.drag.map_or(Vec2::ZERO, |(_, before)| before);
        actions.drag = Some((press.gesture, before + moved));
    }
}

#[cfg(test)]
#[path = "viewport_input.test.rs"]
mod tests;
