// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The scene effects lab: one deterministic room drawn by the engine renderer, the engine's scene effects preview
//! controls with the lab's tuning, temporal tests (motion, a frozen or stepped clock, camera cuts, scene replacement,
//! and history resets), and CPU timing readouts.
//!
//! Simulation starts frozen at two seconds while frames keep rendering, so temporal effects accumulate history on a
//! still image. The sidebar covers the right of the canvas; a lens shift keeps the room centered in the rest. Volumetric
//! fog needs compute shaders; on WebGL 2 the controls report it unavailable while the other effects and HDR bloom run.

use joy_engine::development::{
    EffectQuality,
    SceneEffectsControls,
};
use joy_engine::game_ui::GamePage;
use joy_engine::math::deterministic;
use joy_engine::prelude::*;
use joy_engine::rendering::scene_effects::SceneEffectsOptions;
use joy_engine::rendering::{
    RendererDiagnostics,
    ShiftedCamera,
};
use joy_engine::runtime::{
    Stopwatch,
    development_dock_height,
};

use super::config::{
    AMBIENT,
    BLOOM_STRENGTH,
    CAMERA_CLIPS,
    CAMERA_CUT_YAW,
    CAMERA_DISTANCE,
    CAMERA_DISTANCE_LIMITS,
    CAMERA_MOTION,
    CAMERA_PITCH,
    CAMERA_PITCH_LIMITS,
    CAMERA_RADIUS,
    CAMERA_TARGET,
    CAMERA_YAW,
    CLEAR_COLOR,
    MAXIMUM_STEP_SECONDS,
    OBJECT_MOTION,
    ORBIT_SENSITIVITY,
    START_SECONDS,
    STATS_INTERVAL_FRAMES,
    STEP_SECONDS,
    TIMING_SAMPLES,
    ZOOM_SENSITIVITY,
    post_process_settings,
    quality_config,
};
use super::hud::{
    Hud,
    HudView,
    LabCommand,
};
use super::room::{
    MOVING_POSITION,
    Room,
    create_room,
};

/// Input action held to orbit (primary mouse button or a touch).
pub const ORBIT_ACTION: &str = "orbit";

/// Sidebar width in logical pixels on wide viewports, and on viewports at most [`MEDIUM_VIEWPORT`] wide.
const SIDEBAR_WIDTH: f32 = 310.0;
const SIDEBAR_WIDTH_MEDIUM: f32 = 260.0;
const MEDIUM_VIEWPORT: f32 = 850.0;

/// Viewports narrower than this stack the controls in a bottom sheet of [`SHEET_FRACTION`] of the height.
const NARROW_VIEWPORT: f32 = 600.0;
const SHEET_FRACTION: f32 = 0.4;

/// Where the controls cover the canvas, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    /// Sidebar width at the right edge (zero when stacked).
    right: f32,
    /// Bottom sheet height (zero beside a sidebar).
    bottom: f32,
}

impl Layout {
    /// The responsive layout: a 310-pixel sidebar, 260 pixels at medium widths, and a stacked sheet on phones.
    fn for_viewport(size: Vec2) -> Self {
        if size.x < NARROW_VIEWPORT {
            Self {
                right: 0.0,
                bottom: (size.y * SHEET_FRACTION).round(),
            }
        } else if size.x <= MEDIUM_VIEWPORT {
            Self {
                right: SIDEBAR_WIDTH_MEDIUM,
                bottom: 0.0,
            }
        } else {
            Self {
                right: SIDEBAR_WIDTH,
                bottom: 0.0,
            }
        }
    }
}

/// Copied lab state: settings, camera heading, room counts, and the latest renderer statistics. Times are seconds.
#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code, reason = "part of the capture API that the integration tests drive")]
pub struct LabSnapshot {
    /// The scene effects the controls request.
    pub effects: SceneEffectsOptions,
    /// Selected effect quality.
    pub quality: EffectQuality,
    /// Whether the simulation clock is frozen.
    pub paused: bool,
    /// Whether the orange block moves.
    pub object_motion: bool,
    /// Whether the camera sways.
    pub camera_motion: bool,
    /// Simulation time.
    pub time_seconds: f64,
    /// The latest simulation step.
    pub delta_seconds: f64,
    /// Whether the alternate room colors are showing.
    pub alternate_room: bool,
    /// Camera heading in radians.
    pub camera_yaw: f32,
    /// Distance from the camera to its target in world units.
    pub camera_distance: f32,
    /// Point lights in the room.
    pub lights: usize,
    /// Point lights set to cast shadows.
    pub casting_lights: usize,
    /// Mesh instances in the room.
    pub meshes: usize,
    /// Renderer statistics from the latest frame.
    pub diagnostics: RendererDiagnostics,
    /// Frames rendered.
    pub frames: u64,
}

