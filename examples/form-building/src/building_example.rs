// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The FORM building shell: one FORM source generates cottage, warehouse, and apartment exteriors from parameter
//! snapshots, drawn by the engine renderer with their PBR materials.
//!
//! The source parses once; each change evaluates a complete parameter snapshot and replaces the drawn building only
//! after the new asset is ready, so a failed evaluation leaves the previous building visible. Baked mode
//! (`?mode=baked`, or `--mode=baked` natively) draws the supplied cottage record without parsing or evaluating FORM.
//! Recipes and baked meshes save as downloads in browsers and into the working directory natively.

use joy_engine::form::{
    CompiledScript,
    FormInstance,
    GeometryData,
    InstanceScript,
};
use joy_engine::game_ui::GamePage;
use joy_engine::prelude::*;
use joy_engine::render_types::MeshDocument;
use joy_engine::rendering::ShiftedCamera;
use joy_engine::runtime::{
    Stopwatch,
    development_dock_height,
    launch_parameter,
    save_text_file,
};
use joy_engine::serde_json::{
    self,
    Map,
    Value,
    json,
};

use super::asset::{
    asset_from_document,
    asset_from_evaluation,
    document_from_evaluation,
};
use super::hud::{
    BuildingCommand,
    Hud,
    HudView,
    NumericParameter,
    sidebar_width,
};
use super::presentation::populate_building_scene;

/// The canonical building source and its presets.
pub const SOURCE: &str = include_str!("../assets/building.form");
const PRESETS: &str = include_str!("../assets/presets.json");
/// The cottage, evaluated and baked by `npm run bake`.
pub const BAKED_COTTAGE: &str = include_str!("../assets/cottage.mesh.json");

/// Input action held to orbit (primary mouse button or a touch).
pub const ORBIT_ACTION: &str = "orbit";
/// Launch parameter and value that select baked mode.
const MODE_PARAMETER: &str = "mode";
const MODE_BAKED: &str = "baked";
/// The preset shown at startup.
pub const START_PRESET: &str = "cottage";
/// Project name written into saved recipes, and the saved file names.
const RECIPE_NAME: &str = "Building shell";
const RECIPE_FILE: &str = "building.forminst";
const BAKE_FILE: &str = "building.mesh.json";

/// Camera framing: heading and elevation (radians), clips, orbit limits, zoom limits, and the fitted distance as a
/// multiple of the building's largest extent.
const CAMERA_YAW: f32 = 0.65;
const CAMERA_PITCH: f32 = 0.35;
const CAMERA_CLIPS: (f32, f32) = (0.2, 300.0);
const CAMERA_PITCH_LIMITS: (f32, f32) = (0.05, 1.3);
const CAMERA_DISTANCE_LIMITS: (f32, f32) = (4.0, 150.0);
const FIT_DISTANCE: f32 = 2.3;
const ORBIT_SENSITIVITY: f32 = 0.004;
const ZOOM_SENSITIVITY: f32 = 0.001;

/// Lighting: strong ambient, a dark blue background, and one warm shadowed point light above the front corner.
const AMBIENT: f32 = 0.65;
const CLEAR_COLOR: LinearColor = LinearColor::rgb(0.065, 0.105, 0.15);
const LIGHT: PointLight = PointLight {
    position: Vec3::new(8.0, 20.0, 14.0),
    color: LinearColor::rgb(4.0, 3.6, 3.1),
    range: 60.0,
    casts_shadow: true,
};

/// Render timing samples kept for the statistics.
const TIMING_SAMPLES: usize = 120;

/// Where the building comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildingMode {
    /// Parsed FORM source evaluated from parameter snapshots.
    Editable,
    /// The supplied baked cottage record; nothing is evaluated.
    Baked,
}

/// The example: owns the parsed program, parameter snapshot, scene, camera, and timing samples.
pub struct BuildingExample {
    // Content.
    mode: BuildingMode,
    program: Option<CompiledScript>,
    presets: Map<String, Value>,
    preset: String,
    overrides: Map<String, Value>,
    parameters: Vec<NumericParameter>,
    document: Option<MeshDocument>,
    asset: Option<MeshAsset>,

