// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The real tool on a real device, driven through its page with a `PageDriver`:
//! the default study builds and renders through the engine, examples open, parameters edit with undo, panels hide and
//! restore, dialogs close with Escape, and exports write. Needs a GPU adapter (llvmpipe or SwiftShader is enough); without one each test prints
//! a note and returns. Set `JOY_CAPTURE_DIR` to keep PNG captures. Native only.
#![cfg(not(target_arch = "wasm32"))]

use form_editor::FormEditor;
use joy_engine::development::ToolHosting;
use joy_engine::game_ui::{
    PageButton,
    PageModifiers,
};
use joy_engine::math::{
    Rect,
    Vec2,
};
use joy_engine::runtime::Storage;
use joy_engine::{
    HeadlessOptions,
    PageDriver,
};

/// Capture width.
const WIDTH: u32 = 1280;
/// Capture height.
const HEIGHT: u32 = 800;

/// The most frames a build may take to start and settle.
const BUILD_FRAMES: u32 = 40;

type Driver = PageDriver<FormEditor>;

/// A standalone FORM EDITOR, started and built, whose recovery and layout live in a fresh temporary folder; `None` (with
/// a note) without an adapter.
fn started(name: &str) -> Option<Driver> {
    let directory = std::env::temp_dir().join(format!("form-editor-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    let options = HeadlessOptions {
        width: WIDTH,
        height: HEIGHT,
        renderer: form_editor::shell_options().renderer,
        ..HeadlessOptions::default()
    };
    let lab = FormEditor::with_storage(ToolHosting::Standalone, Some(Storage::in_directory(directory)));
    let mut driver = Driver::start(options, lab)?;
    build(&mut driver);
    Some(driver)
}

/// Run frames until builds settle, finishing outstanding builds between frames.
fn build(driver: &mut Driver) {
    driver.settle();
    for _ in 0..BUILD_FRAMES {
        driver.app.finish_build();
        driver.frames(1);
        if !driver.app.session().compiling() && !driver.app.session().rebuild_scheduled() {
            break;
        }
    }
    driver.frames(1);
}

/// Save the latest frame as `name` when captures are requested, and return its pixels.
fn capture(driver: &Driver, name: &str) -> Vec<u8> {
    driver.capture(name);
    driver.shell.capture().expect("the frame reads back")
}

/// The RGB of a pixel.
fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 3] {
    let offset = ((y * WIDTH + x) * 4) as usize;
    [pixels[offset], pixels[offset + 1], pixels[offset + 2]]
}

#[test]
fn the_default_study_builds_and_renders_through_the_engine() {
    let Some(mut driver) = started("default") else { return };
    assert_page_is_sound(&mut driver);
    let pixels = capture(&driver, "form-editor-default");
    let session = driver.app.session();
    assert!(session.data().is_some(), "{:?}", session.status());
    assert_eq!(session.name, "Wave study");
    assert!(driver.app.viewport().has_environment(), "the studio environment is prepared");
    let pane = driver.app.viewport().pane().expect("the preview has a pane");
    // The wave surface fills the middle of the preview with warm tones.
    let center = pane.center();
    let middle = pixel(&pixels, center.x as u32, center.y as u32);
    assert!(middle[0] > middle[2], "the tinted surface is warm at the preview center: {middle:?}");
}

