// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! [`MaterialPreview`]: the scene the preview draws: one shape wearing the baked material, its camera, and its light.
//! It draws into a region of the shared frame, as every engine tool's preview does, so what it shows is what a game
//! will.

use crate::constants::AlphaMode;
use crate::preview::environments::PreviewEnvironment;
use crate::preview::material::{
    BakedMapPixels,
    MipChain,
};
use crate::preview::shapes::{
    Displacement,
    HeightMap,
    PreviewShape,
    shape_mesh,
};
use joy_engine::core::{
    LinearColor,
    Transform,
};
use joy_engine::math::{
    DVec3,
    Quat,
    Vec2,
    Vec3,
};
use joy_engine::rendering::{
    AlphaMode as EngineAlphaMode,
    DirectionalLight,
    EnvironmentMap,
    FrameInputs,
    ImageLighting,
    Material,
    MaterialAsset,
    MeshAsset,
    MeshInstance,
    MeshInstanceId,
    OrbitCamera,
    RegionCamera,
    RenderPassKind,
    RenderScene,
    STUDIO_AMBIENT,
    STUDIO_BACKGROUND,
    STUDIO_KEY_DIRECTION,
    STUDIO_KEY_INTENSITY,
    ShadowQuality,
    SurfaceLayer,
    SurfaceMaps,
    TextureAsset,
    studio_shadow_options,
};
use joy_engine::runtime::RenderTarget;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::f32::consts::PI;
use std::ops::RangeInclusive;

/// The camera a preview starts at and resets to.
const HOME_CAMERA: OrbitCamera = OrbitCamera {
    target: Vec3::ZERO,
    distance: 3.6,
    radius: 1.2,
    yaw: 0.45,
    pitch: 0.32,
    vertical_fov_radians: 38.0 * PI / 180.0,
    near_clip: None,
    far_clip: None,
};

/// How near and far the camera zooms, in world units from the shape's center.
const ZOOM_RANGE: RangeInclusive<f32> = 1.6..=12.0;

/// Orbit and light rotation per logical pixel dragged, in radians.
const ORBIT_RADIANS_PER_PIXEL: f32 = 0.008;
const LIGHT_RADIANS_PER_PIXEL: f32 = 0.01;

/// Pitch limit in radians, short of the poles.
const PITCH_LIMIT: f32 = 1.45;

/// Environment radiance multiplier.
const ENVIRONMENT_INTENSITY: f32 = 1.0;

/// Middle gray (sRGB 128) in linear light, for a surface without a base color map.
const MIDDLE_GRAY: f32 = 0.2158;

// What the material record calls its maps; `Textures::resolve` turns the names back into textures.
const BASE_COLOR_SOURCE: &str = "base_color";
const NORMAL_SOURCE: &str = "normal";
const EMISSIVE_SOURCE: &str = "emissive";
const METALLIC_SOURCE: &str = "metallic";
const ROUGHNESS_SOURCE: &str = "roughness";
const OCCLUSION_SOURCE: &str = "occlusion";

/// A rectangle of the window the preview draws in, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewRegion {
    pub min: Vec2,
    pub size: Vec2,
}

/// How the preview shows a material; none of it changes the material.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewSettings {
    pub shape: PreviewShape,
    pub environment: PreviewEnvironment,
    /// Tiles across one UV unit.
    pub tiling: f32,
    /// Push the surface out by its height. The engine doesn't displace, so this is off unless asked for: the preview
    /// shows what a game will.
    pub displacement: bool,
    /// Radians around +Y; turns the environment and the key light together.
    pub light_rotation: f32,
}

impl Default for PreviewSettings {
    fn default() -> Self {
        PreviewSettings {
            shape: PreviewShape::Sphere,
            environment: PreviewEnvironment::Studio,
            tiling: 1.0,
            displacement: false,
            light_rotation: 0.0,
        }
    }
}