    // Presentation.
    scene: RenderScene,
    camera: OrbitCamera,
    drag: Option<Vec2>,
    reset_history: bool,

    // CPU timings in milliseconds; GPU execution is not measured.
    evaluations: u32,
    evaluation_milliseconds: f64,
    preparation_milliseconds: f64,
    render_samples: Vec<f64>,
    backend: &'static str,

    // Messages for the sidebar.
    failure: String,
    notice: String,
    hud: Hud,
    /// The height the development dock covered in the last frame, in logical pixels.
    dock_height: f32,
}

impl BuildingExample {
    /// The example in `mode`, showing the cottage. Fails when the bundled source, presets, or baked record are invalid.
    pub fn new(mode: BuildingMode) -> AppResult<Self> {
        let presets: Map<String, Value> = serde_json::from_str(PRESETS)?;
        let program = match mode {
            BuildingMode::Editable => Some(CompiledScript::parse(SOURCE)?),
            BuildingMode::Baked => None,
        };
        let parameters = match &program {
            Some(program) => scalar_parameters(&program.evaluate(&Value::Object(Map::new()), None)?),
            None => Vec::new(),
        };
        let camera = OrbitCamera {
            yaw: CAMERA_YAW,
            pitch: CAMERA_PITCH,
            near_clip: Some(CAMERA_CLIPS.0),
            far_clip: Some(CAMERA_CLIPS.1),
            ..OrbitCamera::default()
        };
        let mut example = Self {
            mode,
            program,
            presets,
            preset: START_PRESET.to_owned(),
            overrides: Map::new(),
            parameters,
            document: None,
            asset: None,
            scene: RenderScene::new(),
            camera,
            drag: None,
            reset_history: false,
            evaluations: 0,
            evaluation_milliseconds: 0.0,
            preparation_milliseconds: 0.0,
            render_samples: Vec::new(),
            backend: "unknown",
            failure: String::new(),
            notice: String::new(),
            hud: Hud::new()?,
            dock_height: 0.0,
        };
        match mode {
            BuildingMode::Editable => example.set_preset(START_PRESET)?,
            BuildingMode::Baked => {
                let document: MeshDocument = serde_json::from_str(BAKED_COTTAGE)?;
                let asset = asset_from_document(&document)?;
                example.replace_asset(asset, document);
                example.fit_camera();
            }
        }
        Ok(example)
    }

    /// The mode the launch parameters select: baked with `mode=baked`, editable otherwise.
    pub fn launch_mode() -> BuildingMode {
        if launch_parameter(MODE_PARAMETER).as_deref() == Some(MODE_BAKED) {
            BuildingMode::Baked
        } else {
            BuildingMode::Editable
        }
    }

    /// Evaluate a named preset and frame it. Baked mode ignores presets.
    pub fn set_preset(&mut self, name: &str) -> AppResult {
        if self.mode == BuildingMode::Baked {
            return Ok(());
        }
        let Some(Value::Object(overrides)) = self.presets.get(name).cloned() else {
            return Err(format!("Unknown preset: {name}").into());
        };
        self.regenerate(overrides)?;
        self.preset = name.to_owned();
        self.fit_camera();
        Ok(())
    }

