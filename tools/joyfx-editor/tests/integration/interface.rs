// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The real interface on a headless device with synthetic input: live and explicit apply, script diagnostics, keyboard
//! shortcuts and camera gestures, slider undo, emitter selection, and hosted tabs.

use joy_engine::development::page::EditorPage;
use joy_engine::development::{
    AuthoringTool,
    ToolHosting,
};
use joy_engine::egui::{
    self,
    Key,
    Modifiers,
};
use joy_engine::game_ui::GamePage;
use joy_engine::runtime::{
    App,
    AppResult,
    Frame,
    RenderTarget,
    StartContext,
};
use joyfx_editor::JoyfxEditorTool;
use joyfx_editor::session::PreviewState;

use crate::support::{
    HEIGHT,
    Harness,
    WIDTH,
    button,
    capture,
    headless_shell,
};

#[test]
fn the_lab_starts_with_the_first_example_live() {
    let Some(mut harness) = Harness::new() else {
        return;
    };
    harness.idle(30);
    harness.capture("joyfx-editor-start");
    let lab = harness.tool.session();
    assert!(lab.effect().is_some(), "the first example is applied");
    assert_eq!(lab.asset().name, "Ember Impact");
    assert_eq!(lab.preview_state(), PreviewState::Live);
    assert!(lab.time() > 0.3, "playback runs: {}", lab.time());
    assert!(harness.find("parameter:tint:A").is_some(), "parameter fields are named");
    // Opaque Joy panels surround the open preview, which shows the slate editor background behind the particles.
    let panel = joy_engine::runtime::theme::colors::panel();
    assert!(
        close(harness.pixel(600, 86), [panel.r(), panel.g(), panel.b()]),
        "project bar {:?}",
        harness.pixel(600, 86)
    );
    let region = harness.tool.interface_mut().region().unwrap();
    assert!(region.size.x > 500.0 && region.size.y > 150.0, "{region:?}");
    let corner = harness.pixel(region.min.x as u32 + 4, region.min.y as u32 + 4);
    assert!(!close(corner, [panel.r(), panel.g(), panel.b()]), "the preview region is open: {corner:?}");
}

/// Whether two colors are within a few 8-bit levels.
fn close(left: [u8; 3], right: [u8; 3]) -> bool {
    left.iter().zip(right).all(|(left, right)| left.abs_diff(right) <= 4)
}

#[test]
fn live_off_cancels_queued_applies_explicit_apply_works_and_invalid_drafts_stay_separate() {
    let Some(mut harness) = Harness::new() else {
        return;
    };
    harness.idle(2);
    let alpha = |harness: &Harness| match &harness.tool.session().asset().parameters["tint"] {
        joy_engine::particles::ParticleParameter::Color {
            value,
            ..
        } => value[3],
        _ => unreachable!("tint is a color"),
    };
    let accepted_alpha = |harness: &Harness| match &harness
        .tool
        .session()
        .definition()
        .expect("an accepted effect")
        .asset()
        .parameters["tint"]
    {
        joy_engine::particles::ParticleParameter::Color {
            value,
            ..
        } => value[3],
        _ => unreachable!("tint is a color"),
    };

    // An edit is pending; turning Live off cancels the queued automatic apply.
    harness.fill("parameter:tint:A", "0.8");
    assert_eq!(alpha(&harness), 0.8);
    assert_eq!(harness.tool.session().preview_state(), PreviewState::Pending);
    harness.click_named("live");
    assert!(!harness.tool.session().live());
    harness.fill("parameter:tint:A", "0.7");
    harness.idle(70);
    assert_eq!(harness.tool.session().preview_state(), PreviewState::Pending, "Live off never applies automatically");
    assert_eq!(alpha(&harness), 0.7, "Live off retains the edited definition");
    assert_eq!(accepted_alpha(&harness), 1.0, "the accepted preview is unchanged");

    // Explicit Apply accepts the definition with Live off.
    harness.click_named("apply");
    assert_eq!(harness.tool.session().preview_state(), PreviewState::Live);
    assert_eq!(accepted_alpha(&harness), 0.7);

    // An out-of-range draft keeps its error, never replaces values, and blocks Apply.
    harness.fill("parameter:tint:A", "2");
    assert!(harness.tool.session().has_rejected_drafts());
    assert_eq!(alpha(&harness), 0.7);
    harness.click_named("apply");
    assert_eq!(
        harness.tool.session().preview_state(),
        PreviewState::Live,
        "LIVE still describes the accepted definition"
    );
    assert_eq!(accepted_alpha(&harness), 0.7);
    assert!(harness.tool.session_mut().export_text().is_err(), "rejected drafts are not exported");
    harness.fill("parameter:tint:A", "0.6");
    assert!(!harness.tool.session().has_rejected_drafts(), "the repaired draft clears");
    assert_eq!(harness.tool.session().preview_state(), PreviewState::Pending);
    harness.capture("joyfx-editor-live-apply");

    // Turning Live back on applies the pending edit after the delay.
    harness.click_named("live");
    harness.idle(30);
    assert_eq!(harness.tool.session().preview_state(), PreviewState::Live);
    assert_eq!(accepted_alpha(&harness), 0.6);
}

