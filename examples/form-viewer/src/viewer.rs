// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The FORM viewer: one of the bundled assets at a time, compiled with the parameters its page edits.

use joy_engine::form::{
    FormInstance,
    InstanceScript,
};
use joy_engine::game_ui::{
    AuthoredPage,
    GamePage,
    PageUi,
    PageValue,
};
use joy_engine::prelude::*;
use joy_engine::serde_json::{
    Map,
    Value,
};

/// Built-in assets, compiled from source at startup so the viewer runs identically natively and in browsers.
const ASSETS: [(&str, &str); 6] = [
    ("assets/form/structures/building.form", include_str!("../../../assets/form/structures/building.form")),
    ("assets/form/structures/cottage.forminst", include_str!("../../../assets/form/structures/cottage.forminst")),
    ("assets/form/structures/warehouse.forminst", include_str!("../../../assets/form/structures/warehouse.forminst")),
    ("assets/form/structures/apartments.forminst", include_str!("../../../assets/form/structures/apartments.forminst")),
    ("assets/examples/parametric-bridge.form", include_str!("../../../assets/examples/parametric-bridge.form")),
    ("assets/examples/satellite-garden.form", include_str!("../../../assets/examples/satellite-garden.form")),
];

/// Each shading model and the name the page shows for it.
const SHADINGS: [(&str, ShadingModel<'static>); 3] =
    [("Lit", ShadingModel::Lit), ("Layered", ShadingModel::Layered), ("Unlit", ShadingModel::Unlit)];

/// The interface page. It links its style sheet by name.
const PAGE_PATH: &str = "assets/ui/hud.html";

/// Names of the settings the page edits.
mod value {
    pub const ASSET: &str = "asset";
    pub const SHADING: &str = "shading";
    pub const HOURS: &str = "hours";
}

/// Camera distance limits in world units, and the exponential zoom per logical pixel of scrolling.
const DISTANCE_LIMITS: (f32, f32) = (2.0, 200.0);
const ZOOM_SENSITIVITY: f32 = 0.001;

/// One scalar parameter exposed as a slider.
struct Parameter {
    name: String,
    value: f64,
    minimum: f64,
    maximum: f64,
    step: f64,
}

/// The viewer: the chosen asset compiled with its parameters, the scene and sky it stands in, and its page.
pub struct FormViewer {
    library: FormAssetLibrary,
    scene: RenderScene,
    camera: OrbitCamera,
    environment: EnvironmentSystem,
    lighting: Option<EnvironmentLighting>,
    selected: usize,
    shading: ShadingModel<'static>,
    parameters: Vec<Parameter>,
    instance: Option<MeshInstanceId>,
    error: Option<String>,
    dirty: bool,
    reframe: bool,
    hours: f64,
    drag: Option<Vec2>,
    page: AuthoredPage,
}

impl FormViewer {
    /// Load the page and get ready to compile the first asset.
    pub fn new() -> Result<Self, AppError> {
        let environment = EnvironmentSystem::new(EnvironmentOptions {
            time_of_day: 15.5 / 24.0,
            ..Default::default()
        })?;
        let assets = joy_engine::game_assets![in "examples/form-viewer": "assets/ui/hud.html", "assets/ui/hud.css"];
        let mut page = AuthoredPage::open(PAGE_PATH, assets)?;
        page.set("assets", PageValue::list(ASSETS.map(|(path, _)| asset_name(path))));
        page.set("shadings", PageValue::list(SHADINGS.map(|(name, _)| name)));
        Ok(Self {
            library: FormAssetLibrary::new(),
            scene: RenderScene::new(),
            camera: OrbitCamera {
                yaw: 0.65,
                pitch: 0.38,
                ..Default::default()
            },
            environment,
            lighting: None,
            selected: 0,
            shading: ShadingModel::Lit,
            parameters: Vec::new(),
            instance: None,
            error: None,
            dirty: true,
            reframe: true,
            hours: 15.5,
            drag: None,
            page,
        })
    }

    /// What the viewer shows, for tests: the asset, the drawn size, the parameter values, and the camera distance.
    #[cfg(test)]
    pub fn snapshot(&self) -> Value {
        let drawn = self.instance.and_then(|id| self.scene.get(id));
        joy_engine::serde_json::json!({
            "asset": asset_name(ASSETS[self.selected].0),
            "extent": drawn.map(|instance| (instance.asset.bounds().max - instance.asset.bounds().min).to_array()),
            "parameters": self.parameters.iter().map(|parameter| parameter.value).collect::<Vec<_>>(),
            "distance": self.camera.distance,
        })
    }

    /// Apply a setting the author changed on the page.
    fn apply(&mut self, name: &str, edited: &PageValue) -> AppResult {
        match name {
            value::ASSET => {
                let chosen = ASSETS.iter().position(|(path, _)| edited.text() == Some(asset_name(path)));
                self.selected = chosen.unwrap_or(self.selected);
                self.parameters.clear();
                self.dirty = true;
                self.reframe = true;
            }
            value::SHADING => {
                let chosen = SHADINGS.iter().find(|(name, _)| edited.text() == Some(name));
                self.shading = chosen.map_or(self.shading, |(_, shading)| *shading);
                self.dirty = true;
            }
            value::HOURS => {
                self.hours = edited.number().unwrap_or(self.hours);
                self.environment.set_time_of_day(self.hours / 24.0)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Recompile the selected asset with the current parameters and replace the drawn instance.
    fn rebuild(&mut self) {
        self.dirty = false;
        let (path, text) = ASSETS[self.selected];
        let overrides: Map<String, Value> =
            self.parameters.iter().map(|parameter| (parameter.name.clone(), Value::from(parameter.value))).collect();
        // Instances read their referenced script from the same built-in table.
        let mut read = |file: &str| -> Result<String, String> {
            ASSETS
                .iter()
                .find(|(asset, _)| *asset == file)
                .map(|(_, text)| (*text).to_owned())
                .ok_or(format!("missing {file}"))
        };
        let asset = match self.library.resolve(path, text, &mut read, &overrides, self.shading) {
            Ok(asset) => asset,
            Err(error) => {
                self.error = Some(error.to_string());
                return;
            }
        };
        self.error = None;
        if self.parameters.is_empty() {
            self.parameters = scalar_parameters(path, text);
        }
        if self.reframe {
            self.reframe = false;
            let bounds = asset.bounds();
            self.camera.frame_positions(&[bounds.min, bounds.max]);
            self.camera.distance *= 1.2;
        }
        if let Some(previous) = self.instance.take() {
            self.scene.remove(previous);
        }
        self.instance = Some(self.scene.insert(MeshInstance::new(asset)));

        // A ground plane under the asset receives its shadow.
        let bounds = self.scene.get(self.instance.unwrap()).map(|instance| instance.asset.bounds());
        if let Some(bounds) = bounds {
            let size = (bounds.max - bounds.min).max_element() * 4.0;
            let ground = Transform::new(
                Vec3::new(
                    (bounds.min.x + bounds.max.x) * 0.5,
                    bounds.min.y - 0.05,
                    (bounds.min.z + bounds.max.z) * 0.5,
                ),
                Vec3::ZERO,
                Vec3::new(size, 0.1, size),
            );
            let keep: Vec<MeshInstanceId> =
                self.scene.iter().map(|(id, _)| id).filter(|id| Some(*id) != self.instance).collect();
            for id in keep {
                self.scene.remove(id);
            }
            self.scene.insert(
                MeshInstance::new(primitive_box()).with_transform(ground).with_tint(LinearColor::rgb(0.54, 0.6, 0.6)),
            );
        }
    }
}

impl App for FormViewer {
    fn input(&mut self, frame: &mut Frame<'_>) -> AppResult {
        for (name, edited) in self.page.take_edits() {
            self.apply(&name, &edited)?;
        }

        let distance = self.camera.distance * (frame.input.scroll().y * ZOOM_SENSITIVITY).exp();
        self.camera.distance = distance.clamp(DISTANCE_LIMITS.0, DISTANCE_LIMITS.1);

        let pointer = frame.input.pointer();
        if frame.input.action("orbit").value > 0.0 && pointer.active {
            if let Some(previous) = self.drag {
                let delta = pointer.position - previous;
                self.camera.yaw -= delta.x * 0.008;
                self.camera.pitch = (self.camera.pitch + delta.y * 0.006).clamp(-0.2, 1.45);
            }
            self.drag = Some(pointer.position);
        } else {
            self.drag = None;
        }
        Ok(())
    }

    fn simulation(&mut self, frame: &mut Frame<'_>) -> AppResult {
        let environment = self.environment.step(f64::from(frame.time.elapsed_seconds))?;
        self.lighting = Some(environment_lighting(&environment, &SkyOptions::default()));
        if self.dirty {
            self.rebuild();
        }
        Ok(())
    }

    fn render(&mut self, _frame: &mut Frame<'_>, target: &mut RenderTarget<'_>) -> AppResult {
        let inputs = FrameInputs {
            environment: self.lighting.as_ref(),
            clear_color: LinearColor::new(0.09, 0.16, 0.2, 1.0),
            ..Default::default()
        };
        Ok(target.draw(&self.scene, &self.camera, &inputs)?)
    }

    fn presentation(&mut self, frame: &mut Frame<'_>) -> AppResult {
        self.page.poll_reload(f64::from(frame.time.elapsed_seconds));
        self.page.set(value::ASSET, asset_name(ASSETS[self.selected].0));
        self.page.set(value::SHADING, shading_name(self.shading));
        self.page.set(value::HOURS, self.hours);
        self.page.set("has_parameters", !self.parameters.is_empty());
        self.page.set("failure", self.error.as_deref().unwrap_or_default());
        let parameters = &mut self.parameters;
        let changed = self.page.build("parameters", |ui| {
            parameters.iter_mut().map(|parameter| parameter_slider(ui, parameter)).fold(false, |any, one| any | one)
        });
        self.dirty |= changed == Some(true);
        Ok(())
    }

    fn game_page(&mut self) -> Option<&mut GamePage> {
        Some(&mut self.page)
    }
}

/// Draw one parameter's slider and apply what the author did to it, in the parameter's own steps.
fn parameter_slider(ui: &mut PageUi<'_>, parameter: &mut Parameter) -> bool {
    let mut value = parameter.value as f32;
    let range = (parameter.minimum as f32)..=(parameter.maximum as f32);
    let slider = ui.slider(&parameter.name.replace('_', " "), &mut value, range);
    let id = format!("parameter-{}", parameter.name);
    if ui.document().attr(slider.node(), "id") != Some(&id) {
        ui.document().set_attr(slider.node(), "id", Some(&id));
    }
    if !slider.changed() {
        return false;
    }
    let mut stepped = f64::from(value);
    if parameter.step > 0.0 {
        let steps = ((stepped - parameter.minimum) / parameter.step).round();
        stepped = parameter.minimum + (steps * parameter.step);
    }
    stepped = stepped.clamp(parameter.minimum, parameter.maximum);
    let changed = stepped != parameter.value;
    parameter.value = stepped;
    changed
}

/// The name the page shows for a shading model.
fn shading_name(shading: ShadingModel<'static>) -> &'static str {
    SHADINGS.iter().find(|(_, model)| *model == shading).map_or("", |(name, _)| name)
}

/// File name without folders, for the asset menu.
fn asset_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Scalar parameters with bounds, read from an evaluation with default values.
fn scalar_parameters(path: &str, text: &str) -> Vec<Parameter> {
    let source = if path.ends_with(".forminst") {
        let Ok(instance) = FormInstance::read(text) else {
            return Vec::new();
        };
        let source = match &instance.script {
            InstanceScript::Packed(source) => source.clone(),
            InstanceScript::Reference(_) => {
                let script = instance.script_path(path).ok().flatten().unwrap_or_default();
                ASSETS
                    .iter()
                    .find(|(asset, _)| *asset == script)
                    .map_or_else(String::new, |(_, text)| (*text).to_owned())
            }
        };
        (source, Value::Object(instance.overrides))
    } else {
        (text.to_owned(), Value::Object(Map::new()))
    };
    let Ok(geometry) = joy_engine::form::compile(&source.0, &source.1, None) else {
        return Vec::new();
    };
    geometry
        .parameters
        .iter()
        .filter(|parameter| parameter.get("type").and_then(Value::as_str) == Some("scalar"))
        .filter_map(|parameter| {
            let number = |name: &str| parameter.get(name).and_then(Value::as_f64);
            Some(Parameter {
                name: parameter.get("name")?.as_str()?.to_owned(),
                value: number("value")?,
                minimum: number("min")?,
                maximum: number("max")?,
                step: number("step").unwrap_or(0.0),
            })
        })
        .collect()
}
