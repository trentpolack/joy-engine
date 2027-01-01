// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Drives an example's interface page the way a player does: real frames, presses at elements' centers, and scrolling.

use joy_engine::game_ui::PageModifiers;
use joy_engine::math::Vec2;
use joy_engine::{
    App,
    HeadlessOptions,
    HeadlessShell,
    egui,
};

/// Window sizes an example's page is checked in: a desktop and a phone.
pub const WINDOWS: [(u32, u32, &str); 2] = [(1280, 720, "wide"), (390, 844, "phone")];

/// An example and the shell that runs it.
pub struct PageDriver<A: App> {
    pub shell: HeadlessShell,
    pub app: A,
}

impl<A: App> PageDriver<A> {
    /// Start `app` in a window of `options`' size with its page shown, or `None` without a GPU adapter.
    pub fn start(options: HeadlessOptions, mut app: A) -> Option<Self> {
        let mut shell = HeadlessShell::new_or_skip(options)?;
        shell.start(&mut app).unwrap();
        let mut driver = Self {
            shell,
            app,
        };
        driver.settle();
        assert_eq!(driver.app.game_page().unwrap().problems(), Vec::<String>::new());
        Some(driver)
    }

    /// Draw the frames a change needs to reach the page and its layout.
    pub fn settle(&mut self) {
        for _ in 0..2 {
            self.frame(egui::RawInput::default());
        }
    }

    fn frame(&mut self, input: egui::RawInput) {
        self.shell.step_with_ui(&mut self.app, input).unwrap();
    }

    /// Click the element called `id`, scrolled into view.
    pub fn click(&mut self, id: &str) {
        self.reveal(id);
        let page = self.app.game_page().unwrap();
        let at = page.element_center(id).unwrap_or_else(|| panic!("{id} is not shown"));
        self.click_at(at, id);
    }

    /// Click a slider at `fraction` of its width, scrolled into view.
    pub fn slide(&mut self, id: &str, fraction: f32) {
        self.reveal(id);
        let rect = self.app.game_page().unwrap().element_rect(id).unwrap_or_else(|| panic!("{id} is not shown"));
        self.click_at(rect.min + (rect.size * Vec2::new(fraction, 0.5)), id);
    }

    /// Scroll the panel that holds the element called `id` until it shows.
    pub fn reveal(&mut self, id: &str) {
        self.app.game_page().unwrap().reveal(id);
        self.settle();
    }

    fn click_at(&mut self, at: Vec2, id: &str) {
        assert!(self.shell.press_pointer(&mut self.app, at), "{id} takes the press");
        self.shell.release_pointer(&mut self.app, at);
        self.settle();
    }

    /// Press and release a key for the element that has the focus.
    pub fn press_key(&mut self, key: &str) {
        assert!(self.app.game_page().unwrap().press_key(key, PageModifiers::NONE), "the page takes {key}");
        self.settle();
    }

    /// Whether the page shows the element called `id`.
    pub fn is_shown(&mut self, id: &str) -> bool {
        self.app.game_page().unwrap().element_center(id).is_some()
    }

    /// Scroll down by `pixels` with the pointer at `at`.
    pub fn scroll(&mut self, at: Vec2, pixels: f32) {
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -pixels),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        };
        let input = egui::RawInput {
            events: vec![egui::Event::PointerMoved(egui::pos2(at.x, at.y)), wheel],
            ..Default::default()
        };
        self.frame(input);
        self.settle();
    }

    /// Save the window when captures are requested.
    pub fn capture(&self, name: &str) {
        self.shell.save_capture(name);
    }
}
