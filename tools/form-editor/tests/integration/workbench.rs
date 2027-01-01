// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The real tool on a real device, driven through its interface with synthetic input (`HeadlessShell::step_with_ui`):
//! the default study builds and renders through the engine, examples open, parameters edit with undo, panels hide and
//! restore, dialogs close with Escape, and exports write. Needs a GPU adapter (llvmpipe or SwiftShader is enough); without one each test prints
//! a note and returns. Set `JOY_RENDER_CAPTURE_DIR` to keep PNG captures. Native only.
#![cfg(not(target_arch = "wasm32"))]

use form_editor::FormEditor;
use joy_engine::development::ToolHosting;
use joy_engine::egui;
use joy_engine::runtime::Storage;
use joy_engine::{
    HeadlessOptions,
    HeadlessShell,
};

/// Capture width.
pub const WIDTH: u32 = 1280;
/// Capture height.
pub const HEIGHT: u32 = 800;

/// A headless shell with FORM EDITOR's renderer settings, or `None` (with a note) without an adapter.
pub fn shell() -> Option<HeadlessShell> {
    let options = HeadlessOptions {
        width: WIDTH,
        height: HEIGHT,
        renderer: form_editor::shell_options().renderer,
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

/// A standalone FORM EDITOR whose recovery and layout live in a fresh temporary folder.
pub fn lab(name: &str) -> FormEditor {
    let directory = std::env::temp_dir().join(format!("form-editor-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    FormEditor::with_storage(ToolHosting::Standalone, Some(Storage::in_directory(directory)))
}

/// UI input carrying `events`.
pub fn input(events: Vec<egui::Event>) -> egui::RawInput {
    egui::RawInput {
        events,
        ..Default::default()
    }
}

/// Frames a new page takes to measure its panes and then the space in them for the preview.
const LAYOUT_FRAMES: usize = 2;

/// Run UI frames until builds settle (at most `limit` frames), finishing outstanding builds between frames.
pub fn settle(shell: &mut HeadlessShell, lab: &mut FormEditor, limit: usize) {
    for _ in 0..LAYOUT_FRAMES {
        shell.step_with_ui(lab, input(Vec::new())).expect("layout frame");
    }
    for _ in 0..limit {
        lab.finish_build();
        shell.step_with_ui(lab, input(Vec::new())).expect("UI frame");
        if !lab.session().compiling() && !lab.session().rebuild_scheduled() {
            break;
        }
    }
    shell.step_with_ui(lab, input(Vec::new())).expect("settled frame");
}

/// Save the latest frame as `name` when captures are requested, and return its pixels.
pub fn capture(shell: &HeadlessShell, name: &str) -> Vec<u8> {
    if let Ok(directory) = std::env::var("JOY_RENDER_CAPTURE_DIR") {
        std::fs::create_dir_all(&directory).expect("capture directory");
        shell.save_png(&std::path::Path::new(&directory).join(format!("{name}.png"))).expect("png written");
    }
    shell.capture().expect("readback")
}

/// The RGB of a pixel.
pub fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 3] {
    let offset = ((y * WIDTH + x) * 4) as usize;
    [pixels[offset], pixels[offset + 1], pixels[offset + 2]]
}

#[test]
fn the_default_study_builds_and_renders_through_the_engine() {
    let Some(mut shell) = shell() else {
        return;
    };
    let mut lab = lab("default");
    shell.start(&mut lab).expect("FORM EDITOR starts");
    settle(&mut shell, &mut lab, 30);
    assert_page_is_sound(&mut lab);
    let pixels = capture(&shell, "form-editor-default");
    let session = lab.session();
    assert!(session.data().is_some(), "{:?}", session.status());
    assert_eq!(session.name, "Wave study");
    assert!(lab.viewport().has_environment(), "the studio environment is prepared");
    let pane = lab.viewport().pane().expect("the preview has a pane");
    // The wave surface fills the middle of the preview with warm tones.
    let center = pane.min + (pane.size * 0.5);
    let middle = pixel(&pixels, center.x as u32, center.y as u32);
    assert!(middle[0] > middle[2], "the tinted surface is warm at the preview center: {middle:?}");
}

/// The standalone page reports no problems of its own, such as a name used twice or a style it cannot read.
pub fn assert_page_is_sound(lab: &mut FormEditor) {
    let problems = lab.page().expect("a standalone tool owns its page").page().problems();
    assert!(problems.is_empty(), "the page reports no problems: {problems:#?}");
}

/// Click the control called `name` on the page, scrolling to it first.
pub fn click_control(shell: &mut HeadlessShell, lab: &mut FormEditor, name: &str) {
    lab.page().expect("a standalone tool owns its page").page().reveal(name);
    shell.step_with_ui(lab, input(Vec::new())).unwrap();
    let rect = lab.control_rect(name).unwrap_or_else(|| panic!("no control named {name}"));
    click(shell, lab, rect.center());
    shell.step_with_ui(lab, input(Vec::new())).unwrap();
}

/// Press and release the primary button at `position`.
pub fn click(shell: &mut HeadlessShell, lab: &mut FormEditor, position: egui::Pos2) {
    let button = |pressed| egui::Event::PointerButton {
        pos: position,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    shell.step_with_ui(lab, input(vec![egui::Event::PointerMoved(position)])).unwrap();
    shell.step_with_ui(lab, input(vec![button(true)])).unwrap();
    shell.step_with_ui(lab, input(vec![button(false)])).unwrap();
}

/// Drag with `button` from `from` to `to` in ten steps.
pub fn drag(
    shell: &mut HeadlessShell,
    lab: &mut FormEditor,
    from: egui::Pos2,
    to: egui::Pos2,
    button: egui::PointerButton,
) {
    let event = |pos, pressed| egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    shell.step_with_ui(lab, input(vec![egui::Event::PointerMoved(from)])).unwrap();
    shell.step_with_ui(lab, input(vec![event(from, true)])).unwrap();
    for step in 1..=10 {
        let position = from + ((to - from) * (step as f32 / 10.0));
        shell.step_with_ui(lab, input(vec![egui::Event::PointerMoved(position)])).unwrap();
    }
    shell.step_with_ui(lab, input(vec![event(to, false)])).unwrap();
}

/// Press a key with modifiers.
pub fn key(shell: &mut HeadlessShell, lab: &mut FormEditor, key: egui::Key, modifiers: egui::Modifiers) {
    let event = |pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    };
    shell.step_with_ui(lab, input(vec![event(true)])).unwrap();
    shell.step_with_ui(lab, input(vec![event(false)])).unwrap();
}

/// Type text into the focused field.
pub fn type_text(shell: &mut HeadlessShell, lab: &mut FormEditor, text: &str) {
    shell.step_with_ui(lab, input(vec![egui::Event::Text(text.to_owned())])).unwrap();
}

/// The FORM EDITOR fixture with variants, document maps, and a masked material.
fn variant_study() -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/variant-study.forminst"),
    )
    .expect("fixture")
}

#[test]
fn examples_and_documents_render_their_materials_through_the_engine() {
    let Some(mut shell) = shell() else {
        return;
    };
    let mut lab = lab("examples");
    shell.start(&mut lab).expect("FORM EDITOR starts");
    settle(&mut shell, &mut lab, 30);
    let wave = capture(&shell, "form-editor-wave-study");

    lab.open_example("assets/examples/material-studio.form").unwrap();
    assert!(!lab.confirmation_pending(), "an unedited study is replaced without asking");
    settle(&mut shell, &mut lab, 40);
    let studio = capture(&shell, "form-editor-material-studio");
    assert_eq!(lab.session().name, "Material studio");
    assert!(lab.session().data().unwrap().materials.len() >= 6, "five finishes plus Default");
    assert!(difference(&wave, &studio) > 2.0, "the preview shows the new study");

    lab.open_example("assets/examples/vessel-workshop.form").unwrap();
    settle(&mut shell, &mut lab, 40);
    capture(&shell, "form-editor-vessel-workshop");
    assert_eq!(lab.session().name, "Vessel workshop");

    lab.open_file("variant-study.forminst", &variant_study());
    settle(&mut shell, &mut lab, 40);
    let variants = capture(&shell, "form-editor-variant-study");
    let session = lab.session();
    assert_eq!(session.variants().len(), 2);
    assert_eq!(session.materials().len(), 3, "Default, Checker, and Lattice");
    assert!(lab.gpu_error().is_none(), "document maps decode: {:?}", lab.gpu_error());
    let asset = &lab.viewport().scene().iter().next().unwrap().1.asset;
    let textured_mask = asset
        .submeshes()
        .iter()
        .map(|submesh| &asset.materials()[submesh.slot])
        .any(|material| material.masks() && material.texture("baseColor").is_some());
    assert!(textured_mask, "the lattice is masked");

    // Applying a take replaces overrides and rebuilds; the palette stays shared.
    lab.session_mut().apply_variant(1).unwrap();
    settle(&mut shell, &mut lab, 40);
    let copper = capture(&shell, "form-editor-variant-study-copper");
    assert!(lab.session().overrides().contains_key("finish"));
    assert_eq!(lab.session().materials().len(), 3);
    assert!(difference(&variants, &copper) > 0.3, "the take changes the preview");
}

#[test]
fn parameters_edit_through_the_inspector_with_property_undo() {
    let Some(mut shell) = shell() else {
        return;
    };
    let mut lab = lab("parameters");
    shell.start(&mut lab).expect("FORM EDITOR starts");
    settle(&mut shell, &mut lab, 30);
    let before = lab.session().data().unwrap().positions.clone();

    // Type an exact height into HEIGHT's field.
    let height = lab.parameter_rect("height").expect("HEIGHT is drawn");
    click(&mut shell, &mut lab, height.center());
    key(&mut shell, &mut lab, egui::Key::A, egui::Modifiers::COMMAND);
    type_text(&mut shell, &mut lab, "4.2");
    key(&mut shell, &mut lab, egui::Key::Enter, egui::Modifiers::NONE);
    settle(&mut shell, &mut lab, 30);
    capture(&shell, "form-editor-parameter-edited");
    assert_eq!(lab.session().overrides().get("height").and_then(|value| value.as_f64()), Some(4.2));
    assert_ne!(lab.session().data().unwrap().positions, before, "the edit rebuilt the surface");
    assert!(lab.session().can_undo_properties());

    // Undo property restores the script default without touching the source.
    let source = lab.session().source.clone();
    let undo = lab.parameter_rect("undo").expect("Undo property is drawn");
    click(&mut shell, &mut lab, undo.center());
    settle(&mut shell, &mut lab, 30);
    assert!(lab.session().overrides().get("height").is_none(), "{:?}", lab.session().overrides());
    assert_eq!(lab.session().source, source);
    assert!(lab.session().can_redo_properties());

    // Search filters groups by title.
    let search = lab.parameter_rect("search").unwrap();
    click(&mut shell, &mut lab, search.center());
    type_text(&mut shell, &mut lab, "freq");
    shell.step_with_ui(&mut lab, input(Vec::new())).unwrap();
    assert!(lab.parameter_rect("frequency").is_some());
    assert!(lab.parameter_rect("height").is_none(), "HEIGHT is filtered out");
}

#[test]
fn panels_hide_and_restore_without_hiding_the_header() {
    let Some(mut shell) = shell() else {
        return;
    };
    let mut lab = lab("panels");
    shell.start(&mut lab).expect("FORM EDITOR starts");
    settle(&mut shell, &mut lab, 20);
    assert!(lab.control_rect("pane-left").is_some() && lab.control_rect("pane-right").is_some());

    // View → Script hides the script panel.
    click_control(&mut shell, &mut lab, "view");
    click_control(&mut shell, &mut lab, "panel:Script");
    key(&mut shell, &mut lab, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(lab.control_rect("panel:Script").is_none(), "Escape closes the View menu");
    shell.step_with_ui(&mut lab, input(Vec::new())).unwrap();
    capture(&shell, "form-editor-script-hidden");
    assert!(lab.control_rect("pane-left").is_none(), "the script panel is hidden");
    let preview = lab.viewport().pane().unwrap();
    assert!(preview.min.x < 5.0, "the preview takes the freed width: {preview:?}");

    // At least one panel always stays visible.
    use joy_engine::development::PaneSide;
    lab.layout_mut().set_collapsed(PaneSide::Right, true);
    assert!(!lab.layout_mut().set_collapsed(PaneSide::Center, true), "the last visible panel stays");
    lab.layout_mut().set_collapsed(PaneSide::Left, false);
    lab.layout_mut().set_collapsed(PaneSide::Right, false);

    // Nothing hides the header: there is no Maximize, and the panes always start below the project bar.
    shell.step_with_ui(&mut lab, input(Vec::new())).unwrap();
    assert!(lab.control_rect("maximize").is_none(), "FORM EDITOR offers no Maximize");
    lab.layout_mut().set_maximized(true);
    shell.step_with_ui(&mut lab, input(Vec::new())).unwrap();
    assert!(!lab.layout().maximized());
    assert!(lab.control_rect("pane-left").unwrap().top() > 50.0, "the header and project bar stay visible");

    // Escape cancels the Save dialog without writing.
    key(&mut shell, &mut lab, egui::Key::S, egui::Modifiers::COMMAND);
    assert!(lab.artifact_dialog().is_open(), "Ctrl/Cmd+S opens Save");
    capture(&shell, "form-editor-save-dialog");
    key(&mut shell, &mut lab, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(!lab.artifact_dialog().is_open(), "Escape cancels Save");

    // Recipes and the Script Reference are separate pages.
    use form_editor::reference_dialog::ReferencePage;
    click_control(&mut shell, &mut lab, "recipes");
    assert_eq!(lab.reference_dialog().page(), Some(ReferencePage::Recipes));
    key(&mut shell, &mut lab, egui::Key::Escape, egui::Modifiers::NONE);
    click_control(&mut shell, &mut lab, "script-reference");
    assert_eq!(lab.reference_dialog().page(), Some(ReferencePage::ScriptReference));
}

#[test]
fn the_preview_orbits_zooms_and_inspects_with_pointer_input() {
    let Some(mut shell) = shell() else {
        return;
    };
    let mut lab = lab("viewport");
    shell.start(&mut lab).expect("FORM EDITOR starts");
    settle(&mut shell, &mut lab, 30);
    let pane = lab.viewport().pane().unwrap();
    let center = egui::pos2(pane.min.x + pane.size.x * 0.5, pane.min.y + pane.size.y * 0.5);

    let yaw = lab.viewport().camera.yaw;
    drag(&mut shell, &mut lab, center, center + egui::vec2(120.0, 0.0), egui::PointerButton::Primary);
    assert!((lab.viewport().camera.yaw - (yaw - 120.0 * 0.007)).abs() < 0.05, "drag orbits");
    let target = lab.viewport().camera.target;
    drag(&mut shell, &mut lab, center, center + egui::vec2(0.0, 80.0), egui::PointerButton::Secondary);
    assert_ne!(lab.viewport().camera.target, target, "secondary drag pans");

    let distance = lab.viewport().camera.distance;
    shell
        .step_with_ui(
            &mut lab,
            input(vec![
                egui::Event::PointerMoved(center),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -100.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::NONE,
                },
            ]),
        )
        .unwrap();
    assert!(lab.viewport().camera.distance > distance, "wheel down zooms out");

    // Clicking an authored point selects it in the attribute table.
    shell.step_with_ui(&mut lab, input(Vec::new())).unwrap();
    let data = lab.session().data().unwrap().clone();
    let camera = lab.viewport().pane_camera().unwrap();
    let frame = joy_engine::rendering::Camera::camera_frame(&camera, 1.0);
    let size = joy_engine::math::Vec2::new(WIDTH as f32, HEIGHT as f32);
    let index = 2000;
    let position = joy_engine::math::Vec3::new(
        data.positions[index * 3] as f32,
        data.positions[index * 3 + 1] as f32,
        data.positions[index * 3 + 2] as f32,
    );
    let screen = joy_engine::rendering::project_to_viewport(position, frame.view_projection(), size).unwrap();
    click(&mut shell, &mut lab, egui::pos2(screen.x, screen.y));
    shell.step_with_ui(&mut lab, input(Vec::new())).unwrap();
    capture(&shell, "form-editor-inspected");
    let selected = lab.inspection().selected().expect("an element is selected");
    let location = lab.viewport().inspection.locations[selected];
    let chosen = joy_engine::rendering::project_to_viewport(
        joy_engine::math::Vec3::new(location[0] as f32, location[1] as f32, location[2] as f32),
        frame.view_projection(),
        size,
    )
    .unwrap();
    assert!(chosen.distance(screen) <= 12.0, "the nearest element within the picking radius is selected");

    // What the page draws over the preview takes its own clicks rather than passing them to the scene.
    click_control(&mut shell, &mut lab, "form-title");
    assert!(lab.control_rect("form-title-info").is_some(), "the study's title opens its description");
    assert_eq!(lab.inspection().selected(), Some(selected), "the selection stays");
    assert_page_is_sound(&mut lab);
}

#[test]
fn failed_builds_keep_the_last_accepted_geometry_and_offer_go_to_error() {
    let Some(mut shell) = shell() else {
        return;
    };
    let mut lab = lab("failure");
    shell.start(&mut lab).expect("FORM EDITOR starts");
    settle(&mut shell, &mut lab, 30);
    let accepted = lab.session().data().unwrap().clone();
    lab.session_mut().source.push_str("\nlet broken = missing\n");
    lab.session_mut().source_changed();
    settle(&mut shell, &mut lab, 30);
    capture(&shell, "form-editor-build-failed");
    let session = lab.session();
    assert_eq!(session.preview_state(), form_editor::session::PreviewState::Failed);
    assert!(session.status().message.contains("Previous preview retained"), "{:?}", session.status());
    assert_eq!(session.data(), Some(&accepted), "exports keep the last accepted build");
    assert_eq!(session.preview_text(), "Preview failed · last accepted geometry");
    assert!(lab.control_rect("go-to-error").is_some(), "Go to error is offered");
    assert!(session.export(form_editor::session::ExportFormat::Glb).is_ok());
}

#[test]
fn browser_recovery_restores_the_study_with_replacement_protection() {
    let directory = std::env::temp_dir().join(format!("form-editor-test-recovery-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    let storage = || Some(Storage::in_directory(directory.clone()));
    let mut first = FormEditor::with_storage(ToolHosting::Standalone, storage());
    first.session_mut().set_override("height", Some(joy_engine::serde_json::json!(3)));
    assert_eq!(first.session().save_state().unwrap().0, "Browser recovery updated");
    let second = FormEditor::with_storage(ToolHosting::Standalone, storage());
    assert_eq!(second.session().overrides().get("height"), Some(&joy_engine::serde_json::json!(3)));
    assert!(second.session().has_edits(), "recovery may be the only copy");
    let hosted = FormEditor::with_storage(
        ToolHosting::Hosted {
            area: egui::Rect::NOTHING,
        },
        storage(),
    );
    assert!(!hosted.session().recovers(), "hosted tools leave files to the editor");
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn preview_lighting_never_changes_documents_or_exports() {
    let Some(mut shell) = shell() else {
        return;
    };
    let mut lab = lab("lighting");
    shell.start(&mut lab).expect("FORM EDITOR starts");
    settle(&mut shell, &mut lab, 30);
    let lit = capture(&shell, "form-editor-lighting-default");
    let document = lab.session().save_contents(form_editor::session::SaveFormat::Instance).unwrap();
    let glb = lab.session().export(form_editor::session::ExportFormat::Glb).unwrap();
    let mut settings = lab.viewport().lighting();
    settings.direction_x = -0.8;
    settings.intensity = 8.0;
    settings.color_b = 0.2;
    settings.environment_rotation = 2.0;
    lab.viewport_mut().set_lighting(settings).unwrap();
    assert!(
        lab.viewport_mut()
            .set_lighting(form_editor::rendering::preview_lighting::PreviewLightingSettings {
                intensity: 99.0,
                ..settings
            })
            .is_err()
    );
    shell.step_with_ui(&mut lab, input(Vec::new())).unwrap();
    let relit = capture(&shell, "form-editor-lighting-changed");
    assert!(difference(&lit, &relit) > 0.5, "lighting changes the preview");
    assert_eq!(lab.session().save_contents(form_editor::session::SaveFormat::Instance).unwrap(), document);
    assert_eq!(lab.session().export(form_editor::session::ExportFormat::Glb).unwrap(), glb);
}

/// Mean absolute per-channel difference between two captures.
pub fn difference(left: &[u8], right: &[u8]) -> f32 {
    let total: u64 = left.iter().zip(right).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
    total as f32 / left.len() as f32
}

#[test]
fn the_studio_light_casts_directional_shadows() {
    let Some(mut shell) = shell() else {
        return;
    };
    let mut lab = lab("shadows");
    shell.start(&mut lab).expect("FORM EDITOR starts");
    lab.open_example("assets/examples/material-studio.form").unwrap();
    settle(&mut shell, &mut lab, 40);
    let shadowed = capture(&shell, "form-editor-shadows-on");
    assert!(shell.renderer().diagnostics().shadows_active, "the studio light casts");
    let mut settings = lab.viewport().lighting();
    settings.casts_shadow = false;
    lab.viewport_mut().set_lighting(settings).unwrap();
    shell.step_with_ui(&mut lab, input(Vec::new())).unwrap();
    let unshadowed = capture(&shell, "form-editor-shadows-off");
    assert!(!shell.renderer().diagnostics().shadows_active);
    // Only the preview counts; the interface around it can differ between two frames.
    let pane = lab.viewport().pane().expect("the preview is drawn");
    let mut darkened = 0;
    for y in (pane.min.y as u32)..((pane.min.y + pane.size.y) as u32) {
        for x in (pane.min.x as u32)..((pane.min.x + pane.size.x) as u32) {
            let brightness = |pixels: &[u8]| pixel(pixels, x, y).iter().map(|channel| u32::from(*channel)).sum::<u32>();
            darkened += u32::from(brightness(&shadowed) + 15 < brightness(&unshadowed));
        }
    }
    assert!(darkened > 250, "shadows darken the floor: {darkened} pixels");
}