/// The page reports no problems of its own, such as a name used twice or a style it cannot read.
fn assert_page_is_sound(driver: &mut Driver) {
    assert_eq!(driver.page().problems(), Vec::<String>::new());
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
    let Some(mut driver) = started("examples") else { return };
    let wave = capture(&driver, "form-editor-wave-study");

    driver.app.open_example("assets/examples/material-studio.form").unwrap();
    assert!(!driver.app.confirmation_pending(), "an unedited study is replaced without asking");
    build(&mut driver);
    let studio = capture(&driver, "form-editor-material-studio");
    assert_eq!(driver.app.session().name, "Material studio");
    assert!(driver.app.session().data().unwrap().materials.len() >= 6, "five finishes plus Default");
    assert!(difference(&wave, &studio) > 2.0, "the preview shows the new study");

    driver.app.open_example("assets/examples/vessel-workshop.form").unwrap();
    build(&mut driver);
    capture(&driver, "form-editor-vessel-workshop");
    assert_eq!(driver.app.session().name, "Vessel workshop");

    driver.app.open_file("variant-study.forminst", &variant_study());
    build(&mut driver);
    let variants = capture(&driver, "form-editor-variant-study");
    let session = driver.app.session();
    assert_eq!(session.variants().len(), 2);
    assert_eq!(session.materials().len(), 3, "Default, Checker, and Lattice");
    assert!(driver.app.gpu_error().is_none(), "document maps decode: {:?}", driver.app.gpu_error());
    let asset = &driver.app.viewport().scene().iter().next().unwrap().1.asset;
    let textured_mask = asset
        .submeshes()
        .iter()
        .map(|submesh| &asset.materials()[submesh.slot])
        .any(|material| material.masks() && material.texture("baseColor").is_some());
    assert!(textured_mask, "the lattice is masked");

    // Applying a take replaces overrides and rebuilds; the palette stays shared.
    driver.app.session_mut().apply_variant(1).unwrap();
    build(&mut driver);
    let copper = capture(&driver, "form-editor-variant-study-copper");
    assert!(driver.app.session().overrides().contains_key("finish"));
    assert_eq!(driver.app.session().materials().len(), 3);
    assert!(difference(&variants, &copper) > 0.3, "the take changes the preview");
}

#[test]
fn parameters_edit_through_the_inspector_with_property_undo() {
    let Some(mut driver) = started("parameters") else { return };
    let before = driver.app.session().data().unwrap().positions.clone();

    // Type an exact height into HEIGHT's field.
    let height = driver.app.parameter_rect("height").expect("HEIGHT is drawn");
    driver.click_at(height.center());
    driver.command("KeyA");
    driver.type_text("4.2");
    driver.press("Enter", PageModifiers::NONE);
    build(&mut driver);
    capture(&driver, "form-editor-parameter-edited");
    assert_eq!(driver.app.session().overrides().get("height").and_then(|value| value.as_f64()), Some(4.2));
    assert_ne!(driver.app.session().data().unwrap().positions, before, "the edit rebuilt the surface");
    assert!(driver.app.session().can_undo_properties());

    // Undo property restores the script default without touching the source.
    let source = driver.app.session().source.clone();
    let undo = driver.app.parameter_rect("undo").expect("Undo property is drawn");
    driver.click_at(undo.center());
    build(&mut driver);
    assert!(driver.app.session().overrides().get("height").is_none(), "{:?}", driver.app.session().overrides());
    assert_eq!(driver.app.session().source, source);
    assert!(driver.app.session().can_redo_properties());

    // Search filters groups by title.
    let search = driver.app.parameter_rect("search").unwrap();
    driver.click_at(search.center());
    driver.type_text("freq");
    driver.frames(1);
    assert!(driver.app.parameter_rect("frequency").is_some());
    assert!(driver.app.parameter_rect("height").is_none(), "HEIGHT is filtered out");
}

#[test]
fn panels_hide_and_restore_without_hiding_the_header() {
    let Some(mut driver) = started("panels") else { return };
    assert!(driver.app.control_rect("pane-left").is_some() && driver.app.control_rect("pane-right").is_some());

    // View → Script hides the script panel.
    driver.click("view");
    driver.click("panel:Script");
    driver.press("Escape", PageModifiers::NONE);
    assert!(driver.app.control_rect("panel:Script").is_none(), "Escape closes the View menu");
    driver.frames(1);
    capture(&driver, "form-editor-script-hidden");
    assert!(driver.app.control_rect("pane-left").is_none(), "the script panel is hidden");
    let preview = driver.app.viewport().pane().unwrap();
    assert!(preview.min.x < 5.0, "the preview takes the freed width: {preview:?}");

    // At least one panel always stays visible.
    use joy_engine::development::PaneSide;
    driver.app.layout_mut().set_collapsed(PaneSide::Right, true);
    assert!(!driver.app.layout_mut().set_collapsed(PaneSide::Center, true), "the last visible panel stays");
    driver.app.layout_mut().set_collapsed(PaneSide::Left, false);
    driver.app.layout_mut().set_collapsed(PaneSide::Right, false);

    // Nothing hides the header: there is no Maximize, and the panes always start below the project bar.
    driver.frames(1);
    assert!(driver.app.control_rect("maximize").is_none(), "FORM EDITOR offers no Maximize");
    driver.app.layout_mut().set_maximized(true);
    driver.frames(1);
    assert!(!driver.app.layout().maximized());
    assert!(driver.app.control_rect("pane-left").unwrap().min.y > 50.0, "the header and project bar stay visible");

    // Escape cancels the Save dialog without writing.
    driver.command("KeyS");
    assert!(driver.app.artifact_dialog().is_open(), "Ctrl/Cmd+S opens Save");
    capture(&driver, "form-editor-save-dialog");
    driver.press("Escape", PageModifiers::NONE);
    assert!(!driver.app.artifact_dialog().is_open(), "Escape cancels Save");

    // Recipes and the Script Reference are separate pages.
    use form_editor::reference_dialog::ReferencePage;
    driver.click("recipes");
    assert_eq!(driver.app.reference_dialog().page(), Some(ReferencePage::Recipes));
    driver.press("Escape", PageModifiers::NONE);
    driver.click("script-reference");
    assert_eq!(driver.app.reference_dialog().page(), Some(ReferencePage::ScriptReference));
}