    /// Evaluate a complete parameter snapshot; the drawn building changes only after the new asset is ready.
    ///
    /// On failure the previous building, parameters, and timings stay as they were and the located diagnostic is
    /// returned.
    pub fn regenerate(&mut self, overrides: Map<String, Value>) -> AppResult {
        let Some(program) = &self.program else {
            return Ok(());
        };
        let stopwatch = Stopwatch::start();
        let geometry = program.evaluate(&Value::Object(overrides.clone()), None)?;
        let evaluated = stopwatch.elapsed_milliseconds();
        let asset = asset_from_evaluation(&geometry)?;
        for parameter in &mut self.parameters {
            let value = geometry
                .parameters
                .iter()
                .find(|candidate| candidate.get("name").and_then(Value::as_str) == Some(&parameter.name))
                .and_then(|candidate| candidate.get("value"))
                .and_then(Value::as_f64);
            if let Some(value) = value {
                parameter.value = value;
            }
        }
        self.replace_asset(asset, document_from_evaluation(&geometry));
        self.overrides = overrides;
        self.evaluation_milliseconds = evaluated;
        self.preparation_milliseconds = stopwatch.elapsed_milliseconds() - evaluated;
        self.evaluations += 1;
        self.failure.clear();
        Ok(())
    }

    /// Point the camera at the building's middle from 2.3 times its largest extent.
    pub fn fit_camera(&mut self) {
        let Some(asset) = &self.asset else {
            return;
        };
        let bounds = asset.bounds();
        self.camera.target = Vec3::new(0.0, (bounds.min.y + bounds.max.y) * 0.5, 0.0);
        self.camera.distance = (bounds.max - bounds.min).max_element() * FIT_DISTANCE;
    }

    /// The current editable recipe: a FORM instance that packs the source with the parameter snapshot.
    pub fn recipe(&self) -> Value {
        FormInstance {
            name: RECIPE_NAME.to_owned(),
            script: InstanceScript::Packed(SOURCE.to_owned()),
            overrides: self.overrides.clone(),
            materials: None,
            variants: None,
        }
        .to_json()
    }

    /// The current building's baked mesh document, or `None` before the first evaluation in editable mode.
    pub fn baked_mesh(&self) -> Option<Value> {
        serde_json::to_value(self.document.as_ref()?).ok()
    }

    /// Copied diagnostics: mode, evaluation counts and CPU timings in milliseconds, geometry sizes, scene instances,
    /// bounds in meters, and render encoding timings.
    pub fn snapshot(&self) -> Value {
        let document = self.document.as_ref();
        let bounds = self.asset.as_ref().map(MeshAsset::bounds);
        let mut ordered = self.render_samples.clone();
        ordered.sort_by(f64::total_cmp);
        let p95 = ordered.get(((ordered.len().max(1) - 1) as f64 * 0.95) as usize).copied().unwrap_or(0.0);
        json!({
            "backend": self.backend,
            "mode": if self.mode == BuildingMode::Baked { "baked" } else { "editable" },
            "evaluations": self.evaluations,
            "evaluationMilliseconds": round(self.evaluation_milliseconds),
            "preparationMilliseconds": round(self.preparation_milliseconds),
            "vertices": document.map_or(0, |document| document.mesh.vertex_count()),
            "triangles": document.map_or(0, |document| document.mesh.triangle_count()),
            "materialCount": document.map_or(0, |document| document.materials.len()),
            "instances": self.scene.len(),
            "bounds": bounds.map(|bounds| json!({
                "min": bounds.min.to_array().map(|value| round(f64::from(value))),
                "max": bounds.max.to_array().map(|value| round(f64::from(value))),
            })),
            "renderSubmission": {
                "samples": self.render_samples.len(),
                "meanMilliseconds": round(mean(&self.render_samples)),
                "p95Milliseconds": round(p95),
                "note": "CPU frame encoding; GPU execution is not measured.",
            },
        })
    }

    fn replace_asset(&mut self, asset: MeshAsset, document: MeshDocument) {
        // The scene holds asset handles, not GPU meshes; clearing drops the previous generation's last reference.
        populate_building_scene(&mut self.scene, asset.clone());
        self.asset = Some(asset);
        self.document = Some(document);
        self.render_samples.clear();
        self.reset_history = true;
    }

