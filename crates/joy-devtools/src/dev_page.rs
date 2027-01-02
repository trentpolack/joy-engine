// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The development tools' own page, drawn over a game and its HUD: the dock, one panel per tool, the console, and the
//! readouts. Every tool builds its own region of it.
//!
//! The page follows the Joy palette whatever theme an editor uses, in its darker overlay surfaces, because it draws over
//! game frames and must stay legible there.
//!
//! Playing goes on while the tools are open, so the page hears keys only while someone types in it, chooses from a menu,
//! or moves through it with Tab. Pressing a button or dragging a slider leaves the keyboard with the game.

use joy_core::math::Vec2;
use joy_input::key;
use joy_page_controls::{
    Action,
    ControlPage,
    PageFields,
    PageStyles,
    PageUi,
    Tone,
    element,
    icons,
    panel_heading,
};
use joy_ui::theme::Palette;
use joy_ui::theme::palettes::JOY;

use crate::dock::{
    Dock,
    DockTool,
    Launcher,
};

/// The page's name, which its problems are reported under.
const PAGE_NAME: &str = "development";
/// The regions beside the tools' own, which are drawn under and over them.
pub(crate) const READOUTS: &str = "readouts";
const LAUNCHERS: &str = "launchers";
pub(crate) const CONSOLE: &str = "console";

/// The Joy palette with its overlay surfaces as panels and fields.
const PALETTE: Palette = Palette {
    panel: JOY.overlay,
    field: JOY.overlay_field,
    ..JOY
};

/// A key going down, as the shell offers it to the development tools.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default)]
pub struct DevKey<'a> {
    /// DOM `KeyboardEvent.code` name.
    pub code: &'a str,
    /// It repeats because it is held.
    pub repeat: bool,
    /// Shift is held.
    pub shift: bool,
    /// Alt is held.
    pub alt: bool,
    /// Ctrl or Command is held.
    pub command: bool,
}

impl DevKey<'_> {
    fn is_plain(&self) -> bool {
        !self.shift && !self.alt && !self.command
    }
}

/// An editing shortcut for the open panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditShortcut {
    Undo,
    Redo,
}

/// The page and the dock on it.
pub(crate) struct DevPage {
    page: ControlPage,
    pub dock: Dock,
    /// Regions that hold something, so empty ones cost nothing.
    filled: Vec<&'static str>,
    /// Shortcuts for the open panel since the last frame.
    shortcuts: Vec<EditShortcut>,
    /// Tab moved the focus, so the keyboard stays with the page until the next press.
    navigating: bool,
    /// End text entry once this frame's fields have read their input.
    blur: bool,
}

impl DevPage {
    pub fn new() -> Self {
        let regions: Vec<&str> =
            std::iter::once(READOUTS).chain(DockTool::ALL.map(DockTool::region)).chain([LAUNCHERS, CONSOLE]).collect();
        let styles = PageStyles {
            file: "devtools.css",
            text: include_str!("../assets/devtools.css"),
        };
        Self {
            page: ControlPage::new(PAGE_NAME, &regions, &[styles]),
            dock: Dock::default(),
            filled: Vec::new(),
            shortcuts: Vec::new(),
            navigating: false,
            blur: false,
        }
    }

    /// The page, for the shell.
    pub fn page(&mut self) -> &mut ControlPage {
        &mut self.page
    }

    /// Whether the page takes the pointer at `point` (logical pixels).
    pub fn covers(&self, point: Vec2) -> bool {
        self.page.covers(point)
    }