/// A material on a shape: plain gray until it has one.
pub struct MaterialPreview {
    scene: RenderScene,
    instance: Option<MeshInstanceId>,
    /// The engine's material for the last bake, kept when the shape changes.
    material: Option<MaterialAsset>,
    relief: Option<Relief>,
    environments: HashMap<PreviewEnvironment, EnvironmentMap>,
    settings: PreviewSettings,
    camera: OrbitCamera,
    /// Why the material, the shape, its light, or the last frame couldn't be drawn.
    material_error: Option<String>,
    mesh_error: Option<String>,
    frame_error: Option<String>,
    /// The shape needs building again (its kind, tiling, or displacement changed).
    rebuild_mesh: bool,
}

/// A bake's heights, for displacement.
struct Relief {
    heights: HeightMap,
    /// Displacement per unit of height, as a fraction of a tile.
    scale: f32,
}

impl Default for MaterialPreview {
    fn default() -> Self {
        let (material, material_error) = build_material(None);
        MaterialPreview {
            scene: RenderScene::new(),
            instance: None,
            material,
            relief: None,
            environments: HashMap::new(),
            settings: PreviewSettings::default(),
            camera: HOME_CAMERA,
            material_error,
            mesh_error: None,
            frame_error: None,
            rebuild_mesh: true,
        }
    }
}

impl MaterialPreview {
    pub fn settings(&self) -> PreviewSettings {
        self.settings
    }

    pub fn set_settings(&mut self, settings: PreviewSettings) {
        let before = std::mem::replace(&mut self.settings, settings);
        self.rebuild_mesh |= (settings.shape, settings.tiling, settings.displacement)
            != (before.shape, before.tiling, before.displacement);
    }

    /// Show a bake (or plain gray for `None`).
    pub fn set_material(&mut self, maps: Option<&BakedMapPixels>) {
        (self.material, self.material_error) = build_material(maps);
        self.relief = maps.and_then(bake_relief);
        // A displaced shape follows the new heights.
        self.rebuild_mesh |= self.settings.displacement;
    }

    /// The camera and the light back where they started.
    pub fn reset_view(&mut self) {
        self.camera = HOME_CAMERA;
        self.settings.light_rotation = 0.0;
    }

