// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Drives an app's page the way someone at a window does, for tests and captures: real frames, and presses at the
//! centers of elements found by their `id`.

use joy_core::math::{
    Rect,
    Vec2,
};
use joy_game_ui::{
    GamePage,
    PageButton,
    PageModifiers,
};
use joy_ui::is_apple_platform;

use crate::app::App;
use crate::headless::{
    HeadlessOptions,
    HeadlessShell,
};

/// Frames a change takes to reach the page and its layout.
const SETTLE_FRAMES: u32 = 2;
/// Steps a drag is made of, one frame each.
const DRAG_STEPS: u32 = 8;

/// An app and the shell that runs it. Names are element ids on the app's page; every call that presses something runs the
/// frames it takes to show.
pub struct PageDriver<A: App> {
    /// The shell, for captures and development tools.
    pub shell: HeadlessShell,
    /// The app.
    pub app: A,
}

impl<A: App> PageDriver<A> {
    /// Start `app` and lay out its page, which must have no markup or style problems. `None`, with a note, on machines
    /// without a GPU adapter.
    pub fn start(options: HeadlessOptions, app: A) -> Option<Self> {
        HeadlessShell::new_or_skip(options).map(|shell| Self::with_shell(shell, app))
    }

    /// [`start`](Self::start) in a shell made already.
    pub fn with_shell(mut shell: HeadlessShell, mut app: A) -> Self {
        shell.start(&mut app).expect("the app starts");
        let mut driver = Self {
            shell,
            app,
        };
        driver.settle();
        assert_eq!(driver.page().problems(), Vec::<String>::new(), "the page has no problems");
        driver
    }

    /// The app's page. Panics when it shows none.
    pub fn page(&mut self) -> &mut GamePage {
        self.app.game_page().expect("the app shows a page")
    }

    /// Run `count` frames with their interface.
    pub fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.shell.step_with_ui(&mut self.app).expect("the frame runs");
        }
    }

    /// Run the frames a change takes to reach the page and its layout.
    pub fn settle(&mut self) {
        self.frames(SETTLE_FRAMES);
    }

    /// Where the element called `name` was last drawn, when it shows.
    pub fn rect(&mut self, name: &str) -> Option<Rect> {
        self.page().element_rect(name).filter(Rect::is_positive)
    }

    /// Whether the element called `name` shows.
    pub fn is_shown(&mut self, name: &str) -> bool {
        self.rect(name).is_some()
    }

    /// The middle of the element called `name`. Panics when it does not show.
    pub fn center(&mut self, name: &str) -> Vec2 {
        self.rect(name).unwrap_or_else(|| panic!("{name} shows")).center()
    }

    /// The text of the element called `name`. Panics without one.
    pub fn text(&mut self, name: &str) -> String {
        self.page().text(name).unwrap_or_else(|| panic!("{name} is on the page"))
    }

    /// Scroll what holds the element called `name` until it shows.
    pub fn reveal(&mut self, name: &str) {
        self.page().reveal(name);
        self.settle();
    }

    /// Click the element called `name`, scrolled into view. The page must take the press.
    pub fn click(&mut self, name: &str) {
        self.reveal(name);
        let at = self.center(name);
        assert!(self.click_button(at, PageButton::Primary), "{name} takes the press");
    }

    /// Click the element called `name` at `fraction` of its width, as on a slider.
    pub fn slide(&mut self, name: &str, fraction: f32) {
        self.reveal(name);
        let rect = self.rect(name).unwrap_or_else(|| panic!("{name} shows"));
        let at = rect.min + (rect.size() * Vec2::new(fraction, 0.5));
        assert!(self.click_button(at, PageButton::Primary), "{name} takes the press");
    }

    /// Choose `option` in the drop-down or menu called `name`, whose options are called `name:option`.
    pub fn choose(&mut self, name: &str, option: &str) {
        self.click(name);
        self.click(&format!("{name}:{option}"));
    }

    /// Click at `at`; returns whether a page took the press, rather than gameplay.
    pub fn click_at(&mut self, at: Vec2) -> bool {
        self.click_button(at, PageButton::Primary)
    }

    /// Click `button` at `at`; returns whether a page took the press.
    pub fn click_button(&mut self, at: Vec2, button: PageButton) -> bool {
        self.hover(at);
        let taken = self.shell.press_button(&mut self.app, at, button);
        self.frames(1);
        self.shell.release_button(&mut self.app, at, button);
        self.settle();
        taken
    }

    /// Move the mouse to `at` and run a frame.
    pub fn hover(&mut self, at: Vec2) {
        self.shell.move_pointer(&mut self.app, at);
        self.frames(1);
    }

    /// Drag with `button` from `from` to `to`, a frame for each step.
    pub fn drag(&mut self, from: Vec2, to: Vec2, button: PageButton) {
        self.hover(from);
        self.shell.press_button(&mut self.app, from, button);
        self.frames(1);
        for step in 1..=DRAG_STEPS {
            self.hover(from + ((to - from) * (step as f32 / DRAG_STEPS as f32)));
        }
        self.shell.release_button(&mut self.app, to, button);
        self.settle();
    }

    /// Turn the wheel over `at` by `delta` logical pixels, positive scrolling down and right.
    pub fn scroll(&mut self, at: Vec2, delta: Vec2) {
        self.hover(at);
        self.shell.scroll(&mut self.app, delta);
        self.settle();
    }

    /// Press and release the key with DOM code name `code`, with `modifiers` held.
    pub fn press(&mut self, code: &str, modifiers: PageModifiers) {
        self.shell.press_key(&mut self.app, code, modifiers);
        self.settle();
    }

    /// Press a key with the platform's command key held, such as Ctrl+S for `KeyS`.
    pub fn command(&mut self, code: &str) {
        self.press(code, command_modifiers());
    }

    /// Type `text` into the field with the keyboard.
    pub fn type_text(&mut self, text: &str) {
        self.shell.type_text(&mut self.app, text);
        self.settle();
    }

    /// Replace the text in the field called `name` without entering it.
    pub fn type_into(&mut self, name: &str, text: &str) {
        self.click(name);
        self.command("KeyA");
        if text.is_empty() {
            self.press("Backspace", PageModifiers::NONE);
        } else {
            self.type_text(text);
        }
    }

    /// Replace the text in the field called `name` and press Enter.
    pub fn fill(&mut self, name: &str, text: &str) {
        self.type_into(name, text);
        self.press("Enter", PageModifiers::NONE);
    }

    /// Save the latest frame as `name`.png when captures are requested ([`HeadlessShell::save_capture`]).
    pub fn capture(&self, name: &str) {
        self.shell.save_capture(&format!("{name}.png"));
    }

    /// The color of the latest frame's pixel at `at`, as 8-bit red, green, and blue.
    pub fn pixel(&self, at: Vec2) -> [u8; 3] {
        let pixels = self.shell.capture().expect("the frame reads back");
        let width = self.shell.renderer().physical_size().0 as usize;
        let offset = ((at.y as usize * width) + at.x as usize) * 4;
        [pixels[offset], pixels[offset + 1], pixels[offset + 2]]
    }
}

/// The modifier key of command shortcuts on this platform.
pub fn command_modifiers() -> PageModifiers {
    if is_apple_platform() { PageModifiers::META } else { PageModifiers::CTRL }
}
