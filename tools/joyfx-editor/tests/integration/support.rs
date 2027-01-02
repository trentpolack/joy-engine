// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Headless harness: the real tool on a software or hardware adapter, driven through the UI phase with synthetic input.

use joy_engine::development::page::EditorPage;
use joy_engine::egui::{
    self,
    Event,
    Key,
    Modifiers,
    PointerButton,
    Pos2,
};
use joy_engine::{
    HeadlessOptions,
    HeadlessShell,
};
use joyfx_editor::JoyfxEditorTool;

/// Capture width.
pub const WIDTH: u32 = 1280;
/// Capture height.
pub const HEIGHT: u32 = 800;

/// A started tool on a headless shell, or `None` (with a note) without an adapter. Controls are found by their names on
/// the tool's page.
pub struct Harness {
    pub shell: HeadlessShell,
    pub tool: JoyfxEditorTool,
}

impl Harness {
    pub fn new() -> Option<Self> {
        let mut shell = headless_shell()?;
        let mut tool = JoyfxEditorTool::with_storage(None);
        shell.start(&mut tool).expect("tool starts");
        let mut harness = Self {
            shell,
            tool,
        };
        harness.idle(3);
        Some(harness)
    }

    /// Run one frame with `events`.
    pub fn frame(&mut self, events: Vec<Event>) {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        self.shell.step_with_ui(&mut self.tool, input).expect("frame runs");
        let problems = self.page().page().problems();
        assert!(problems.is_empty(), "the page reports no problems: {problems:#?}");
    }

    pub fn page(&mut self) -> &mut EditorPage {
        self.tool.page_mut().expect("a standalone tool owns its page")
    }

    /// The center of the control or slot called `name`, when it is on the page.
    pub fn find(&mut self, name: &str) -> Option<Pos2> {
        self.page().rect(name).filter(egui::Rect::is_positive).map(|rect| rect.center())
    }

    /// Scroll the control called `name` into view and click it.
    pub fn click_named(&mut self, name: &str) {
        self.page().page().reveal(name);
        self.idle(1);
        let position = self.find(name).unwrap_or_else(|| panic!("no control named {name:?} on the page"));
        self.click(position);
        self.idle(1);
    }

    /// Replace the text in the field called `name` and confirm with Tab.
    pub fn fill(&mut self, name: &str, text: &str) {
        self.click_named(name);
        self.key(Key::A, Modifiers::COMMAND);
        self.type_text(text);
        self.key(Key::Tab, Modifiers::NONE);
        self.idle(1);
    }

    /// Choose `option` in the menu called `name`.
    pub fn choose(&mut self, name: &str, option: &str) {
        self.click_named(name);
        self.click_named(&format!("{name}:{option}"));
    }

    /// Run `count` frames without input.
    pub fn idle(&mut self, count: usize) {
        for _ in 0..count {
            self.frame(Vec::new());
        }
    }

    /// Click at `position` (move, press, release over three frames).
    pub fn click(&mut self, position: Pos2) {
        self.frame(vec![Event::PointerMoved(position)]);
        self.frame(vec![button(position, true)]);
        self.frame(vec![button(position, false)]);
    }

    /// Type `text` into the focused control.
    pub fn type_text(&mut self, text: &str) {
        // A keyboard sends each character on its own.
        self.frame(text.chars().map(|character| Event::Text(character.to_string())).collect());
    }

    /// Press and release `key` with `modifiers`.
    pub fn key(&mut self, key: Key, modifiers: Modifiers) {
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        self.frame(vec![event(true), event(false)]);
    }

    /// Save the latest frame as `name` when `JOY_RENDER_CAPTURE_DIR` is set.
    pub fn capture(&self, name: &str) {
        capture(&self.shell, name);
    }

    /// The latest frame's RGB at `(x, y)`.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
        let pixels = self.shell.capture().expect("readback");
        let offset = ((y * WIDTH + x) * 4) as usize;
        [pixels[offset], pixels[offset + 1], pixels[offset + 2]]
    }
}

/// A headless shell the size of a small laptop window, or `None` (with a note) without an adapter.
pub fn headless_shell() -> Option<HeadlessShell> {
    let options = HeadlessOptions {
        width: WIDTH,
        height: HEIGHT,
        ..Default::default()
    };
    match HeadlessShell::new(options) {
        Ok(shell) => Some(shell),
        Err(error) => {
            eprintln!("skipping GPU test: {error}");
            None
        }
    }
}

/// Save `shell`'s latest frame as `name` when `JOY_RENDER_CAPTURE_DIR` is set.
pub fn capture(shell: &HeadlessShell, name: &str) {
    if let Ok(directory) = std::env::var("JOY_RENDER_CAPTURE_DIR") {
        std::fs::create_dir_all(&directory).expect("capture directory");
        shell.save_png(&std::path::Path::new(&directory).join(format!("{name}.png"))).expect("png written");
    }
}

/// The primary button going down or up at `position`.
pub fn button(position: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos: position,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}