/// The lab: owns the room, camera, preview controls, clock, and timing samples. Dropping it releases the room.
pub struct SceneEffectsExample {
    // Scene and view.
    room: Room,
    camera: OrbitCamera,
    controls: SceneEffectsControls,

    // Temporal test state; times are seconds.
    paused: bool,
    object_motion: bool,
    camera_motion: bool,
    time_seconds: f64,
    delta_seconds: f64,
    camera_offset: f32,
    alternate_room: bool,
    reset_requested: bool,

    // Input.
    drag: Option<Vec2>,

    // Bounded diagnostic samples in milliseconds; neither measures GPU execution.
    encode_samples: Vec<f64>,
    cadence_samples: Vec<f64>,
    frames: u64,
    diagnostics: RendererDiagnostics,
    physical_size: (u32, u32),
    color_format: String,
    stats: String,
    capabilities: String,

    hud: Hud,
    /// The height the development dock covered in the last frame, in logical pixels.
    dock_height: f32,
}

impl SceneEffectsExample {
    /// The lab with every effect off, the clock frozen at two seconds, and the default camera.
    pub fn new() -> AppResult<Self> {
        let camera = OrbitCamera {
            target: CAMERA_TARGET,
            radius: CAMERA_RADIUS,
            distance: CAMERA_DISTANCE,
            near_clip: Some(CAMERA_CLIPS.0),
            far_clip: Some(CAMERA_CLIPS.1),
            yaw: CAMERA_YAW,
            pitch: CAMERA_PITCH,
            ..OrbitCamera::default()
        };
        let controls = SceneEffectsControls::new().with_tuning(quality_config).with_bloom_strength(BLOOM_STRENGTH);
        Ok(Self {
            room: create_room(false),
            camera,
            controls,
            paused: true,
            object_motion: false,
            camera_motion: false,
            time_seconds: START_SECONDS,
            delta_seconds: STEP_SECONDS,
            camera_offset: 0.0,
            alternate_room: false,
            reset_requested: true,
            drag: None,
            encode_samples: Vec::new(),
            cadence_samples: Vec::new(),
            frames: 0,
            diagnostics: RendererDiagnostics::default(),
            physical_size: (0, 0),
            color_format: "unknown".to_owned(),
            stats: "Initializing renderer…".to_owned(),
            capabilities: "Awaiting device…".to_owned(),
            hud: Hud::new()?,
            dock_height: 0.0,
        })
    }

    /// Turn deterministic sine motion of the block and the camera on or off.
    pub fn set_motion(&mut self, object: bool, camera: bool) {
        self.object_motion = object;
        self.camera_motion = camera;
        self.reset_history();
    }

    /// Freeze or resume the simulation clock.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Jump to a simulation time in seconds; negative or non-finite times are ignored.
    pub fn set_time(&mut self, seconds: f64) {
        if seconds.is_finite() && seconds >= 0.0 {
            self.time_seconds = seconds;
            self.reset_history();
        }
    }

    /// Advance the simulation clock by one sixtieth of a second, keeping temporal history.
    pub fn step(&mut self) {
        self.time_seconds += STEP_SECONDS;
        self.delta_seconds = STEP_SECONDS;
    }

    /// Toggle a heading offset large enough that the renderer restarts temporal history.
    pub fn camera_cut(&mut self) {
        self.camera_offset = if self.camera_offset == 0.0 { CAMERA_CUT_YAW } else { 0.0 };
        self.camera.yaw = CAMERA_YAW + self.camera_offset;
        self.reset_history();
    }

    /// Replace the room with the other wall colors; the previous scene is dropped.
    pub fn replace_scene(&mut self) {
        self.alternate_room = !self.alternate_room;
        self.room = create_room(self.alternate_room);
        self.reset_history();
    }

    /// Restart temporal effect history at the next frame.
    pub fn reset_history(&mut self) {
        self.reset_requested = true;
    }

    fn apply(&mut self, command: LabCommand) {
        match command {
            LabCommand::Preset(preset) => self.controls.select_preset(preset),
            LabCommand::Quality(quality) => self.controls.select_quality(quality),
            LabCommand::Effect(name, enabled) => self.controls.toggle(name, enabled),
            LabCommand::Bloom(enabled) => self.controls.toggle_bloom(enabled),
            LabCommand::ObjectMotion(object) => self.set_motion(object, self.camera_motion),
            LabCommand::CameraMotion(camera) => self.set_motion(self.object_motion, camera),
            LabCommand::Paused(paused) => self.set_paused(paused),
            LabCommand::Time(seconds) => self.set_time(seconds),
            LabCommand::Step => self.step(),
            LabCommand::CameraCut => self.camera_cut(),
            LabCommand::ReplaceScene => self.replace_scene(),
            LabCommand::ResetHistory => self.reset_history(),
        }
    }