#[test]
fn script_edits_show_diagnostics_and_ctrl_enter_applies() {
    let Some(mut harness) = Harness::new() else {
        return;
    };
    harness.click_named("compose:spawn");
    harness.idle(1);
    // Click inside the editor, select everything, and type an unfinished expression.
    let editor = harness.page().rect("script-editor").expect("the script editor is on the page");
    harness.click(editor.left_top() + egui::vec2(40.0, 20.0));
    harness.key(Key::A, Modifiers::COMMAND);
    harness.type_text("size = (");
    harness.idle(1);
    assert_eq!(harness.tool.session().asset().emitters[0].spawn, "size = (");
    assert_eq!(harness.tool.session().script_diagnostics().0.len(), 1);
    let accepted = harness.tool.session().definition().unwrap().clone();
    harness.key(Key::Enter, Modifiers::COMMAND);
    harness.idle(2);
    assert!(harness.tool.session().error().is_some(), "Ctrl+Enter applied and reported the script error");
    assert!(harness.tool.session().definition().unwrap().ptr_eq(&accepted));
    harness.capture("joyfx-editor-script-error");

    // Completion inserts a call with the cursor inside.
    harness.key(Key::A, Modifiers::COMMAND);
    harness.type_text("size = smo");
    harness.key(Key::Enter, Modifiers::NONE);
    harness.type_text("0, 1, 0.5");
    harness.key(Key::End, Modifiers::NONE);
    harness.type_text(" * 4;");
    harness.idle(1);
    assert_eq!(harness.tool.session().asset().emitters[0].spawn, "size = smoothstep(0, 1, 0.5) * 4;");
    harness.key(Key::Enter, Modifiers::COMMAND);
    harness.idle(2);
    assert!(harness.tool.session().error().is_none(), "{:?}", harness.tool.session().error());
}

#[test]
fn keyboard_shortcuts_and_camera_gestures_drive_the_preview() {
    let Some(mut harness) = Harness::new() else {
        return;
    };
    let region = harness.tool.interface_mut().region().unwrap();
    let center = egui::pos2(region.min.x + (region.size.x * 0.5), region.min.y + (region.size.y * 0.5));
    harness.click(center);
    assert!(harness.tool.session().playing());
    harness.key(Key::Space, Modifiers::NONE);
    assert!(!harness.tool.session().playing(), "Space pauses outside text fields");
    harness.key(Key::R, Modifiers::NONE);
    assert!(harness.tool.session().playing(), "R restarts");

    let yaw = harness.tool.session().viewport.camera().yaw;
    harness.frame(vec![button(center, true)]);
    for step in 1..=5 {
        harness.frame(vec![egui::Event::PointerMoved(center + egui::vec2(12.0 * step as f32, 0.0))]);
    }
    harness.frame(vec![button(center + egui::vec2(60.0, 0.0), false)]);
    assert!(harness.tool.session().viewport.camera().yaw < yaw - 0.2, "dragging orbits");
    let distance = harness.tool.session().viewport.camera().distance;
    harness.frame(vec![egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 100.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    }]);
    assert!(harness.tool.session().viewport.camera().distance < distance, "scrolling away zooms in");
    harness.key(Key::Num0, Modifiers::NONE);
    assert_eq!(harness.tool.session().viewport.camera().yaw, 0.75, "0 resets the orbit");

    // A clicked button gives the keyboard back, and a page field keeps it.
    harness.click_named("restart");
    harness.key(Key::Space, Modifiers::NONE);
    assert!(!harness.tool.session().playing(), "Space still pauses after a click on Restart");
    harness.click_named("parameter:tint:A");
    harness.key(Key::A, Modifiers::COMMAND);
    for (key, text) in [(Key::R, "r"), (Key::Space, " ")] {
        harness.key(key, Modifiers::NONE);
        harness.type_text(text);
    }
    assert!(!harness.tool.session().playing(), "letters typed into a field are not shortcuts");
    harness.key(Key::A, Modifiers::COMMAND);
    harness.type_text("0.4");
    harness.key(Key::Enter, Modifiers::COMMAND);
    harness.idle(1);
    let accepted = harness.tool.session().definition().expect("an accepted effect").asset();
    assert_eq!(accepted.parameters["tint"].default_value().components()[3], 0.4, "Ctrl+Enter applies what was typed");
    assert_eq!(harness.tool.session().preview_state(), PreviewState::Live);
}

