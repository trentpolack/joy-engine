// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The development tools over a running app: they draw on top, take only the input meant for them, and hand their edits
//! back to the game. Set `JOY_CAPTURE_DIR` to keep a picture of every panel.

use joy_engine::core::{
    ConfigApplyMode,
    ConfigField,
};
use joy_engine::development::{
    DevEditors,
    DevEditorsOptions,
    DockTool,
    TuningPanel,
};
use joy_engine::math::Vec2;
use joy_engine::rendering::{
    FrameInputs,
    OrbitCamera,
    RenderScene,
};
use joy_engine::runtime::{
    InputBinding,
    InputMap,
};
use joy_engine::{
    App,
    AppResult,
    Frame,
    HeadlessOptions,
    HeadlessShell,
    RenderTarget,
    egui,
};

/// Window sizes the tools are checked in: a desktop and a phone.
const WINDOWS: [(u32, u32, &str); 2] = [(1280, 800, "wide"), (390, 844, "phone")];

const FIRE: &str = "fire";
const SPEED: &str = "speed";

const LEVEL: &str = r#"{"version": 1, "name": "Test", "entities": [
    {"id": "look", "components": {"postProcess": {"unbounded": true, "exposure": 1.5, "bloomStrength": 0.35}}}
]}"#;

/// A game that only counts shots, with both development editors.
struct Range {
    scene: RenderScene,
    camera: OrbitCamera,
    editors: DevEditors,
    shots: u32,
    speed: f64,
    /// Keys that reached what lies under the tools.
    heard: Vec<egui::Key>,
}

impl Range {
    fn new() -> Self {
        Self {
            scene: RenderScene::new(),
            camera: OrbitCamera::default(),
            editors: DevEditors::new(),
            shots: 0,
            speed: 0.0,
            heard: Vec::new(),
        }
    }
}

impl App for Range {
    fn input(&mut self, frame: &mut Frame<'_>) -> AppResult {
        self.editors.show(frame.dev_tools, || DevEditorsOptions {
            title: "Range".to_owned(),
            level_source: LEVEL,
            level_file: None,
            pause_shortcut: true,
            tuning: Some(TuningPanel {
                title: "Range Tuning".to_owned(),
                fields: fields(),
                document: r#"{"version": 1, "values": {"drag": 0.4}}"#,
                file: None,
                restart_label: Some("Restart".to_owned()),
            }),
        });
        if let Some(values) = self.editors.config_editor_mut().and_then(|editor| editor.take_change()) {
            self.speed = values[SPEED];
        }
        self.shots += u32::from(frame.input.pressed(FIRE));
        frame.dev_tools.set("shots", self.shots.to_string());
        Ok(())
    }

    fn render(&mut self, _frame: &mut Frame<'_>, target: &mut RenderTarget<'_>) -> AppResult {
        target.draw(&self.scene, &self.camera, &FrameInputs::default())?;
        Ok(())
    }

    fn ui(&mut self, context: &egui::Context, _frame: &mut Frame<'_>) {
        self.heard.extend(context.input(|input| {
            input
                .events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        ..
                    } => Some(*key),
                    _ => None,
                })
                .collect::<Vec<_>>()
        }));
    }
}

fn fields() -> Vec<ConfigField> {
    let field = |key: &str, label: &str, group: &str, help: &str, value: f64, range, units: &str, mode| {
        ConfigField::new(key, label, group, help, value, range, units, mode)
    };
    vec![
        field(
            SPEED,
            "Top speed",
            "Movement",
            "How fast the ship flies.",
            6.0,
            (1.0, 12.0, 0.5),
            "m/s",
            ConfigApplyMode::Live,
        ),
        field(
            "drag",
            "Drag",
            "Movement",
            "How quickly it slows down.",
            0.2,
            (0.0, 1.0, 0.05),
            "",
            ConfigApplyMode::NextSpawn,
        ),
        field("lives", "Lives", "Rules", "Ships in a run.", 3.0, (1.0, 9.0, 1.0), "", ConfigApplyMode::Restart),
    ]
}

/// The range in a shell with its development tools on.
struct Session {
    shell: HeadlessShell,
    app: Range,
}

impl Session {
    fn start(width: u32, height: u32) -> Option<Self> {
        let input = InputMap::new()
            .action(FIRE, [InputBinding::mouse_button(0), InputBinding::key("Space"), InputBinding::key("KeyP")]);
        let options = HeadlessOptions {
            width,
            height,
            input,
            development: true,
            ..HeadlessOptions::default()
        };
        let mut shell = HeadlessShell::new_or_skip(options)?;
        let mut app = Range::new();
        shell.start(&mut app).unwrap();
        let mut session = Self {
            shell,
            app,
        };
        session.settle();
        Some(session)
    }

