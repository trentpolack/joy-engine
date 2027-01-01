// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The SCENE EFFECTS example (`examples/scene-effects`) on a real device: the room renders with 27 shadowed point
//! lights, effect presets and temporal tests change the frame without blanking it, the shadow fixture's off-camera
//! blocker shadows the floor through five lights, and the shadow-material fixture's masked, layered, and vertex-color
//! casters and receivers shadow one another.
//!
//! Needs a GPU adapter (llvmpipe or SwiftShader is enough); without one each test prints a note and returns. Set
//! `JOY_RENDER_CAPTURE_DIR` to keep PNG captures. Native only.
#![cfg(not(target_arch = "wasm32"))]

#[path = "../../examples/scene-effects/src/mod.rs"]
mod example;

use std::collections::HashMap;

use example::config;
use example::scene_effects_example::SceneEffectsExample;
use joy_engine::core::LinearColor;
use joy_engine::core::color::srgb_to_linear;
use joy_engine::development::EffectPreset;
use joy_engine::math::{
    DVec3,
    Vec2,
    Vec3,
};
use joy_engine::render_types::{
    AlphaMode,
    Material,
    MaterialSlot,
    Mesh,
    MeshDocument,
    SurfaceLayer,
    SurfaceMaps,
};
use joy_engine::rendering::{
    BackendPreference,
    CAPTURE_FORMAT,
    Camera,
    DirectionalLight,
    EnvironmentLighting,
    FrameInputs,
    GpuContext,
    MeshAsset,
    MeshInstance,
    OffscreenTarget,
    OrbitCamera,
    RenderScene,
    Renderer,
    RendererOptions,
    Skylight,
    TextureAsset,
    project_to_viewport,
};
use joy_engine::{
    HeadlessOptions,
    HeadlessShell,
};

use super::page_driver::{
    PageDriver,
    WINDOWS,
};

const WIDTH: u32 = 640;
const HEIGHT: u32 = 400;

