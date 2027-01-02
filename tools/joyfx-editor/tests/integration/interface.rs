// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The real interface on a headless device with synthetic input: live and explicit apply, script diagnostics, keyboard
//! shortcuts and camera gestures, slider undo, emitter selection, and hosted tabs.

use joy_engine::PageDriver;
use joy_engine::core::color::Color;
use joy_engine::development::page::EditorPage;
use joy_engine::development::{
    AuthoringTool,
    ToolHosting,
};
use joy_engine::game_ui::{
    GamePage,
    PageButton,
    PageModifiers,
};
use joy_engine::math::{
    Rect,
    Vec2,
};
use joy_engine::runtime::theme::active_palette;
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
    WIDTH,
    headless_shell,
    started,
};

type Driver = PageDriver<JoyfxEditorTool>;

/// A point of the project bar that nothing is drawn on.
const PROJECT_BAR: Vec2 = Vec2::new(600.0, 86.0);

/// A palette color as the 8-bit channels of a capture.
fn theme_color(color: Color) -> [u8; 3] {
    let [red, green, blue, _] = color.to_rgba8();
    [red, green, blue]
}

#[test]
fn the_lab_starts_with_the_first_example_live() {
    let Some(mut driver) = started() else { return };
    driver.frames(30);
    driver.capture("joyfx-editor-start");
    let lab = driver.app.session();
    assert!(lab.effect().is_some(), "the first example is applied");
    assert_eq!(lab.asset().name, "Ember Impact");
    assert_eq!(lab.preview_state(), PreviewState::Live);
    assert!(lab.time() > 0.3, "playback runs: {}", lab.time());
    assert!(driver.is_shown("parameter:tint:A"), "parameter fields are named");
    // Opaque Joy panels surround the open preview, which shows the slate editor background behind the particles.
    let panel = theme_color(active_palette().panel);
    assert!(close(driver.pixel(PROJECT_BAR), panel), "project bar {:?}", driver.pixel(PROJECT_BAR));
    let region = driver.app.interface_mut().region().unwrap();
    assert!(region.width() > 500.0 && region.height() > 150.0, "{region:?}");
    let corner = driver.pixel(region.min + Vec2::splat(4.0));
    assert!(!close(corner, panel), "the preview region is open: {corner:?}");
}

/// Whether two colors are within a few 8-bit levels.
fn close(left: [u8; 3], right: [u8; 3]) -> bool {
    left.iter().zip(right).all(|(left, right)| left.abs_diff(right) <= 4)
}

#[test]
fn live_off_cancels_queued_applies_explicit_apply_works_and_invalid_drafts_stay_separate() {
    let Some(mut driver) = started() else { return };
    driver.frames(2);
    let alpha = |driver: &Driver| match &driver.app.session().asset().parameters["tint"] {
        joy_engine::particles::ParticleParameter::Color {
            value,
            ..
        } => value[3],
        _ => unreachable!("tint is a color"),
    };
    let accepted_alpha = |driver: &Driver| match &driver
        .app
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
    driver.fill("parameter:tint:A", "0.8");
    assert_eq!(alpha(&driver), 0.8);
    assert_eq!(driver.app.session().preview_state(), PreviewState::Pending);
    driver.click("live");
    assert!(!driver.app.session().live());
    driver.fill("parameter:tint:A", "0.7");
    driver.frames(70);
    assert_eq!(driver.app.session().preview_state(), PreviewState::Pending, "Live off never applies automatically");
    assert_eq!(alpha(&driver), 0.7, "Live off retains the edited definition");
    assert_eq!(accepted_alpha(&driver), 1.0, "the accepted preview is unchanged");

    // Explicit Apply accepts the definition with Live off.
    driver.click("apply");
    assert_eq!(driver.app.session().preview_state(), PreviewState::Live);
    assert_eq!(accepted_alpha(&driver), 0.7);

    // An out-of-range draft keeps its error, never replaces values, and blocks Apply.
    driver.fill("parameter:tint:A", "2");
    assert!(driver.app.session().has_rejected_drafts());
    assert_eq!(alpha(&driver), 0.7);
    driver.click("apply");
    assert_eq!(
        driver.app.session().preview_state(),
        PreviewState::Live,
        "LIVE still describes the accepted definition"
    );
    assert_eq!(accepted_alpha(&driver), 0.7);
    assert!(driver.app.session_mut().export_text().is_err(), "rejected drafts are not exported");
    driver.fill("parameter:tint:A", "0.6");
    assert!(!driver.app.session().has_rejected_drafts(), "the repaired draft clears");
    assert_eq!(driver.app.session().preview_state(), PreviewState::Pending);
    driver.capture("joyfx-editor-live-apply");

    // Turning Live back on applies the pending edit after the delay.
    driver.click("live");
    driver.frames(30);
    assert_eq!(driver.app.session().preview_state(), PreviewState::Live);
    assert_eq!(accepted_alpha(&driver), 0.6);
}