#[test]
fn the_preview_orbits_zooms_and_inspects_with_pointer_input() {
    let Some(mut driver) = started("viewport") else { return };
    let pane = driver.app.viewport().pane().unwrap();
    let center = pane.center();

    let yaw = driver.app.viewport().camera.yaw;
    driver.drag(center, center + Vec2::new(120.0, 0.0), PageButton::Primary);
    assert!((driver.app.viewport().camera.yaw - (yaw - 120.0 * 0.007)).abs() < 0.05, "drag orbits");
    let target = driver.app.viewport().camera.target;
    driver.drag(center, center + Vec2::new(0.0, 80.0), PageButton::Secondary);
    assert_ne!(driver.app.viewport().camera.target, target, "secondary drag pans");

    let distance = driver.app.viewport().camera.distance;
    driver.scroll(center, Vec2::new(0.0, 100.0));
    assert!(driver.app.viewport().camera.distance > distance, "wheel down zooms out");

    // Clicking an authored point selects it in the attribute table.
    driver.frames(1);
    let data = driver.app.session().data().unwrap().clone();
    let camera = driver.app.viewport().pane_camera().unwrap();
    let frame = joy_engine::rendering::Camera::camera_frame(&camera, 1.0);
    let size = Vec2::new(WIDTH as f32, HEIGHT as f32);
    let index = 2000;
    let position = joy_engine::math::Vec3::new(
        data.positions[index * 3] as f32,
        data.positions[index * 3 + 1] as f32,
        data.positions[index * 3 + 2] as f32,
    );
    let screen = joy_engine::rendering::project_to_viewport(position, frame.view_projection(), size).unwrap();
    driver.click_at(screen);
    driver.frames(1);
    capture(&driver, "form-editor-inspected");
    let selected = driver.app.inspection().selected().expect("an element is selected");
    let location = driver.app.viewport().inspection.locations[selected];
    let chosen = joy_engine::rendering::project_to_viewport(
        joy_engine::math::Vec3::new(location[0] as f32, location[1] as f32, location[2] as f32),
        frame.view_projection(),
        size,
    )
    .unwrap();
    assert!(chosen.distance(screen) <= 12.0, "the nearest element within the picking radius is selected");

    // What the page draws over the preview takes its own clicks rather than passing them to the scene.
    driver.click("form-title");
    assert!(driver.app.control_rect("form-title-info").is_some(), "the study's title opens its description");
    assert_eq!(driver.app.inspection().selected(), Some(selected), "the selection stays");
    assert_page_is_sound(&mut driver);
}

#[test]
fn failed_builds_keep_the_last_accepted_geometry_and_offer_go_to_error() {
    let Some(mut driver) = started("failure") else { return };
    let accepted = driver.app.session().data().unwrap().clone();
    driver.app.session_mut().source.push_str("\nlet broken = missing\n");
    driver.app.session_mut().source_changed();
    build(&mut driver);
    capture(&driver, "form-editor-build-failed");
    let session = driver.app.session();
    assert_eq!(session.preview_state(), form_editor::session::PreviewState::Failed);
    assert!(session.status().message.contains("Previous preview retained"), "{:?}", session.status());
    assert_eq!(session.data(), Some(&accepted), "exports keep the last accepted build");
    assert_eq!(session.preview_text(), "Preview failed · last accepted geometry");
    assert!(driver.app.control_rect("go-to-error").is_some(), "Go to error is offered");
    assert!(session.export(form_editor::session::ExportFormat::Glb).is_ok());
}