    /// Build what `region` shows this frame.
    pub fn region<Output>(
        &mut self,
        region: &'static str,
        build: impl FnOnce(&mut PageUi<'_>, &mut PageFields) -> Output,
    ) -> Output {
        if !self.filled.contains(&region) {
            self.filled.push(region);
        }
        self.page.region(region, &PALETTE, build)
    }

    /// Show nothing in `region`.
    pub fn clear(&mut self, region: &'static str) {
        if let Some(index) = self.filled.iter().position(|filled| *filled == region) {
            self.filled.swap_remove(index);
            self.page.clear_region(region);
        }
    }

    /// Show `tool`'s launcher and, while it is open, its panel under `title`, built by `build`.
    pub fn tool<Output>(
        &mut self,
        tool: DockTool,
        launcher: Launcher,
        title: &str,
        build: impl FnOnce(&mut PageUi<'_>, &mut PageFields, &[EditShortcut]) -> Output,
    ) -> Option<Output> {
        self.dock.launch(tool, launcher);
        let region = tool.region();
        if self.dock.open() != Some(tool) {
            self.clear(region);
            return None;
        }

        let shortcuts = std::mem::take(&mut self.shortcuts);
        let bottom = self.dock.height();
        let (closed, output) = self.region(region, |ui, fields| {
            ui.style(&format!("--dev-bottom: {bottom}px"));
            let (_, results) = element(ui, "section", "panel dev-panel", &format!("dev-{region}"), |ui| {
                let closed = panel_heading(ui, None, title, |ui| {
                    let name = format!("{region}-close");
                    Action::new(&name, "").icon(icons::CLOSE).tone(Tone::Quiet).tip("Close (Escape)").clicked(ui)
                });
                (closed, build(ui, fields, &shortcuts))
            });
            results
        });
        if closed {
            self.dock.close(tool);
        }
        Some(output)
    }

    /// Start a frame.
    pub fn begin_frame(&mut self) {
        self.dock.begin_frame();
    }

    /// Draw the launchers, empty the panels of tools that are gone, and hand the page what its fields asked for.
    pub fn end_frame(&mut self) {
        let present: Vec<(DockTool, Launcher)> =
            self.dock.launchers().map(|(tool, launcher)| (tool, launcher.clone())).collect();
        for tool in DockTool::ALL {
            if !present.iter().any(|(shown, _)| *shown == tool) {
                self.clear(tool.region());
            }
        }

        if present.is_empty() {
            self.clear(LAUNCHERS);
        } else {
            let (open, bottom) = (self.dock.open(), self.dock.launcher_bottom());
            let clicked = self.region(LAUNCHERS, |ui, _| {
                ui.style(&format!("--dev-bottom: {bottom}px"));
                let (_, clicked) = element(ui, "nav", "dev-launchers", "dev-launchers", |ui| {
                    let clicks = present.iter().map(|(tool, launcher)| {
                        launcher_button(ui, *tool, launcher, open == Some(*tool)).then_some(*tool)
                    });
                    clicks.fold(None, Option::or)
                });
                clicked
            });
            if let Some(tool) = clicked {
                self.dock.toggle(tool);
            }
        }

        self.page.finish();
        if std::mem::take(&mut self.blur) {
            self.page.page().blur();
        }
        // The focus goes with the panel it was in, and the keyboard with the focus.
        self.navigating &= self.page.page().focused().is_some();
        self.shortcuts.clear();
        self.dock.end_frame();
    }

    /// Whether the page should hear keys before the game does.
    pub fn wants_keys(&self) -> bool {
        self.keeps_keys() || self.navigating
    }

    /// Whether the page keeps every key from the game, used or not: someone types in it or chooses from a menu.
    pub fn keeps_keys(&self) -> bool {
        self.page.is_typing() || self.page.is_choosing()
    }

    /// Whether someone is typing into one of the page's fields.
    pub fn is_typing(&self) -> bool {
        self.page.is_typing()
    }

    /// The pointer went down somewhere, which gives the keyboard back to the game.
    pub fn pointer_pressed(&mut self) {
        self.navigating = false;
    }

    /// Hear a key before the page and the game do, while nothing under the page is being typed in. Returns whether the
    /// tools kept it.
    pub fn key(&mut self, press: DevKey<'_>) -> bool {
        if self.wants_keys() {
            self.navigating |= press.code == key::TAB;
            // The field or menu hears Escape first, to put its value back or to close.
            if press.code == key::ESCAPE && !self.page.is_choosing() {
                self.navigating = false;
                self.blur = true;
            }
            return false;
        }
        if press.code == key::ESCAPE
            && !press.repeat
            && let Some(open) = self.dock.open()
        {
            self.dock.close(open);
            return true;
        }
        if press.command && press.code == key::KEY_Z && self.dock.open().is_some() {
            self.shortcuts.push(if press.shift { EditShortcut::Redo } else { EditShortcut::Undo });
            return true;
        }
        press.is_plain() && self.dock.press_claimed(press.code, !press.repeat)
    }
}

/// A tool's launcher; returns whether it was pressed.
fn launcher_button(ui: &mut PageUi<'_>, tool: DockTool, launcher: &Launcher, open: bool) -> bool {
    let name = format!("dev-open-{}", tool.region());
    let classes = if open { "dev-launcher open" } else { "dev-launcher" };
    let (response, ()) = element(ui, "button", classes, &name, |ui| {
        ui.class("dev-launcher-name").text(&launcher.label);
        if !launcher.detail.is_empty() {
            ui.class("dev-launcher-detail").text(&launcher.detail);
        }
        if launcher.unsaved {
            ui.class("dev-dot").element("i", |_| {});
        }
    });
    response.clicked()
}

#[cfg(test)]
#[path = "dev_page.test.rs"]
pub(crate) mod tests;
