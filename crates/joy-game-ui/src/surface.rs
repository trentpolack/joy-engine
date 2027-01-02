// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Elements that read the pointer and keyboard themselves, such as a node graph's canvas.
//!
//! A page turns input into what its controls need: clicks, drags of the primary button, and typing. A canvas needs the
//! rest as well: every button, where the pointer hovers, which keys are held, and its own shortcuts. A [`PageSurface`]
//! hears all of it as it arrives, in order, however much one frame takes.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use joy_core::math::Vec2;
use ruin::Document;
use ruin::document::{
    Button,
    KeyEvent,
    Modifiers,
    NodeId,
    User,
};

/// Input over a [`PageSurface`]. Positions are in the page's logical pixels from its top left.
#[derive(Clone, Copy, Debug)]
pub enum SurfaceEvent<'a> {
    /// The pointer moved, hovering or with buttons held.
    Move {
        /// Where it is now.
        at: Vec2,
    },
    /// A button went down on the surface. It hears the pointer until every button is up, wherever that is.
    Press {
        /// Where the pointer is.
        at: Vec2,
        /// Which button.
        button: Button,
        /// The modifier keys held.
        modifiers: Modifiers,
    },
    /// A button that went down on the surface came up.
    Release {
        /// Where the pointer is.
        at: Vec2,
        /// Which button.
        button: Button,
        /// The modifier keys held.
        modifiers: Modifiers,
    },
    /// The wheel or a trackpad scrolled.
    Wheel {
        /// Where the pointer is.
        at: Vec2,
        /// How far, in logical pixels: positive shows what is further down and right.
        delta: Vec2,
        /// The modifier keys held.
        modifiers: Modifiers,
    },
    /// A key went down or up while the surface has the keyboard.
    Key(&'a KeyEvent<'a>),
    /// The paste shortcut, with the clipboard's text: empty when there is none to read.
    Paste(&'a str),
    /// A file was dropped anywhere on the window. Native windows only.
    FileDrop(&'a Path),
    /// Nothing is held any longer and nothing was let go: the window lost the keyboard, or the system or a second
    /// finger took the pointer.
    Cancel,
}

/// An element's own input. Set with [`GamePage::set_surfaces`].
///
/// A surface has the keyboard while it has the page's focus, which a press on it gives it, and also while the pointer
/// is over it, for keys that nothing else on the page uses. Keys typed into a field are never offered.
///
/// [`GamePage::set_surfaces`]: crate::GamePage::set_surfaces
pub trait PageSurface {
    /// Take `event`. Returns whether the surface used it; only keys, pastes, and the wheel go elsewhere when it did not.
    fn input(&mut self, page: &mut Document, event: &SurfaceEvent<'_>) -> bool;
}

/// A surface shared by the page, which calls it with input, and the code that builds its element.
pub type SharedSurface = Rc<RefCell<dyn PageSurface>>;

/// The page's surfaces, by their elements, and the one that holds the pointer.
#[derive(Default)]
pub(crate) struct Surfaces {
    surfaces: Vec<(NodeId, SharedSurface)>,
    /// The element the buttons went down on, and how many are.
    pressed: Option<(NodeId, u8)>,
    /// The finger that stands in for the mouse.
    finger: Option<u64>,
}

impl Surfaces {
    pub(crate) fn set(&mut self, surfaces: Vec<(NodeId, SharedSurface)>) {
        self.surfaces = surfaces;
        // A surface that went away with the pointer held lets go of it.
        if let Some((node, _)) = self.pressed
            && self.surface(node).is_none()
        {
            self.pressed = None;
        }
    }

    fn surface(&self, node: NodeId) -> Option<SharedSurface> {
        self.surfaces.iter().find(|(surface, _)| *surface == node).map(|(_, surface)| Rc::clone(surface))
    }

    /// The surface that `node` is or is in.
    fn around(&self, page: &Document, node: NodeId) -> Option<NodeId> {
        let mut at = Some(node);
        while let Some(current) = at {
            if self.surfaces.iter().any(|(surface, _)| *surface == current) {
                return Some(current);
            }
            at = page.tree().get(current).and_then(|element| element.parent());
        }
        None
    }

    /// The surface under `point`, unless something on the page covers it there.
    fn under(&self, page: &Document, point: Vec2) -> Option<NodeId> {
        if self.surfaces.is_empty() {
            return None;
        }
        self.around(page, page.hit_test(point.x, point.y)?)
    }

    fn send(&self, page: &mut Document, node: NodeId, event: &SurfaceEvent<'_>) -> bool {
        self.surface(node).is_some_and(|surface| surface.borrow_mut().input(page, event))
    }

    fn send_all(&self, page: &mut Document, event: &SurfaceEvent<'_>) {
        for (_, surface) in &self.surfaces {
            surface.borrow_mut().input(page, event);
        }
    }

    /// The pointer moved; returns whether a surface is holding it.
    pub(crate) fn pointer_move(&mut self, page: &mut Document, at: Vec2) -> bool {
        let held = self.pressed.map(|(node, _)| node);
        if let Some(node) = held.or_else(|| self.under(page, at)) {
            self.send(
                page,
                node,
                &SurfaceEvent::Move {
                    at,
                },
            );
        }
        held.is_some()
    }

    /// A button went down; returns whether a surface has it, which then has the page's focus too.
    pub(crate) fn press(&mut self, page: &mut Document, at: Vec2, button: Button, modifiers: Modifiers) -> bool {
        let held = self.pressed.map(|(node, _)| node);
        let Some(node) = held.or_else(|| self.under(page, at)) else {
            return false;
        };
        let buttons = self.pressed.map_or(0, |(_, buttons)| buttons);
        self.pressed = Some((node, buttons.saturating_add(1)));
        page.focus(User::FIRST, Some(node), ruin::document::FocusFrom::Pointer);
        self.send(
            page,
            node,
            &SurfaceEvent::Press {
                at,
                button,
                modifiers,
            },
        );
        true
    }

    /// A button came up; returns whether it went down on a surface.
    pub(crate) fn release(&mut self, page: &mut Document, at: Vec2, button: Button, modifiers: Modifiers) -> bool {
        let Some((node, buttons)) = self.pressed else {
            return false;
        };
        self.pressed = (buttons > 1).then_some((node, buttons - 1));
        self.send(
            page,
            node,
            &SurfaceEvent::Release {
                at,
                button,
                modifiers,
            },
        );
        true
    }

    /// A finger went down. The first on a surface is its pointer; a second makes the touch a gesture of the page's.
    pub(crate) fn touch_start(&mut self, page: &mut Document, finger: u64, at: Vec2) {
        if self.finger.is_some() {
            self.cancel(page);
        } else if self.press(page, at, Button::Primary, Modifiers::NONE) {
            self.finger = Some(finger);
        }
    }

    pub(crate) fn touch_move(&mut self, page: &mut Document, finger: u64, at: Vec2) {
        if self.finger == Some(finger) {
            self.pointer_move(page, at);
        }
    }

    pub(crate) fn touch_end(&mut self, page: &mut Document, finger: u64, at: Vec2) {
        if self.finger == Some(finger) {
            self.finger = None;
            self.release(page, at, Button::Primary, Modifiers::NONE);
        }
    }

    /// The wheel turned; returns whether a surface used it.
    pub(crate) fn wheel(&self, page: &mut Document, at: Vec2, delta: Vec2, modifiers: Modifiers) -> bool {
        self.under(page, at).is_some_and(|node| {
            self.send(
                page,
                node,
                &SurfaceEvent::Wheel {
                    at,
                    delta,
                    modifiers,
                },
            )
        })
    }

    /// The surface with the page's focus.
    pub(crate) fn focused(&self, page: &Document) -> Option<NodeId> {
        if self.surfaces.is_empty() {
            return None;
        }
        self.around(page, page.focused(User::FIRST)?)
    }

    /// The surface under the pointer, when none has the focus.
    pub(crate) fn hovered(&self, page: &Document, pointer: Vec2) -> Option<NodeId> {
        if self.focused(page).is_some() { None } else { self.under(page, pointer) }
    }

    /// The surface that has the keyboard: the focused one, or else the one under the pointer.
    pub(crate) fn with_keyboard(&self, page: &Document, pointer: Vec2) -> Option<NodeId> {
        self.focused(page).or_else(|| self.under(page, pointer))
    }

    /// Offer a key or a paste to the surface at `node`; returns whether it used it.
    pub(crate) fn offer(&self, page: &mut Document, node: NodeId, event: &SurfaceEvent<'_>) -> bool {
        self.send(page, node, event)
    }

    /// A key came up, which every surface hears, as it can have gone down in any of them.
    pub(crate) fn key_up(&self, page: &mut Document, key: &KeyEvent<'_>) {
        self.send_all(page, &SurfaceEvent::Key(key));
    }

    pub(crate) fn file_drop(&self, page: &mut Document, path: &Path) {
        self.send_all(page, &SurfaceEvent::FileDrop(path));
    }

    /// Let go of everything.
    pub(crate) fn cancel(&mut self, page: &mut Document) {
        self.pressed = None;
        self.finger = None;
        self.send_all(page, &SurfaceEvent::Cancel);
    }
}