#[test]
fn a_slider_drag_is_one_property_undo_and_emitters_are_added_and_selected() {
    let Some(mut harness) = Harness::new() else {
        return;
    };
    let slider = harness.find("parameter:power:slider").expect("the power slider");
    harness.frame(vec![egui::Event::PointerMoved(slider)]);
    harness.frame(vec![button(slider, true)]);
    for step in 1..=4 {
        harness.frame(vec![egui::Event::PointerMoved(slider + egui::vec2(10.0 * step as f32, 0.0))]);
    }
    harness.frame(vec![button(slider + egui::vec2(40.0, 0.0), false)]);
    let power = |harness: &Harness| match &harness.tool.session().asset().parameters["power"] {
        joy_engine::particles::ParticleParameter::Scalar {
            value,
            ..
        } => *value,
        _ => unreachable!(),
    };
    let dragged_power = power(&harness);
    assert!(dragged_power > 1.2, "{dragged_power}");
    harness.click_named("undo-property");
    assert_eq!(power(&harness), 1.0, "the whole drag undoes at once");
    assert!(!harness.tool.session().can_undo());
    harness.click_named("redo-property");
    assert_eq!(power(&harness), dragged_power, "redo restores the whole drag");
    assert!(!harness.tool.session().can_redo());
    harness.click_named("undo-property");
    assert_eq!(power(&harness), 1.0);
    assert!(!harness.tool.session().can_undo());

    // The exact fields beside parameter sliders share the hundredth step for scalar, vector, and color edits.
    for (field, parameter) in [("parameter:power", "power"), ("parameter:wind:X", "wind"), ("parameter:tint:R", "tint")]
    {
        harness.fill(field, "0.5");
        harness.click_named(field);
        harness.idle(1);
        harness.key(Key::ArrowUp, Modifiers::NONE);
        let value = harness.tool.session().asset().parameters[parameter].default_value().components()[0];
        assert_eq!(value, 0.51, "{field} uses hundredths");
        harness.click_named("undo-property");
        harness.click_named("undo-property");
    }

    harness.click_named("add-emitter");
    harness.idle(1);
    harness.click_named("preset:Ring Flash");
    harness.idle(1);
    assert_eq!(harness.tool.session().asset().emitters.len(), 5);
    assert_eq!(harness.tool.session().current_emitter(), 4);
    harness.click_named("emitter:1");
    assert_eq!(harness.tool.session().current_emitter(), 1);

    // A menu choice reaches the selected emitter, whose sprite controls then appear.
    harness.choose("emitter-renderer", "textured");
    assert!(harness.tool.session().asset().emitters[1].renderer.is_textured());
    assert!(harness.find("texture-columns").is_some(), "a textured emitter shows its sprite sheet");
    harness.capture("joyfx-editor-emitters");
}

/// An editor hosting the tool: it owns the page and builds the tool's panels into it.
struct Host {
    tool: JoyfxEditorTool,
    page: EditorPage,
}

impl App for Host {
    fn start(&mut self, context: &mut StartContext<'_>) -> AppResult {
        self.tool.start(context)
    }

    fn simulation(&mut self, frame: &mut Frame<'_>) -> AppResult {
        self.tool.simulation(frame)
    }

    fn render(&mut self, frame: &mut Frame<'_>, target: &mut RenderTarget<'_>) -> AppResult {
        self.tool.render(frame, target)
    }

    fn game_page(&mut self) -> Option<&mut GamePage> {
        Some(self.page.page())
    }

    fn ui(&mut self, context: &egui::Context, frame: &mut Frame<'_>) {
        self.page.build(|ui, fields| self.tool.build_page(ui, fields, context));
        self.tool.ui(context, frame);
    }
}

#[test]
fn hosted_tabs_hide_their_file_chrome() {
    let Some(mut shell) = headless_shell() else {
        return;
    };
    let mut tool = JoyfxEditorTool::with_storage(None);
    let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(WIDTH as f32, HEIGHT as f32));
    tool.set_hosting(ToolHosting::Hosted {
        area,
    });
    let page = EditorPage::new(&[tool.page_styles()]);
    let mut host = Host {
        tool,
        page,
    };
    shell.start(&mut host).expect("host starts");
    for _ in 0..4 {
        shell.step_with_ui(&mut host, egui::RawInput::default()).expect("frame runs");
    }

    assert!(host.game_page().is_some() && host.tool.game_page().is_none(), "a hosted tool draws on its host's page");
    assert!(host.page.page().problems().is_empty(), "{:#?}", host.page.page().problems());
    // The host's toolbar shows Apply and Live through `AuthoringTool::build_toolbar`.
    for name in ["open", "save-effect", "theme", "apply", "live"] {
        assert!(host.page.rect(name).is_none(), "{name} belongs to the host");
    }
    for name in ["asset-name", "emitter:0", "preview-viewport", "parameter:power"] {
        assert!(host.page.rect(name).is_some(), "{name} stays with the tool");
    }
    capture(&shell, "joyfx-editor-hosted");
}
