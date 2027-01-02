// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! What the canvas hears between frames. Keys have to be taken or left as they arrive, so the canvas's shortcuts are
//! recognized here; everything is then acted on, in order, when the canvas is next built.

use egui::{
    Pos2,
    Vec2,
    pos2,
    vec2,
};
use joy_game_ui::{
    PageButton,
    PageDocument,
    PageKeyEvent,
    PageModifiers,
    PageSurface,
    SurfaceEvent,
};

use crate::graph_editor::image_mime;
use crate::page::shortcut_letter;

/// Held, it makes a left-drag pan.
const SPACE: &str = " ";

/// A shortcut of the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Delete,
    Duplicate,
    Copy,
    SelectAll,
    Frame,
    Pin,
    QuickAdd,
    Deselect,
}

/// An image file dropped on the window.
#[derive(Clone, Debug)]
pub(super) struct DroppedImage {
    pub name: String,
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

/// Input for the canvas, with positions on the page in logical points.
#[derive(Clone, Debug)]
pub(super) enum CanvasEvent {
    Move(Pos2),
    Press {
        at: Pos2,
        button: PageButton,
        modifiers: PageModifiers,
        /// Space was held.
        space: bool,
    },
    Release {
        at: Pos2,
        button: PageButton,
    },
    /// Scrolling, positive down and right.
    Wheel {
        at: Pos2,
        delta: Vec2,
        modifiers: PageModifiers,
    },
    Command(Command),
    Paste(String),
    Image(DroppedImage),
    Cancel,
}

/// The canvas's ears: events since it was last built, and the keys that change what the pointer does.
#[derive(Debug, Default)]
pub(super) struct CanvasInput {
    pub events: Vec<CanvasEvent>,
    pub space: bool,
}

impl PageSurface for CanvasInput {
    fn input(&mut self, _page: &mut PageDocument, event: &SurfaceEvent<'_>) -> bool {
        let event = match *event {
            SurfaceEvent::Move {
                at,
            } => CanvasEvent::Move(pos2(at.x, at.y)),
            SurfaceEvent::Press {
                at,
                button,
                modifiers,
            } => CanvasEvent::Press {
                at: pos2(at.x, at.y),
                button,
                modifiers,
                space: self.space,
            },
            SurfaceEvent::Release {
                at,
                button,
                ..
            } => CanvasEvent::Release {
                at: pos2(at.x, at.y),
                button,
            },
            SurfaceEvent::Wheel {
                at,
                delta,
                modifiers,
            } => CanvasEvent::Wheel {
                at: pos2(at.x, at.y),
                delta: vec2(delta.x, delta.y),
                modifiers,
            },
            SurfaceEvent::Key(key) if key.key == SPACE => {
                self.space = key.down;
                return true;
            }
            SurfaceEvent::Key(key) => match command(key) {
                Some(command) => CanvasEvent::Command(command),
                None => return false,
            },
            SurfaceEvent::Paste(text) => CanvasEvent::Paste(text.to_owned()),
            SurfaceEvent::FileDrop(path) => {
                let Some(mime) = image_mime(path) else {
                    return false;
                };
                let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                match std::fs::read(path) {
                    Ok(bytes) => CanvasEvent::Image(DroppedImage {
                        name,
                        mime,
                        bytes,
                    }),
                    Err(error) => {
                        log::warn!("Could not read {}: {error}", path.display());
                        return false;
                    }
                }
            }
            SurfaceEvent::Cancel => {
                self.space = false;
                CanvasEvent::Cancel
            }
        };
        // Only where a run of moves ends matters, and some mice report a thousand a second.
        if matches!(event, CanvasEvent::Move(_))
            && let Some(last @ CanvasEvent::Move(_)) = self.events.last_mut()
        {
            *last = event;
        } else {
            self.events.push(event);
        }
        true
    }
}

/// The canvas's shortcut for a key going down, if it is one.
fn command(key: &PageKeyEvent<'_>) -> Option<Command> {
    if !key.down {
        return None;
    }
    if key.mods.shortcut() && !key.mods.shift {
        return match shortcut_letter(key)? {
            'a' => Some(Command::SelectAll),
            'c' => Some(Command::Copy),
            'd' => Some(Command::Duplicate),
            _ => None,
        };
    }
    if key.mods != PageModifiers::NONE {
        return None;
    }
    match key.key {
        "Delete" | "Backspace" => Some(Command::Delete),
        "Tab" => Some(Command::QuickAdd),
        "Escape" => Some(Command::Deselect),
        _ => match shortcut_letter(key)? {
            'f' => Some(Command::Frame),
            'p' => Some(Command::Pin),
            _ => None,
        },
    }
}