#[test]
fn recovery_restores_the_study_with_replacement_protection() {
    let directory = std::env::temp_dir().join(format!("form-editor-test-recovery-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    let storage = || Some(Storage::in_directory(directory.clone()));
    let mut first = FormEditor::with_storage(ToolHosting::Standalone, storage());
    first.session_mut().set_override("height", Some(joy_engine::serde_json::json!(3)));
    assert_eq!(first.session().save_state().unwrap().0, "Recovery copy updated");
    let second = FormEditor::with_storage(ToolHosting::Standalone, storage());
    assert_eq!(second.session().overrides().get("height"), Some(&joy_engine::serde_json::json!(3)));
    assert!(second.session().has_edits(), "recovery may be the only copy");
    let hosted = FormEditor::with_storage(
        ToolHosting::Hosted {
            area: Rect::NOTHING,
        },
        storage(),
    );
    assert!(!hosted.session().recovers(), "hosted tools leave files to the editor");
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn preview_lighting_never_changes_documents_or_exports() {
    let Some(mut driver) = started("lighting") else { return };
    let lit = capture(&driver, "form-editor-lighting-default");
    let document = driver.app.session().save_contents(form_editor::session::SaveFormat::Instance).unwrap();
    let glb = driver.app.session().export(form_editor::session::ExportFormat::Glb).unwrap();
    let mut settings = driver.app.viewport().lighting();
    settings.direction_x = -0.8;
    settings.intensity = 8.0;
    settings.color_b = 0.2;
    settings.environment_rotation = 2.0;
    driver.app.viewport_mut().set_lighting(settings).unwrap();
    assert!(
        driver
            .app
            .viewport_mut()
            .set_lighting(form_editor::rendering::preview_lighting::PreviewLightingSettings {
                intensity: 99.0,
                ..settings
            })
            .is_err()
    );
    driver.frames(1);
    let relit = capture(&driver, "form-editor-lighting-changed");
    assert!(difference(&lit, &relit) > 0.5, "lighting changes the preview");
    assert_eq!(driver.app.session().save_contents(form_editor::session::SaveFormat::Instance).unwrap(), document);
    assert_eq!(driver.app.session().export(form_editor::session::ExportFormat::Glb).unwrap(), glb);
}

/// Mean absolute per-channel difference between two captures.
fn difference(left: &[u8], right: &[u8]) -> f32 {
    let total: u64 = left.iter().zip(right).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
    total as f32 / left.len() as f32
}

#[test]
fn the_studio_light_casts_directional_shadows() {
    let Some(mut driver) = started("shadows") else { return };
    driver.app.open_example("assets/examples/material-studio.form").unwrap();
    build(&mut driver);
    let shadowed = capture(&driver, "form-editor-shadows-on");
    assert!(driver.shell.renderer().diagnostics().shadows_active, "the studio light casts");
    let mut settings = driver.app.viewport().lighting();
    settings.casts_shadow = false;
    driver.app.viewport_mut().set_lighting(settings).unwrap();
    driver.frames(1);
    let unshadowed = capture(&driver, "form-editor-shadows-off");
    assert!(!driver.shell.renderer().diagnostics().shadows_active);
    // Only the preview counts; the interface around it can differ between two frames.
    let pane = driver.app.viewport().pane().expect("the preview is drawn");
    let mut darkened = 0;
    for y in (pane.min.y as u32)..(pane.max.y as u32) {
        for x in (pane.min.x as u32)..(pane.max.x as u32) {
            let brightness = |pixels: &[u8]| pixel(pixels, x, y).iter().map(|channel| u32::from(*channel)).sum::<u32>();
            darkened += u32::from(brightness(&shadowed) + 15 < brightness(&unshadowed));
        }
    }
    assert!(darkened > 250, "shadows darken the floor: {darkened} pixels");
}