    /// The orbit camera with its image centered beside (or above) the controls.
    fn view_camera(&self, viewport: Vec2) -> ShiftedCamera<'_, OrbitCamera> {
        let layout = Layout::for_viewport(viewport);
        let shift = if viewport.x > 0.0 && viewport.y > 0.0 {
            Vec2::new(-layout.right / viewport.x, layout.bottom / viewport.y)
        } else {
            Vec2::ZERO
        };
        ShiftedCamera {
            camera: &self.camera,
            shift,
        }
    }

    fn refresh_stats(&mut self) {
        let (width, height) = self.physical_size;
        let lighting = if self.diagnostics.deferred { "deferred" } else { "forward" };
        self.stats = format!(
            "{} · {} · {width} × {height} · {lighting} lighting\n{} meshes / {} lights / t={:.3} s\nCPU frame encoding \
             {:.2} ms · frame cadence {:.2} ms\nGPU execution: unavailable",
            self.diagnostics.backend,
            self.color_format,
            self.room.scene.len(),
            self.room.lights.len(),
            self.time_seconds,
            mean(&self.encode_samples),
            mean(&self.cadence_samples),
        );
    }
}

/// The capture and test API: direct control over effects, the shadow fixture, and lights, plus copied snapshots.
/// Headless tests in `tests/integration/` drive the lab through it.
#[allow(
    dead_code,
    reason = "the windowed lab drives these through its interface; integration tests call them directly"
)]
impl SceneEffectsExample {
    /// The preview controls; changes reach the renderer at the next render phase.
    pub fn controls_mut(&mut self) -> &mut SceneEffectsControls {
        &mut self.controls
    }

    /// Replace the room with a shadow fixture: a high block outside the camera's view casts onto the visible floor from
    /// five lights.
    pub fn shadow_fixture(&mut self, enabled: bool) {
        self.replace_scene();
        if !enabled {
            return;
        }
        let blocker = Transform::new(Vec3::new(0.0, 20.0, 0.0), Vec3::ZERO, Vec3::new(4.0, 1.0, 4.0));
        let asset = self.room.scene.get(self.room.moving).map(|instance| instance.asset.clone());
        if let Some(asset) = asset {
            self.room.scene.insert(MeshInstance::new(asset).with_transform(blocker));
        }
        let light = |position: [f32; 3], color: f32, range: f32| PointLight {
            position: Vec3::from(position),
            color: LinearColor::rgb(color, color, color),
            range,
            casts_shadow: true,
        };
        self.room.lights = vec![
            light([0.0, 30.0, 0.0], 12.0, 70.0),
            light([-4.0, 4.0, 0.0], 0.1, 12.0),
            light([4.0, 4.0, 0.0], 0.1, 12.0),
            light([0.0, 4.0, -4.0], 0.1, 12.0),
            light([0.0, 4.0, 4.0], 0.1, 12.0),
        ];
    }

    /// Opt one light in or out of shadow casting while keeping its light.
    pub fn set_light_casting(&mut self, index: usize, enabled: bool) -> AppResult {
        let light = self.room.lights.get_mut(index).ok_or("Light index is outside the room.")?;
        light.casts_shadow = enabled;
        self.reset_history();
        Ok(())
    }

    /// Recolor one light with finite nonnegative linear RGB.
    pub fn set_light_color(&mut self, index: usize, color: [f32; 3]) -> AppResult {
        if !color.iter().all(|value| value.is_finite() && *value >= 0.0) {
            return Err("Expected finite nonnegative RGB.".into());
        }
        let light = self.room.lights.get_mut(index).ok_or("Light index is outside the room.")?;
        light.color = LinearColor::from(color);
        self.reset_history();
        Ok(())
    }

    /// Copy the lab's settings and latest statistics.
    pub fn snapshot(&self) -> LabSnapshot {
        LabSnapshot {
            effects: self.controls.configuration(),
            quality: self.controls.quality(),
            paused: self.paused,
            object_motion: self.object_motion,
            camera_motion: self.camera_motion,
            time_seconds: self.time_seconds,
            delta_seconds: self.delta_seconds,
            alternate_room: self.alternate_room,
            camera_yaw: self.camera.yaw,
            camera_distance: self.camera.distance,
            lights: self.room.lights.len(),
            casting_lights: self.room.lights.iter().filter(|light| light.casts_shadow).count(),
            meshes: self.room.scene.len(),
            diagnostics: self.diagnostics.clone(),
            frames: self.frames,
        }
    }
}

impl App for SceneEffectsExample {
    fn start(&mut self, context: &mut StartContext<'_>) -> AppResult {
        self.color_format = format!("{:?}", context.capabilities.scene_format).to_lowercase();
        Ok(())
    }