/// A headless shell with the lab's renderer settings, or `None` (with a note) without an adapter.
fn shell() -> Option<HeadlessShell> {
    let options = HeadlessOptions {
        width: WIDTH,
        height: HEIGHT,
        renderer: config::renderer_options(),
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

/// Run `frames` frames and return the last one, saving it as `name` when captures are requested.
fn frames(shell: &mut HeadlessShell, lab: &mut SceneEffectsExample, frames: u32, name: &str) -> Vec<u8> {
    shell.run_frames(lab, frames).expect("lab frames render");
    if let Ok(directory) = std::env::var("JOY_RENDER_CAPTURE_DIR") {
        std::fs::create_dir_all(&directory).expect("capture directory");
        shell.save_png(&std::path::Path::new(&directory).join(format!("{name}.png"))).expect("png written");
    }
    shell.capture().expect("readback")
}

/// Mean absolute per-channel difference between two captures.
fn difference(left: &[u8], right: &[u8]) -> f32 {
    let total: u64 = left.iter().zip(right).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
    total as f32 / left.len() as f32
}

/// A display pixel decoded to linear light (the presentation pass encodes sRGB), so channel ratios compare light.
fn linear_pixel(pixels: &[u8], width: u32, x: u32, y: u32) -> [f32; 3] {
    let offset = ((y * width + x) * 4) as usize;
    std::array::from_fn(|channel| srgb_to_linear(f64::from(pixels[offset + channel]) / 255.0) as f32)
}

#[test]
fn the_room_renders_with_shadowed_point_lights_and_effect_presets() {
    let Some(mut shell) = shell() else {
        return;
    };
    let mut lab = SceneEffectsExample::new().unwrap();
    shell.start(&mut lab).expect("lab starts");
    let baseline = frames(&mut shell, &mut lab, 3, "example-scene-effects-baseline");
    let snapshot = lab.snapshot();
    assert_eq!((snapshot.lights, snapshot.casting_lights, snapshot.meshes), (27, 27, 25));
    assert_eq!(snapshot.diagnostics.shadow_point_lights, 27, "every room light casts");
    assert_eq!(snapshot.diagnostics.shadow_views, 27 * 6, "six faces per light and no sun");
    assert!(snapshot.paused && snapshot.time_seconds == 2.0, "the clock starts frozen at two seconds");
    let lit = baseline
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| u32::from(pixel[0]) + u32::from(pixel[1]) + u32::from(pixel[2]) > 60)
        .count();
    assert!(lit > (WIDTH * HEIGHT / 3) as usize, "the room fills the view ({lit} lit pixels)");

    // The red wall is left of the green wall (the image centers beside the sidebar).
    let left_wall = linear_pixel(&baseline, WIDTH, 30, 200);
    let right_wall = linear_pixel(&baseline, WIDTH, 360, 230);
    assert!(left_wall[0] > left_wall[1] * 2.0, "left wall is red: {left_wall:?}");
    assert!(right_wall[1] > right_wall[0] * 2.0, "right wall is green: {right_wall:?}");

    // Combined turns on every effect and bloom; on this backend the effects visibly change the frame.
    lab.controls_mut().select_preset(EffectPreset::Combined);
    let combined = frames(&mut shell, &mut lab, 4, "example-scene-effects-combined");
    let effects = lab.snapshot().effects;
    assert!(effects.taa.is_some() && effects.motion_blur.is_some() && effects.adaptive_exposure.is_some());
    let fog = effects.volumetrics.expect("Combined includes volumetric fog");
    assert_eq!(fog.max_distance, 40.0, "the lab's tuning, not the engine defaults");
    assert!(shell.renderer().post_process().bloom_strength == config::BLOOM_STRENGTH);
    if shell.renderer().scene_effects_capabilities().available {
        assert!(difference(&baseline, &combined) > 0.5, "effects change the frame");
    }

    // Temporal tests: motion with a stepped clock, a camera cut, then all off again.
    lab.set_motion(true, true);
    lab.step();
    let moving = frames(&mut shell, &mut lab, 3, "example-scene-effects-motion");
    assert!((lab.snapshot().time_seconds - (2.0 + config::STEP_SECONDS)).abs() < 1e-9);
    assert!(difference(&combined, &moving) > 0.1, "motion moves the block and camera");
    lab.camera_cut();
    lab.controls_mut().select_preset(EffectPreset::Off);
    frames(&mut shell, &mut lab, 2, "example-scene-effects-cut");
    assert!(!lab.snapshot().effects.any_enabled());
    assert_eq!(shell.renderer().post_process().bloom_strength, 0.0);
}

#[test]
fn replacing_the_scene_swaps_the_wall_colors() {
    let Some(mut shell) = shell() else {
        return;
    };
    let mut lab = SceneEffectsExample::new().unwrap();
    shell.start(&mut lab).expect("lab starts");
    frames(&mut shell, &mut lab, 1, "example-scene-effects-room");
    lab.replace_scene();
    let alternate = frames(&mut shell, &mut lab, 1, "example-scene-effects-alternate-room");
    let left_wall = linear_pixel(&alternate, WIDTH, 30, 200);
    assert!(lab.snapshot().alternate_room);
    assert!(left_wall[2] > left_wall[0] * 2.0, "the replacement's left wall is blue: {left_wall:?}");
}

/// The shadow fixture: an off-camera blocker shadows the floor from five lights, one light can opt out of casting while
/// still lighting, and the fifth light illuminates on its own.
#[test]
fn the_shadow_fixture_casts_from_an_off_camera_blocker() {
    let Some(mut shell) = shell() else {
        return;
    };
    let mut lab = SceneEffectsExample::new().unwrap();
    shell.start(&mut lab).expect("lab starts");
    lab.shadow_fixture(true);
    let shadowed = frames(&mut shell, &mut lab, 2, "example-scene-effects-off-camera-caster");
    let snapshot = lab.snapshot();
    assert_eq!(snapshot.diagnostics.shadow_point_lights, 5);
    assert_eq!(snapshot.diagnostics.shadow_views, 30);
    assert!(snapshot.diagnostics.culled >= 1, "the high blocker is outside the camera frustum");
    assert!(snapshot.diagnostics.shadow_casters > snapshot.diagnostics.visible, "culled geometry still casts");

    lab.set_light_casting(0, false).unwrap();
    let unshadowed = frames(&mut shell, &mut lab, 2, "example-scene-effects-primary-light-casting-disabled");
    assert_eq!(lab.snapshot().diagnostics.shadow_point_lights, 4);
    assert_eq!(lab.snapshot().lights, 5, "opting out keeps the light");
    assert!(difference(&shadowed, &unshadowed) > 0.2, "casting opt-out changes visible coverage");

    for index in 0..5 {
        lab.set_light_color(index, [0.0; 3]).unwrap();
    }
    let no_direct = frames(&mut shell, &mut lab, 1, "example-scene-effects-no-direct-light");
    lab.set_light_color(4, [8.0; 3]).unwrap();
    let fifth_only = frames(&mut shell, &mut lab, 1, "example-scene-effects-fifth-light-only");
    assert!(difference(&no_direct, &fifth_only) > 0.5, "the fifth light illuminates visible surfaces");
    assert!(lab.set_light_casting(9, true).is_err() && lab.set_light_color(0, [f32::NAN; 3]).is_err());
}

// ---------------------------------------------------------------------------------------------------------------------
// Shadow-material fixture
// ---------------------------------------------------------------------------------------------------------------------

/// Capture size of the shadow-material fixture, in pixels.
const FIXTURE_SIZE: u32 = 640;

/// Floor positions (z = 0.5) the fixture samples: inside alternating checker cells of the blocker's texture, plus one
/// point beyond the blocker.
const SAMPLE_X: [f32; 5] = [-1.5, -0.5, 0.5, 1.5, 4.0];

/// A 32-pixel texture of 4×4 cells: white where `(x + y)` is odd, transparent elsewhere.
fn checker() -> TextureAsset {
    let mut pixels = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32 {
        for x in 0..32 {
            let filled = ((x / 8) + (y / 8)) % 2 == 1;
            pixels.extend_from_slice(if filled { &[255, 255, 255, 255] } else { &[0, 0, 0, 0] });
        }
    }
    TextureAsset::from_rgba8(32, 32, pixels).expect("checker texture")
}

/// A gray, fully rough layered material, optionally sampling `base_color` (which also carries the mask's coverage).
fn fixture_material(alpha_mode: AlphaMode, base_color: Option<&str>) -> Material {
    let layer = SurfaceLayer {
        base_color: LinearColor::rgb(0.6, 0.6, 0.6),
        roughness: 1.0,
        maps: SurfaceMaps {
            base_color: base_color.map(str::to_owned),
            ..SurfaceMaps::default()
        },
        ..SurfaceLayer::default()
    };
    Material::layered(layer).with_alpha_mode(alpha_mode)
}

/// The fixture's layered mesh: a 12-unit floor (slot 0, unless the floor is vertex-colored instead) and a 4-unit
/// textured blocker (slot 1) 20 units up, far above the camera's view.
fn fixture_document(masked: bool, layered_floor: bool) -> MeshDocument {
    let blocker = if masked { AlphaMode::Mask } else { AlphaMode::Opaque };
    let corners = [(-6.0, 0.0, -6.0), (6.0, 0.0, -6.0), (6.0, 0.0, 6.0), (-6.0, 0.0, 6.0)].into_iter().chain([
        (-2.0, 20.0, -2.0),
        (2.0, 20.0, -2.0),
        (2.0, 20.0, 2.0),
        (-2.0, 20.0, 2.0),
    ]);
    let positions: Vec<DVec3> = corners.map(|(x, y, z)| DVec3::new(x, y, z)).collect();
    let uv = [Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0), Vec2::new(0.0, 1.0)];
    let indices = if layered_floor { vec![0, 2, 1, 0, 3, 2, 4, 6, 5, 4, 7, 6] } else { vec![4, 6, 5, 4, 7, 6] };
    let mesh = Mesh {
        normals: Some(vec![Vec3::Y; 8]),
        uvs: Some(uv.repeat(2)),
        triangle_slots: Some(if layered_floor { vec![0, 0, 1, 1] } else { vec![1, 1] }),
        material_slots: vec![MaterialSlot::named("floor"), MaterialSlot::named("blocker")],
        ..Mesh::new(positions, indices)
    };
    let materials = vec![fixture_material(AlphaMode::Opaque, None), fixture_material(blocker, Some("checker.png"))];
    MeshDocument::new(mesh, materials)
}