#[test]
fn script_edits_show_diagnostics_and_ctrl_enter_applies() {
    let Some(mut driver) = started() else { return };
    driver.click("compose:spawn");
    driver.frames(1);
    // Click inside the editor, select everything, and type an unfinished expression.
    let editor = driver.rect("script-editor").expect("the script editor is on the page");
    driver.click_at(editor.min + Vec2::new(40.0, 20.0));
    driver.command("KeyA");
    driver.type_text("size = (");
    driver.frames(1);
    assert_eq!(driver.app.session().asset().emitters[0].spawn, "size = (");
    assert_eq!(driver.app.session().script_diagnostics().0.len(), 1);
    let accepted = driver.app.session().definition().unwrap().clone();
    driver.command("Enter");
    driver.frames(2);
    assert!(driver.app.session().error().is_some(), "Ctrl+Enter applied and reported the script error");
    assert!(driver.app.session().definition().unwrap().ptr_eq(&accepted));
    driver.capture("joyfx-editor-script-error");

    // Completion inserts a call with the cursor inside.
    driver.command("KeyA");
    driver.type_text("size = smo");
    driver.press("Enter", PageModifiers::NONE);
    driver.type_text("0, 1, 0.5");
    driver.press("End", PageModifiers::NONE);
    driver.type_text(" * 4;");
    driver.frames(1);
    assert_eq!(driver.app.session().asset().emitters[0].spawn, "size = smoothstep(0, 1, 0.5) * 4;");
    driver.command("Enter");
    driver.frames(2);
    assert!(driver.app.session().error().is_none(), "{:?}", driver.app.session().error());
}

#[test]
fn keyboard_shortcuts_and_camera_gestures_drive_the_preview() {
    let Some(mut driver) = started() else { return };
    let region = driver.app.interface_mut().region().unwrap();
    let center = region.center();
    driver.click_at(center);
    assert!(driver.app.session().playing());
    driver.press("Space", PageModifiers::NONE);
    assert!(!driver.app.session().playing(), "Space pauses outside text fields");
    driver.press("KeyR", PageModifiers::NONE);
    assert!(driver.app.session().playing(), "R restarts");

    let yaw = driver.app.session().viewport.camera().yaw;
    driver.drag(center, center + Vec2::new(60.0, 0.0), PageButton::Primary);
    assert!(driver.app.session().viewport.camera().yaw < yaw - 0.2, "dragging orbits");
    let distance = driver.app.session().viewport.camera().distance;
    driver.scroll(center, Vec2::new(0.0, -100.0));
    assert!(driver.app.session().viewport.camera().distance < distance, "scrolling away zooms in");
    driver.press("Digit0", PageModifiers::NONE);
    assert_eq!(driver.app.session().viewport.camera().yaw, 0.75, "0 resets the orbit");

    // A clicked button gives the keyboard back, and a page field keeps it.
    driver.click("restart");
    driver.press("Space", PageModifiers::NONE);
    assert!(!driver.app.session().playing(), "Space still pauses after a click on Restart");
    driver.click("parameter:tint:A");
    driver.command("KeyA");
    for (code, text) in [("KeyR", "r"), ("Space", " ")] {
        driver.press(code, PageModifiers::NONE);
        driver.type_text(text);
    }
    assert!(!driver.app.session().playing(), "letters typed into a field are not shortcuts");
    driver.command("KeyA");
    driver.type_text("0.4");
    driver.command("Enter");
    driver.frames(1);
    let accepted = driver.app.session().definition().expect("an accepted effect").asset();
    assert_eq!(accepted.parameters["tint"].default_value().components()[3], 0.4, "Ctrl+Enter applies what was typed");
    assert_eq!(driver.app.session().preview_state(), PreviewState::Live);
}