    fn input(&mut self, frame: &mut Frame<'_>) -> AppResult {
        for command in self.hud.take_commands(&self.controls) {
            self.apply(command);
        }

        // Scrolling over the controls stays with them.
        let distance = self.camera.distance * (frame.input.scroll().y * ZOOM_SENSITIVITY).exp();
        self.camera.distance = distance.clamp(CAMERA_DISTANCE_LIMITS.0, CAMERA_DISTANCE_LIMITS.1);

        let pointer = frame.input.pointer();
        if frame.input.action(ORBIT_ACTION).down && pointer.active {
            if let Some(previous) = self.drag {
                let delta = pointer.position - previous;
                self.camera.yaw -= delta.x * ORBIT_SENSITIVITY;
                self.camera.pitch = (self.camera.pitch + (delta.y * ORBIT_SENSITIVITY))
                    .clamp(CAMERA_PITCH_LIMITS.0, CAMERA_PITCH_LIMITS.1);
            }
            self.drag = Some(pointer.position);
        } else {
            self.drag = None;
        }
        Ok(())
    }

    fn simulation(&mut self, frame: &mut Frame<'_>) -> AppResult {
        if !self.paused {
            self.delta_seconds = f64::from(frame.time.elapsed_seconds).min(MAXIMUM_STEP_SECONDS);
            self.time_seconds += self.delta_seconds;
        }
        let time = self.time_seconds;
        if let Some(moving) = self.room.scene.get_mut(self.room.moving) {
            let (amplitude, rate, spin) = OBJECT_MOTION;
            let (offset, yaw) = if self.object_motion {
                ((deterministic::sin(time * rate) * amplitude) as f32, (time * spin) as f32)
            } else {
                (0.0, 0.0)
            };
            moving.transform.position = MOVING_POSITION + Vec3::new(offset, 0.0, 0.0);
            moving.transform.rotation.y = yaw;
        }
        if self.camera_motion {
            let (amplitude, rate) = CAMERA_MOTION;
            self.camera.yaw = CAMERA_YAW + self.camera_offset + (deterministic::sin(time * rate) * amplitude) as f32;
        }
        Ok(())
    }

    fn render(&mut self, frame: &mut Frame<'_>, target: &mut RenderTarget<'_>) -> AppResult {
        let renderer = target.renderer();
        self.controls.apply(renderer);
        renderer.set_post_process(self.controls.with_bloom_choice(post_process_settings()));
        if std::mem::take(&mut self.reset_requested) {
            renderer.reset_history();
        }

        let inputs = FrameInputs {
            lights: &self.room.lights,
            ambient: Some(AMBIENT),
            clear_color: CLEAR_COLOR,
            ..FrameInputs::default()
        };
        let camera = self.view_camera(frame.viewport.logical_size);
        let stopwatch = Stopwatch::start();
        target.draw(&self.room.scene, &camera, &inputs)?;
        retain(&mut self.encode_samples, stopwatch.elapsed_milliseconds());
        if frame.time.elapsed_seconds > 0.0 {
            retain(&mut self.cadence_samples, f64::from(frame.time.elapsed_seconds) * 1000.0);
        }

        let renderer = target.renderer();
        self.diagnostics = renderer.diagnostics().clone();
        self.physical_size = renderer.physical_size();
        self.frames += 1;
        if self.frames % STATS_INTERVAL_FRAMES == 1 {
            self.capabilities = format!("{:#?}", renderer.scene_effects_capabilities());
            self.refresh_stats();
        }
        frame.dev_tools.set(
            "point shadows",
            format!("{} lights · {} views", self.diagnostics.shadow_point_lights, self.diagnostics.shadow_views),
        );
        Ok(())
    }

    fn presentation(&mut self, frame: &mut Frame<'_>) -> AppResult {
        let view = HudView {
            controls: &self.controls,
            object_motion: self.object_motion,
            camera_motion: self.camera_motion,
            paused: self.paused,
            time_seconds: self.time_seconds,
            stats: &self.stats,
            capabilities: &self.capabilities,
        };
        self.hud.poll_reload(f64::from(frame.time.elapsed_seconds));
        self.hud.publish(&view, self.dock_height);
        Ok(())
    }

    fn game_page(&mut self) -> Option<&mut GamePage> {
        Some(self.hud.page_mut())
    }

    fn ui(&mut self, context: &egui::Context, _frame: &mut Frame<'_>) {
        self.dock_height = development_dock_height(context);
    }
}

/// Keep the newest samples of a bounded timing distribution.
fn retain(samples: &mut Vec<f64>, value: f64) {
    samples.push(value);
    if samples.len() > TIMING_SAMPLES {
        samples.remove(0);
    }
}

/// Mean of a timing distribution, or zero without samples.
fn mean(samples: &[f64]) -> f64 {
    if samples.is_empty() { 0.0 } else { samples.iter().sum::<f64>() / samples.len() as f64 }
}
