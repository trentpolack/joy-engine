// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for `src/dev_page.rs`, and the harness the panels' own tests press buttons with.

use joy_game_ui::{
    GamePage,
    PageModifiers,
};
use joy_renderer::RendererDiagnostics;
use joy_ui::Viewport;

use super::*;
use crate::dev_tools::DevTools;

const WINDOW: Vec2 = Vec2::new(1280.0, 800.0);

/// Runs development tools frame by frame without a window or renderer.
pub(crate) struct Harness {
    pub tools: DevTools,
    pub diagnostics: RendererDiagnostics,
    time: f64,
}

impl Harness {
    pub fn new() -> Self {
        let mut tools = DevTools::new("Test Game", true);
        tools.page().expect("the tools are enabled").isolate_clipboard();
        Self {
            tools,
            diagnostics: RendererDiagnostics::default(),
            time: 0.0,
        }
    }

    /// One frame as the shell runs it, with the app's editors shown by `editors`.
    pub fn frame(&mut self, editors: impl FnOnce(&mut DevTools)) {
        self.time += 1.0 / 60.0;
        self.tools.begin_frame(self.time);
        editors(&mut self.tools);
        let viewport = Viewport {
            logical_size: WINDOW,
            scale_factor: 1.0,
        };
        self.tools.show(&self.diagnostics, None, viewport);
        self.tools.frame(1.0 / 60.0);
        self.page().layout(WINDOW);
    }

    pub fn page(&mut self) -> &mut GamePage {
        self.tools.page().expect("the tools are enabled")
    }

    pub fn shows(&mut self, name: &str) -> bool {
        self.page().element_center(name).is_some()
    }

    /// Press and release the control called `name`.
    pub fn click(&mut self, name: &str) {
        let point = self.page().element_center(name).unwrap_or_else(|| panic!("{name} is shown"));
        self.tools.pointer_pressed();
        let page = self.page();
        page.pointer_move(point);
        assert!(page.pointer_press(point), "{name} takes the press");
        page.pointer_release(point);
    }

    /// Press `code` with the modifiers of `press`; returns whether the tools kept it from the game.
    pub fn key(&mut self, press: KeyPress<'_>) -> bool {
        if self.tools.key(press, false) {
            return true;
        }
        if !self.tools.wants_keys() {
            return false;
        }
        let held = PageModifiers::NONE.with_shift(press.modifiers.shift).with_ctrl(press.modifiers.ctrl);
        self.page().press_key(press.code, held)
    }

    pub fn plain_key(&mut self, code: &str) -> bool {
        self.key(KeyPress {
            code,
            ..KeyPress::default()
        })
    }

    /// Require a page without markup or style problems.
    pub fn assert_healthy(&mut self) {
        assert_eq!(self.page().problems(), Vec::<String>::new());
    }
}

#[test]
fn launchers_open_one_panel_at_a_time_and_escape_closes_it() {
    let mut harness = Harness::new();
    let tuning = |tools: &mut DevTools| {
        tools.tool(DockTool::Config, Launcher::default(), "Tuning", |ui, _, _| ui.text("fields"));
    };
    harness.frame(tuning);
    harness.click("dev-open-stats");
    harness.frame(tuning);
    harness.frame(tuning);
    assert!(harness.shows("dev-stats") && !harness.shows("dev-config"));

    harness.click("dev-open-config");
    harness.frame(tuning);
    harness.frame(tuning);
    assert!(harness.shows("dev-config") && !harness.shows("dev-stats"));
    assert_eq!(harness.tools.open_panel(), Some(DockTool::Config));

    assert!(harness.plain_key(key::ESCAPE));
    harness.frame(tuning);
    assert!(!harness.shows("dev-config"));
    assert!(!harness.plain_key(key::ESCAPE), "with nothing open, Escape is the game's");

    // A panel goes away with the editor that showed it.
    harness.click("dev-open-config");
    harness.frame(tuning);
    for _ in 0..3 {
        harness.frame(|_| {});
    }
    assert!(!harness.shows("dev-config") && !harness.shows("dev-open-config"));
    harness.assert_healthy();
}

#[test]
fn the_keyboard_stays_with_the_game_after_pressing_a_button() {
    let mut harness = Harness::new();
    harness.frame(|_| {});
    harness.click("dev-open-stats");
    harness.frame(|_| {});
    harness.frame(|_| {});
    for code in ["KeyW", key::SPACE, "Enter", key::TAB] {
        assert!(!harness.plain_key(code), "{code}");
    }
    harness.frame(|_| {});
    assert_eq!(harness.tools.open_panel(), Some(DockTool::Stats), "no key pressed the launcher again");

    // Moving through a panel from one of its fields keeps the keyboard there, until the panel is gone.
    let field = |tools: &mut DevTools| {
        let mut text = String::new();
        tools.tool(DockTool::Config, Launcher::default(), "Tuning", |ui, _, _| {
            joy_page_controls::TextField::live("search", &mut text, "", ui);
            Action::new("apply", "Apply").clicked(ui);
        });
    };
    harness.frame(field);
    harness.click("dev-open-config");
    harness.frame(field);
    harness.frame(field);
    harness.click("search");
    harness.frame(field);
    assert!(harness.plain_key(key::TAB));
    harness.frame(field);
    assert!(harness.tools.wants_keys() && !harness.tools.is_typing());
    for _ in 0..3 {
        harness.frame(|_| {});
    }
    assert!(!harness.tools.wants_keys());

    // While the game's own page is typed in, the tools hear nothing.
    let backquote = KeyPress {
        code: key::BACKQUOTE,
        ..KeyPress::default()
    };
    assert!(!harness.tools.key(backquote, true));
    assert!(!harness.tools.console().is_open());
}

#[test]
fn disabled_tools_take_no_input_and_no_room() {
    let mut tools = DevTools::new("Test Game", false);
    tools.begin_frame(0.0);
    tools.show(&RendererDiagnostics::default(), None, Viewport::default());
    assert!(tools.page().is_none() && !tools.enabled());
    assert!(!tools.key(
        KeyPress {
            code: key::BACKQUOTE,
            ..KeyPress::default()
        },
        false
    ));
    assert!(!tools.claim_key(key::KEY_P) && !tools.covers(Vec2::ZERO));
    assert_eq!(tools.dock_height(), 0.0);
}