/// A horizontal vertex-color quad standing in for colored triangle geometry, drawn with the default lit material.
fn colored_quad(half: f64, height: f64, color: f32) -> MeshAsset {
    let corners = [(-half, -half), (half, -half), (half, half), (-half, half)];
    let positions = corners.into_iter().map(|(x, z)| DVec3::new(x, height, z)).collect();
    let mesh = Mesh {
        colors: Some(vec![LinearColor::rgb(color, color, color); 4]),
        ..Mesh::new(positions, vec![0, 2, 1, 0, 3, 2])
    };
    MeshAsset::new(&mesh).expect("quad geometry")
}

/// Render one fixture variant from the fixture's camera with light straight down, returning the red channel at each
/// sample.
fn capture_mask_shadow(
    gpu: &GpuContext,
    masked: bool,
    colored_blocker: bool,
    colored_receiver: bool,
    name: &str,
) -> Vec<u8> {
    let textures = HashMap::from([("checker.png", checker())]);
    let asset =
        MeshAsset::from_document(&fixture_document(masked, !colored_receiver), |source| textures.get(source).cloned())
            .expect("fixture mesh");
    let mut scene = RenderScene::new();
    scene.insert(MeshInstance::new(asset));
    if colored_receiver {
        scene.insert(MeshInstance::new(colored_quad(6.0, 0.0, 0.6)));
    }
    if colored_blocker {
        scene.insert(MeshInstance::new(colored_quad(2.0, 10.0, 1.0)));
    }

    let camera = OrbitCamera {
        target: Vec3::ZERO,
        radius: 6.0,
        distance: 18.0,
        pitch: 0.9,
        yaw: 0.0,
        near_clip: Some(0.1),
        far_clip: Some(100.0),
        ..OrbitCamera::default()
    };
    let sun = DirectionalLight {
        direction: Vec3::Y,
        color: LinearColor::rgb(1.0, 1.0, 1.0),
        intensity: 4.0,
        angular_radius: 0.00465,
        casts_shadow: true,
    };
    let environment = EnvironmentLighting {
        elapsed_seconds: 0.0,
        time_of_day: 0.5,
        sun,
        moon: DirectionalLight {
            intensity: 0.0,
            ..sun
        },
        primary: sun,
        skylight: Skylight::default(),
        wind_velocity: Vec3::ZERO,
        scattering: [1.0, 0.6, 1.0, 1.0],
        fog_and_clouds: [0.0; 4],
        cloud_shape_and_shafts: [1800.0, 700.0, 0.0, 0.94],
        shaft_exposure_and_occlusion: [0.0, 1.0, 7.0],
    };
    let options = RendererOptions {
        atmosphere: false,
        ..RendererOptions::default()
    };
    let mut renderer = Renderer::new(gpu, CAPTURE_FORMAT, options);
    let target = OffscreenTarget::new(gpu, FIXTURE_SIZE, FIXTURE_SIZE).expect("capture target");
    renderer.resize(FIXTURE_SIZE, FIXTURE_SIZE, 1.0);
    let inputs = FrameInputs {
        environment: Some(&environment),
        ambient: Some(0.02),
        ..FrameInputs::default()
    };
    renderer.render(&scene, &camera, &inputs, target.view()).expect("fixture renders");
    let pixels = target.read_rgba(gpu).expect("readback");
    if let Ok(directory) = std::env::var("JOY_RENDER_CAPTURE_DIR") {
        std::fs::create_dir_all(&directory).expect("capture directory");
        let path = std::path::Path::new(&directory).join(format!("{name}.png"));
        image::save_buffer(&path, &pixels, FIXTURE_SIZE, FIXTURE_SIZE, image::ColorType::Rgba8).expect("png written");
    }

    let frame = camera.camera_frame(1.0);
    let size = Vec2::splat(FIXTURE_SIZE as f32);
    SAMPLE_X
        .iter()
        .map(|x| {
            let point = project_to_viewport(Vec3::new(*x, 0.0, 0.5), frame.view_projection(), size).expect("on screen");
            pixels[((point.y.round() as u32 * FIXTURE_SIZE + point.x.round() as u32) * 4) as usize]
        })
        .collect()
}