#[test]
fn a_slider_drag_is_one_property_undo_and_emitters_are_added_and_selected() {
    let Some(mut driver) = started() else { return };
    let slider = driver.center("parameter:power:slider");
    driver.drag(slider, slider + Vec2::new(40.0, 0.0), PageButton::Primary);
    let power = |driver: &Driver| match &driver.app.session().asset().parameters["power"] {
        joy_engine::particles::ParticleParameter::Scalar {
            value,
            ..
        } => *value,
        _ => unreachable!(),
    };
    let dragged_power = power(&driver);
    assert!(dragged_power > 1.2, "{dragged_power}");
    driver.click("undo-property");
    assert_eq!(power(&driver), 1.0, "the whole drag undoes at once");
    assert!(!driver.app.session().can_undo());
    driver.click("redo-property");
    assert_eq!(power(&driver), dragged_power, "redo restores the whole drag");
    assert!(!driver.app.session().can_redo());
    driver.click("undo-property");
    assert_eq!(power(&driver), 1.0);
    assert!(!driver.app.session().can_undo());

    // The exact fields beside parameter sliders share the hundredth step for scalar, vector, and color edits.
    for (field, parameter) in [("parameter:power", "power"), ("parameter:wind:X", "wind"), ("parameter:tint:R", "tint")]
    {
        driver.fill(field, "0.5");
        driver.click(field);
        driver.frames(1);
        driver.press("ArrowUp", PageModifiers::NONE);
        let value = driver.app.session().asset().parameters[parameter].default_value().components()[0];
        assert_eq!(value, 0.51, "{field} uses hundredths");
        driver.click("undo-property");
        driver.click("undo-property");
    }

    driver.click("add-emitter");
    driver.frames(1);
    driver.click("preset:Ring Flash");
    driver.frames(1);
    assert_eq!(driver.app.session().asset().emitters.len(), 5);
    assert_eq!(driver.app.session().current_emitter(), 4);
    driver.click("emitter:1");
    assert_eq!(driver.app.session().current_emitter(), 1);

    // A menu choice reaches the selected emitter, whose sprite controls then appear.
    driver.choose("emitter-renderer", "textured");
    assert!(driver.app.session().asset().emitters[1].renderer.is_textured());
    assert!(driver.is_shown("texture-columns"), "a textured emitter shows its sprite sheet");
    driver.capture("joyfx-editor-emitters");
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

    fn ui(&mut self, frame: &mut Frame<'_>) {
        self.page.build(|ui, fields| self.tool.build_page(ui, fields));
        self.tool.ui(frame);
    }
}

#[test]
fn hosted_tabs_hide_their_file_chrome() {
    let Some(shell) = headless_shell() else { return };
    let mut tool = JoyfxEditorTool::with_storage(None);
    let area = Rect::from_min_size(Vec2::ZERO, Vec2::new(WIDTH as f32, HEIGHT as f32));
    tool.set_hosting(ToolHosting::Hosted {
        area,
    });
    let page = EditorPage::new(&[tool.page_styles()]);
    let host = Host {
        tool,
        page,
    };
    let mut driver = PageDriver::with_shell(shell, host);
    driver.settle();

    assert!(driver.app.tool.game_page().is_none(), "a hosted tool draws on its host's page");
    // The host's toolbar shows Apply and Live through `AuthoringTool::build_toolbar`.
    for name in ["open", "save-effect", "theme", "apply", "live"] {
        assert!(!driver.is_shown(name), "{name} belongs to the host");
    }
    for name in ["asset-name", "emitter:0", "preview-viewport", "parameter:power"] {
        assert!(driver.is_shown(name), "{name} stays with the tool");
    }
    driver.capture("joyfx-editor-hosted");
}