    fn apply(&mut self, command: BuildingCommand) {
        let result = match command {
            BuildingCommand::Preset(name) => self.set_preset(&name),
            BuildingCommand::Parameter(name, value) => {
                let mut overrides = self.overrides.clone();
                overrides.insert(name, Value::from(value));
                self.regenerate(overrides)
            }
            BuildingCommand::Frame => {
                self.fit_camera();
                Ok(())
            }
            BuildingCommand::SaveRecipe => self.save(RECIPE_FILE, Some(self.recipe())),
            BuildingCommand::Bake => self.save(BAKE_FILE, self.baked_mesh()),
        };
        if let Err(error) = result {
            self.failure = error.to_string();
        }
    }

    fn save(&mut self, file_name: &str, value: Option<Value>) -> AppResult {
        let value = value.ok_or("Nothing to save yet.")?;
        let text = serde_json::to_string_pretty(&value)?;
        self.notice = format!("Saved {}", save_text_file(file_name, &text)?);
        Ok(())
    }

    /// The orbit camera with its image centered beside the sidebar.
    fn view_camera(&self, viewport: Vec2) -> ShiftedCamera<'_, OrbitCamera> {
        ShiftedCamera::between_insets(&self.camera, viewport.x, 0.0, sidebar_width(viewport.x))
    }
}

impl App for BuildingExample {
    fn start(&mut self, context: &mut StartContext<'_>) -> AppResult {
        self.backend = context.capabilities.backend.label();
        Ok(())
    }

    fn input(&mut self, frame: &mut Frame<'_>) -> AppResult {
        for command in self.hud.take_commands() {
            self.apply(command);
        }

        // Scrolling over the sidebar stays with it.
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

    fn render(&mut self, frame: &mut Frame<'_>, target: &mut RenderTarget<'_>) -> AppResult {
        if std::mem::take(&mut self.reset_history) {
            target.renderer().reset_history();
        }
        let lights = [LIGHT];
        let inputs = FrameInputs {
            lights: &lights,
            ambient: Some(AMBIENT),
            clear_color: CLEAR_COLOR,
            ..FrameInputs::default()
        };
        let camera = self.view_camera(frame.viewport.logical_size);
        let stopwatch = Stopwatch::start();
        target.draw(&self.scene, &camera, &inputs)?;
        self.render_samples.push(stopwatch.elapsed_milliseconds());
        if self.render_samples.len() > TIMING_SAMPLES {
            self.render_samples.remove(0);
        }
        Ok(())
    }

    fn presentation(&mut self, frame: &mut Frame<'_>) -> AppResult {
        let view = HudView {
            editable: self.mode == BuildingMode::Editable,
            presets: self.presets.keys().map(String::as_str).collect(),
            preset: &self.preset,
            parameters: &self.parameters,
            notice: &self.notice,
            failure: &self.failure,
            stats: serde_json::to_string_pretty(&self.snapshot()).unwrap_or_default(),
        };
        self.hud.poll_reload(f64::from(frame.time.elapsed_seconds));
        self.hud.publish(view, self.dock_height);
        Ok(())
    }

    fn game_page(&mut self) -> Option<&mut GamePage> {
        Some(self.hud.page_mut())
    }

    fn ui(&mut self, context: &egui::Context, _frame: &mut Frame<'_>) {
        self.dock_height = development_dock_height(context);
    }
}

/// Scalar parameters with bounds, read from an evaluation's descriptors.
fn scalar_parameters(geometry: &GeometryData) -> Vec<NumericParameter> {
    geometry
        .parameters
        .iter()
        .filter(|parameter| parameter.get("type").and_then(Value::as_str) == Some("scalar"))
        .filter_map(|parameter| {
            let number = |name: &str| parameter.get(name).and_then(Value::as_f64);
            Some(NumericParameter {
                name: parameter.get("name")?.as_str()?.to_owned(),
                value: number("value")?,
                minimum: number("min")?,
                maximum: number("max")?,
                step: number("step").unwrap_or(0.0),
            })
        })
        .collect()
}

/// Mean of a timing distribution, or zero without samples.
fn mean(samples: &[f64]) -> f64 {
    if samples.is_empty() { 0.0 } else { samples.iter().sum::<f64>() / samples.len() as f64 }
}

/// Round a displayed measurement to four decimals.
fn round(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}