/// The shadow-material fixture: only the floor is visible; a high cutout casts vertically.
#[test]
fn masked_layered_casters_shadow_receivers_through_alpha_holes() {
    let Some(gpu) = pollster::block_on(GpuContext::headless(BackendPreference::Auto))
        .map_err(|error| {
            eprintln!("skipping GPU test: {error}");
        })
        .ok()
    else {
        return;
    };
    let solid = capture_mask_shadow(&gpu, false, false, false, "example-scene-effects-solid-caster");
    let masked = capture_mask_shadow(&gpu, true, false, false, "example-scene-effects-masked-caster");
    let colored = capture_mask_shadow(&gpu, true, true, false, "example-scene-effects-colored-caster");
    let colored_receiver = capture_mask_shadow(&gpu, false, false, true, "example-scene-effects-colored-receiver");
    let report = format!("solid {solid:?}, masked {masked:?}, colored {colored:?}, receiver {colored_receiver:?}");

    // Transparent cells light the floor; opaque cells keep their shadow.
    for index in [0, 2] {
        assert!(masked[index] > solid[index].saturating_add(60), "alpha holes must light receivers: {report}");
    }
    for index in [1, 3] {
        assert!(masked[index] <= solid[index].saturating_add(20), "opaque alpha cells retain shadow: {report}");
    }
    // A vertex-color caster shadows layered receivers, and the layered caster shadows vertex-color receivers while the floor
    // beyond it keeps its direct light.
    assert!(colored[..4].iter().all(|value| *value < 30), "colored casters shadow layered receivers: {report}");
    assert!(
        colored_receiver[..4].iter().all(|value| *value < 30),
        "layered casters shadow colored receivers: {report}"
    );
    let darkest = *colored_receiver[..4].iter().max().unwrap();
    assert!(colored_receiver[4] > darkest.saturating_add(100), "normal bias preserves unoccluded light: {report}");
}