    fn frame(&mut self, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            events,
            ..egui::RawInput::default()
        };
        self.shell.step_with_ui(&mut self.app, input).unwrap();
    }

    /// Draw the frames a change needs to reach the page, its layout, and the end of its animations.
    fn settle(&mut self) {
        for _ in 0..12 {
            self.frame(Vec::new());
        }
    }

    fn center(&mut self, name: &str) -> Option<Vec2> {
        self.shell.dev_tools().page()?.element_center(name)
    }

    fn click(&mut self, name: &str) {
        let at = self.center(name).unwrap_or_else(|| panic!("{name} is shown"));
        assert!(self.shell.press_pointer(&mut self.app, at), "{name} takes the press");
        self.shell.release_pointer(&mut self.app, at);
        self.settle();
    }

    /// Press a key; returns whether anything under the tools would have heard it.
    fn key_reaches_game(&mut self, key: egui::Key) -> bool {
        self.app.heard.clear();
        self.key(key);
        self.app.heard.contains(&key)
    }

    fn key(&mut self, key: egui::Key) {
        let event = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![event(true), event(false)]);
        self.settle();
    }

    /// Require every panel edge inside the window.
    fn assert_fits(&mut self, panel: &str) {
        let (width, height) = (self.shell.renderer().logical_size().x, self.shell.renderer().logical_size().y);
        let rect = self.shell.dev_tools().page().and_then(|page| page.element_rect(panel)).expect("the panel shows");
        let end = rect.min + rect.size;
        assert!(rect.min.x >= 0.0 && rect.min.y >= 0.0 && end.x <= width && end.y <= height, "{panel}: {rect:?}");
        assert!(end.y <= height - self.shell.dev_tools().dock_height() + 0.5, "{panel} covers the launchers");
    }
}

#[test]
fn every_panel_opens_over_the_game_and_fits_its_window() {
    for (width, height, name) in WINDOWS {
        let Some(mut session) = Session::start(width, height) else { return };
        session.shell.save_capture(&format!("development-dock-{name}.png"));
        for tool in ["stats", "config", "post-processing"] {
            session.click(&format!("dev-open-{tool}"));
            session.assert_fits(&format!("dev-{tool}"));
            session.shell.save_capture(&format!("development-{tool}-{name}.png"));
        }
        session.key(egui::Key::Escape);
        assert_eq!(session.shell.dev_tools().open_panel(), None);

        session.shell.dev_tools().console().toggle();
        for command in ["help", "find shadows", "r.ScreenPercentage 400", "stat unit", "stat gpu"] {
            session.shell.dev_tools().console().execute(command);
        }
        session.settle();
        session.shell.save_capture(&format!("development-console-{name}.png"));
        assert_eq!(session.shell.dev_tools().page().unwrap().problems(), Vec::<String>::new());
    }
}

#[test]
fn the_tools_take_the_input_meant_for_them_and_leave_the_rest_to_the_game() {
    let Some(mut session) = Session::start(1280, 800) else { return };
    session.click("dev-open-config");
    session.click("config-body");
    assert_eq!(session.app.shots, 0, "presses on a panel never reach the game");

    // The game goes on beside an open panel, on the pointer and the keyboard.
    let beside = Vec2::new(200.0, 300.0);
    assert!(!session.shell.press_pointer(&mut session.app, beside));
    session.settle();
    session.shell.release_pointer(&mut session.app, beside);
    session.settle();
    assert_eq!(session.app.shots, 1);
    assert_eq!(session.shell.dev_tools().open_panel(), Some(DockTool::Config));
    assert!(!session.shell.dev_tools().covers(beside));

    // Keys pass an open panel, but not a field being typed in or an open menu, whether or not it has a use for them.
    assert!(session.key_reaches_game(egui::Key::Z));
    session.click("config-search");
    assert!(!session.key_reaches_game(egui::Key::F5));
    session.key(egui::Key::Escape);
    assert!(session.key_reaches_game(egui::Key::Z));
    session.click("dev-open-post-processing");
    session.click("post:toneMapper");
    assert!(!session.key_reaches_game(egui::Key::Z));
    session.key(egui::Key::Escape);
    assert_eq!(session.shell.dev_tools().open_panel(), Some(DockTool::PostProcessing), "Escape closed only the menu");
    session.click("dev-open-config");

    // P belongs to the post-processing editor, which pauses the preview.
    session.key(egui::Key::P);
    assert!(session.app.editors.paused());

    // A slider's edit reaches the game in the frame that hears it.
    let slider = session.center("config:speed:slider").expect("the field is shown");
    session.shell.press_pointer(&mut session.app, slider + Vec2::new(20.0, 0.0));
    session.frame(Vec::new());
    session.shell.release_pointer(&mut session.app, slider + Vec2::new(20.0, 0.0));
    session.frame(Vec::new());
    assert!(session.app.speed > 6.0, "{}", session.app.speed);
    assert_eq!(session.app.shots, 1);
}