    /// Orbit by a pointer movement in logical pixels.
    pub fn orbit(&mut self, delta: Vec2) {
        self.camera.yaw -= delta.x * ORBIT_RADIANS_PER_PIXEL;
        self.camera.pitch = (self.camera.pitch + (delta.y * ORBIT_RADIANS_PER_PIXEL)).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    /// Turn the light by a horizontal pointer movement in logical pixels.
    pub fn turn_light(&mut self, delta: f32) {
        self.settings.light_rotation += delta * LIGHT_RADIANS_PER_PIXEL;
    }

    /// Zoom in by `factor` (above 1 moves closer).
    pub fn zoom(&mut self, factor: f32) {
        self.camera.distance = (self.camera.distance / factor).clamp(*ZOOM_RANGE.start(), *ZOOM_RANGE.end());
    }

    /// Why the preview can't draw what it should, if it can't.
    pub fn error(&self) -> Option<&str> {
        self.material_error.as_deref().or(self.mesh_error.as_deref()).or(self.frame_error.as_deref())
    }

    /// Draw the frame: the material in `region`, or just the background without one (a hidden or a flat preview).
    pub fn render(&mut self, target: &mut RenderTarget<'_>, region: Option<PreviewRegion>) {
        self.frame_error = self.draw(target, region).err();
    }

    fn draw(&mut self, target: &mut RenderTarget<'_>, region: Option<PreviewRegion>) -> Result<(), String> {
        let Some(region) = region.filter(|region| region.size.cmpge(Vec2::ONE).all()) else {
            let inputs = FrameInputs {
                clear_color: STUDIO_BACKGROUND,
                ..FrameInputs::default()
            };
            return target.draw(&RenderScene::new(), &self.camera, &inputs).map_err(|error| error.to_string());
        };
        if std::mem::take(&mut self.rebuild_mesh) {
            self.mesh_error = self.build_mesh().err().map(|error| format!("The preview shape can't be drawn: {error}"));
        }
        if let Some(instance) = self.instance.and_then(|id| self.scene.get_mut(id)) {
            instance.set_slot_material(0, self.material.clone());
        }

        let renderer = target.renderer();
        let environment = self.settings.environment;
        let mut light_error = None;
        if let Entry::Vacant(entry) = self.environments.entry(environment) {
            match environment.prepare(renderer) {
                Ok(map) => {
                    entry.insert(map);
                }
                Err(error) => light_error = Some(format!("{} lighting is unavailable: {error}", environment.title())),
            }
        }
        let shadows = studio_shadow_options(renderer, &self.camera, ShadowQuality::Balanced);
        renderer.set_shadow_options(Some(shadows));

        let inputs = FrameInputs {
            directional_light: Some(self.key_light()),
            ambient: Some(STUDIO_AMBIENT),
            clear_color: STUDIO_BACKGROUND,
            image_lighting: self.environments.get(&environment).map(|map| ImageLighting {
                map,
                intensity: ENVIRONMENT_INTENSITY,
                rotation: self.settings.light_rotation,
            }),
            ..FrameInputs::default()
        };
        let window = renderer.logical_size();
        let camera = RegionCamera::new(&self.camera, window, region.min, region.size);
        target.draw(&self.scene, &camera, &inputs).map_err(|error| format!("Preview unavailable: {error}"))?;
        light_error.map_or(Ok(()), Err)
    }

    /// The studio's key light, turned with the environment.
    fn key_light(&self) -> DirectionalLight {
        let direction = DVec3::from_array(STUDIO_KEY_DIRECTION).as_vec3().normalize();
        DirectionalLight {
            direction: Quat::from_rotation_y(self.settings.light_rotation) * direction,
            intensity: STUDIO_KEY_INTENSITY as f32,
            ..DirectionalLight::default()
        }
    }

    /// The shape, tiled and (if asked) pushed out by the material's heights.
    fn build_mesh(&mut self) -> Result<(), String> {
        if let Some(previous) = self.instance.take() {
            self.scene.remove(previous);
        }
        let PreviewSettings {
            shape,
            tiling,
            displacement,
            ..
        } = self.settings;
        let displacement = self.relief.as_ref().filter(|relief| displacement && relief.scale != 0.0).map(|relief| {
            Displacement {
                heights: &relief.heights,
                // Relief is a fraction of a tile, so it shrinks as tiles do, matching the normal map.
                relief: relief.scale * shape.tile_world_size() / tiling,
            }
        });
        let asset = MeshAsset::new(&shape_mesh(shape, tiling, displacement)).map_err(|error| error.to_string())?;
        let mut instance = MeshInstance::new(asset).with_transform(Transform::IDENTITY);
        // Blended materials draw in the sorted transparent queue; the rest stays opaque and casts shadows.
        instance.pass = RenderPassKind::Opaque;
        self.instance = Some(self.scene.insert(instance));
        Ok(())
    }
}

/// A bake's maps as the engine's layered model reads them: the packed occlusion, roughness, and metallic map is three.
#[derive(Default)]
struct Textures {
    base_color: Option<TextureAsset>,
    normal: Option<TextureAsset>,
    emissive: Option<TextureAsset>,
    metallic: Option<TextureAsset>,
    roughness: Option<TextureAsset>,
    occlusion: Option<TextureAsset>,
}

impl Textures {
    fn new(maps: &BakedMapPixels) -> Result<Textures, String> {
        let texture = |chain: &MipChain| -> Result<Option<TextureAsset>, String> {
            let Some(pixels) = chain.levels.first() else { return Ok(None) };
            let texture = TextureAsset::from_rgba8(chain.size, chain.size, pixels.clone());
            texture.map(Some).map_err(|error| error.to_string())
        };
        // One channel of the packed map, in red, where the engine reads it.
        let channel = |channel: usize| -> Result<Option<TextureAsset>, String> {
            let Some(pixels) = maps.orm.levels.first() else { return Ok(None) };
            let single = pixels.as_chunks::<4>().0.iter().flat_map(|texel| [texel[channel], 0, 0, 255]).collect();
            let texture = TextureAsset::from_rgba8(maps.orm.size, maps.orm.size, single);
            texture.map(Some).map_err(|error| error.to_string())
        };
        Ok(Textures {
            base_color: texture(&maps.base_color)?,
            normal: texture(&maps.normal)?,
            emissive: texture(&maps.emissive)?,
            occlusion: channel(0)?,
            roughness: channel(1)?,
            metallic: channel(2)?,
        })
    }