/// The controls switch effects, freeze and step the clock, and keep scrolling that happens over them.
#[test]
fn the_controls_drive_the_lab_through_the_page() {
    for (width, height, window) in WINDOWS {
        let options = HeadlessOptions {
            width,
            height,
            renderer: config::renderer_options(),
            ..Default::default()
        };
        let Some(mut driver) = PageDriver::start(options, SceneEffectsExample::new().unwrap()) else {
            return;
        };
        driver.capture(&format!("page-scene-effects-{window}.png"));
        driver.click("effect-taa");
        assert!(driver.app.snapshot().effects.taa.is_some());
        driver.click("effect-taa");
        assert!(driver.app.snapshot().effects.taa.is_none());

        // Scrolling over the room zooms; scrolling over the controls moves them instead.
        let distance = driver.app.snapshot().camera_distance;
        driver.scroll(Vec2::new(60.0, 200.0), 100.0);
        let zoomed = driver.app.snapshot().camera_distance;
        assert!(zoomed > distance, "scrolling down backs away");
        driver.scroll(Vec2::new(width as f32 - 40.0, height as f32 - 60.0), 400.0);
        assert_eq!(driver.app.snapshot().camera_distance, zoomed);
        driver.scroll(Vec2::new(width as f32 - 40.0, height as f32 - 60.0), 4000.0);

        let time = driver.app.snapshot().time_seconds;
        driver.click("step");
        assert!(driver.app.snapshot().time_seconds > time, "the frozen clock steps");
        driver.click("replace");
        assert!(driver.app.snapshot().alternate_room);
        driver.click("capabilities-toggle");
        assert!(driver.is_shown("capabilities"));
        driver.capture(&format!("page-scene-effects-{window}-scrolled.png"));
    }
}