    /// The texture a material record names.
    fn resolve(&self, source: &str) -> Option<TextureAsset> {
        match source {
            BASE_COLOR_SOURCE => self.base_color.clone(),
            NORMAL_SOURCE => self.normal.clone(),
            EMISSIVE_SOURCE => self.emissive.clone(),
            METALLIC_SOURCE => self.metallic.clone(),
            ROUGHNESS_SOURCE => self.roughness.clone(),
            OCCLUSION_SOURCE => self.occlusion.clone(),
            _ => None,
        }
    }
}

/// The engine's material for a bake, or why there's none (the shape then draws with its default material).
fn build_material(maps: Option<&BakedMapPixels>) -> (Option<MaterialAsset>, Option<String>) {
    let textures = match maps.map(Textures::new).transpose() {
        Ok(textures) => textures.unwrap_or_default(),
        Err(error) => return (None, Some(format!("The material's maps can't be drawn: {error}"))),
    };
    match MaterialAsset::with_textures(material_record(maps, &textures), |source| textures.resolve(source)) {
        Ok(material) => (Some(material), None),
        Err(error) => (None, Some(format!("The material can't be drawn: {error}"))),
    }
}

/// The material record: one layer with its maps by name, and plain values where a map is missing. The engine multiplies
/// each factor by its map, so a factor is one wherever there is a map.
fn material_record(maps: Option<&BakedMapPixels>, textures: &Textures) -> Material {
    let source = |texture: &Option<TextureAsset>, name: &str| texture.is_some().then(|| name.to_owned());
    let factor = |texture: &Option<TextureAsset>, plain: f32| if texture.is_some() { 1.0 } else { plain };
    let base = factor(&textures.base_color, MIDDLE_GRAY);
    let layer = SurfaceLayer {
        emissive: if textures.emissive.is_some() { LinearColor::WHITE } else { LinearColor::BLACK },
        maps: SurfaceMaps {
            base_color: source(&textures.base_color, BASE_COLOR_SOURCE),
            normal: source(&textures.normal, NORMAL_SOURCE),
            emissive: source(&textures.emissive, EMISSIVE_SOURCE),
            metallic: source(&textures.metallic, METALLIC_SOURCE),
            roughness: source(&textures.roughness, ROUGHNESS_SOURCE),
            occlusion: source(&textures.occlusion, OCCLUSION_SOURCE),
        },
        ..SurfaceLayer::metallic_roughness(
            LinearColor::rgb(base, base, base),
            factor(&textures.metallic, 0.0),
            factor(&textures.roughness, 0.5),
        )
    };
    let Some(settings) = maps.map(|maps| &maps.settings) else { return Material::layered(layer) };
    let alpha_mode = match settings.alpha_mode {
        AlphaMode::Opaque => EngineAlphaMode::Opaque,
        AlphaMode::Mask => EngineAlphaMode::Mask,
        AlphaMode::Blend => EngineAlphaMode::Blend,
    };
    Material {
        alpha_cutoff: settings.alpha_cutoff.clamp(0.0, 1.0) as f32,
        ..Material::layered(layer).with_alpha_mode(alpha_mode)
    }
}

/// A bake's heights, if it has them.
fn bake_relief(maps: &BakedMapPixels) -> Option<Relief> {
    let complete = maps.size > 0 && maps.height.len() == (maps.size as usize).pow(2);
    complete.then(|| Relief {
        heights: HeightMap {
            width: maps.size,
            height: maps.size,
            values: maps.height.clone(),
        },
        scale: maps.settings.relief as f32,
    })
}
