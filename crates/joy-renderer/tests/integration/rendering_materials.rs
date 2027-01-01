// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Textured PBR materials and image-based lighting on a real device: base color maps sample by UV, normal maps tilt
//! shading, environments light surfaces by orientation, and masked materials cast shadows with holes.
//!
//! Needs a GPU adapter (llvmpipe or SwiftShader is enough); without one each test prints a note and returns. Set
//! `JOY_RENDER_CAPTURE_DIR` to keep PNG captures. Native only.
#![cfg(not(target_arch = "wasm32"))]

use std::collections::HashMap;

use joy_core::color::srgb_to_linear;
use joy_core::math::DVec3;
use joy_core::math::{
    Vec2,
    Vec3,
    deterministic,
};
use joy_core::{
    LinearColor,
    Transform,
};
use joy_render_types::{
    AlphaMode,
    CustomShading,
    Material,
    Mesh,
    Shading,
    SurfaceLayer,
    SurfaceMaps,
};
use joy_renderer::{
    BackendPreference,
    CAPTURE_FORMAT,
    Camera,
    ColorVertex,
    DirectionalLight,
    EnvironmentData,
    EnvironmentLighting,
    EnvironmentMapOptions,
    EnvironmentPixels,
    FrameInputs,
    GpuContext,
    ImageLighting,
    MaterialAsset,
    MeshAsset,
    MeshInstance,
    OffscreenTarget,
    OrbitCamera,
    PointLight,
    RenderScene,
    Renderer,
    RendererOptions,
    Skylight,
    SurfaceTriangles,
    SurfaceVertex,
    TextureAsset,
    project_to_viewport,
};

const WIDTH: u32 = 256;
const HEIGHT: u32 = 192;

#[test]
fn transient_material_matches_resident_geometry_in_forward_and_deferred_paths() {
    let Some(gpu) = gpu() else {
        return;
    };
    let material = MaterialAsset::new(Material::layered(SurfaceLayer {
        base_color: LinearColor::rgb(0.42, 0.24, 0.10),
        metallic: 0.6,
        roughness: 0.42,
        ..Default::default()
    }))
    .unwrap();
    let mut mesh = quad(0.0, Material::default()).mesh;
    mesh.normals = None;
    let triangles: Vec<_> = mesh
        .indices
        .iter()
        .map(|index| ColorVertex {
            position: mesh.positions[*index as usize].as_vec3().to_array(),
            color: [1.0; 4],
        })
        .collect();
    let mut scene = RenderScene::new();
    scene.create_mesh(MeshAsset::with_materials(&mesh, vec![material.clone()]).unwrap());
    let camera = top_down();
    for deferred in [false, true] {
        let mut renderer = Renderer::new(
            &gpu,
            CAPTURE_FORMAT,
            RendererOptions {
                deferred,
                ..Default::default()
            },
        );
        let lighting = FrameInputs {
            ambient: Some(0.2),
            directional_light: Some(DirectionalLight::new(Vec3::new(0.3, 1.0, 0.4), LinearColor::WHITE, 2.0)),
            ..Default::default()
        };
        let resident = render(&gpu, &mut renderer, &scene, &camera, &lighting, "resident-pbr");
        let inputs = FrameInputs {
            opaque_triangles: &triangles,
            opaque_material: Some(&material),
            ..lighting
        };
        let transient = render(&gpu, &mut renderer, &RenderScene::new(), &camera, &inputs, "transient-pbr");
        let expected = pixel_at(&resident, &camera, Vec3::ZERO);
        let actual = pixel_at(&transient, &camera, Vec3::ZERO);
        assert!(actual.iter().any(|value| *value > 20), "surface must be visible");
        for (a, b) in actual.into_iter().zip(expected) {
            assert!(a.abs_diff(b) <= 3, "transient PBR must match resident PBR: {actual:?} / {expected:?}");
        }
        let blended =
            MaterialAsset::new(Material::unlit(LinearColor::WHITE).with_alpha_mode(AlphaMode::Blend)).unwrap();
        let target = OffscreenTarget::new(&gpu, WIDTH, HEIGHT).unwrap();
        let invalid = FrameInputs {
            opaque_material: Some(&blended),
            ..inputs
        };
        assert!(renderer.render(&RenderScene::new(), &camera, &invalid, target.view()).is_err());
        let missing = MaterialAsset::new(Material::new(Shading::Custom(CustomShading {
            model: "not-registered".into(),
            ..Default::default()
        })))
        .unwrap();
        let unavailable = FrameInputs {
            opaque_material: Some(&missing),
            ..inputs
        };
        renderer.render(&RenderScene::new(), &camera, &unavailable, target.view()).unwrap();
        assert_eq!(renderer.diagnostics().unavailable_materials, 1);
    }
}

#[test]
fn independent_transient_surfaces_preserve_uvs_normals_and_materials() {
    let Some(gpu) = gpu() else {
        return;
    };
    let texture = TextureAsset::from_rgba8(2, 1, vec![255, 30, 5, 255, 5, 30, 255, 255]).unwrap();
    let first = MaterialAsset::with_textures(
        Material::layered(SurfaceLayer {
            roughness: 0.6,
            maps: SurfaceMaps {
                base_color: Some("surface".into()),
                ..Default::default()
            },
            ..Default::default()
        }),
        |_| Some(texture.clone()),
    )
    .unwrap();
    let second = MaterialAsset::new(Material::layered(SurfaceLayer {
        base_color: LinearColor::rgb(0.12, 0.7, 0.2),
        metallic: 0.7,
        roughness: 0.3,
        ..Default::default()
    }))
    .unwrap();
    let mut scene = RenderScene::new();
    let mut vertices = [Vec::new(), Vec::new()];
    for (index, material) in [&first, &second].into_iter().enumerate() {
        let mut mesh = quad(0.0, Material::default()).mesh;
        mesh.indices = if index == 0 { vec![0, 2, 1] } else { vec![0, 3, 2] };
        let normal = Vec3::new(0.35, 1.0, 0.15).normalize();
        mesh.normals = Some(vec![normal; 4]);
        vertices[index] = mesh
            .indices
            .iter()
            .map(|i| SurfaceVertex {
                position: mesh.positions[*i as usize].as_vec3().to_array(),
                normal: normal.to_array(),
                uv: mesh.uvs.as_ref().unwrap()[*i as usize].to_array(),
                color: [1.0; 4],
            })
            .collect();
        scene.create_mesh(MeshAsset::with_materials(&mesh, vec![material.clone()]).unwrap());
    }
    // An incomplete trailing triangle must not shift the following batch.
    let trailing = vertices[0][0];
    vertices[0].push(trailing);
    let surfaces = [
        SurfaceTriangles {
            vertices: &vertices[0],
            material: &first,
        },
        SurfaceTriangles {
            vertices: &vertices[1],
            material: &second,
        },
    ];
    for deferred in [false, true] {
        let mut renderer = Renderer::new(
            &gpu,
            CAPTURE_FORMAT,
            RendererOptions {
                deferred,
                ..Default::default()
            },
        );
        let camera = top_down();
        let lighting = FrameInputs {
            ambient: Some(0.4),
            directional_light: Some(DirectionalLight::new(Vec3::new(0.4, 1.0, 0.2), LinearColor::WHITE, 2.0)),
            ..Default::default()
        };
        let resident = render(&gpu, &mut renderer, &scene, &camera, &lighting, "surface-resident");
        let inputs = FrameInputs {
            opaque_surfaces: &surfaces,
            ..lighting
        };
        let transient = render(&gpu, &mut renderer, &RenderScene::new(), &camera, &inputs, "surface-transient");
        for z in [-0.7, 0.2, 0.7] {
            for x in [-0.7, 0.2, 0.7] {
                let p = Vec3::new(x, 0.0, z);
                let expected = pixel_at(&resident, &camera, p);
                let actual = pixel_at(&transient, &camera, p);
                assert!(
                    actual.into_iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 3),
                    "surface mismatch at {p:?}: {actual:?} / {expected:?}"
                );
            }
        }
        let masked = MaterialAsset::new(Material::default().with_alpha_mode(AlphaMode::Mask)).unwrap();
        let invalid_surfaces = [SurfaceTriangles {
            vertices: &vertices[0],
            material: &masked,
        }];
        let invalid = FrameInputs {
            opaque_surfaces: &invalid_surfaces,
            ..lighting
        };
        let target = OffscreenTarget::new(&gpu, WIDTH, HEIGHT).unwrap();
        assert!(renderer.render(&RenderScene::new(), &camera, &invalid, target.view()).is_err());
    }
}

fn gpu() -> Option<GpuContext> {
    match pollster::block_on(GpuContext::headless(BackendPreference::Auto)) {
        Ok(gpu) => Some(gpu),
        Err(error) => {
            eprintln!("skipping GPU test: {error}");
            None
        }
    }
}

/// An opaque, fully rough, white layered material with `maps`.
fn material(maps: SurfaceMaps) -> Material {
    Material::layered(SurfaceLayer {
        roughness: 1.0,
        maps,
        ..SurfaceLayer::default()
    })
}

/// A mesh and the one material its slot draws with.
#[derive(Clone)]
struct Model {
    mesh: Mesh,
    material: Material,
}

/// A horizontal two-unit quad at height `y`, facing up, with UVs running +X and +Z from the top-left corner.
fn quad(y: f64, material: Material) -> Model {
    let mesh = Mesh {
        positions: vec![
            DVec3::new(-1.0, y, -1.0),
            DVec3::new(1.0, y, -1.0),
            DVec3::new(1.0, y, 1.0),
            DVec3::new(-1.0, y, 1.0),
        ],
        normals: Some(vec![Vec3::Y; 4]),
        uvs: Some(vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0), Vec2::new(0.0, 1.0)]),
        ..Mesh::new(Vec::new(), vec![0, 2, 1, 0, 3, 2])
    };
    Model {
        mesh,
        material,
    }
}

/// A UV sphere of radius one with outward normals.
fn sphere(material: Material) -> Model {
    let (rings, segments) = (24_u32, 48_u32);
    let (mut positions, mut normals, mut uvs, mut indices) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for ring in 0..=rings {
        let polar = std::f64::consts::PI * f64::from(ring) / f64::from(rings);
        for segment in 0..=segments {
            let azimuth = std::f64::consts::TAU * f64::from(segment) / f64::from(segments);
            let normal = DVec3::new(
                deterministic::sin(polar) * deterministic::cos(azimuth),
                deterministic::cos(polar),
                deterministic::sin(polar) * deterministic::sin(azimuth),
            );
            positions.push(normal);
            normals.push(normal.as_vec3());
            uvs.push(Vec2::new(segment as f32 / segments as f32, ring as f32 / rings as f32));
        }
    }
    for ring in 0..rings {
        for segment in 0..segments {
            let a = ring * (segments + 1) + segment;
            let b = a + segments + 1;
            indices.extend([a, a + 1, b, a + 1, b + 1, b]);
        }
    }
    let mesh = Mesh {
        normals: Some(normals),
        uvs: Some(uvs),
        ..Mesh::new(positions, indices)
    };
    Model {
        mesh,
        material,
    }
}

fn asset(model: &Model, textures: &HashMap<&str, TextureAsset>) -> MeshAsset {
    let material = MaterialAsset::with_textures(model.material.clone(), |source| textures.get(source).cloned())
        .expect("valid material");
    MeshAsset::with_materials(&model.mesh, vec![material]).expect("valid mesh")
}

fn render(
    gpu: &GpuContext,
    renderer: &mut Renderer,
    scene: &RenderScene,
    camera: &OrbitCamera,
    inputs: &FrameInputs<'_>,
    name: &str,
) -> Vec<u8> {
    let target = OffscreenTarget::new(gpu, WIDTH, HEIGHT).expect("capture target");
    renderer.resize(WIDTH, HEIGHT, 1.0);
    renderer.render(scene, camera, inputs, target.view()).expect("frame renders");
    let pixels = target.read_rgba(gpu).expect("readback");
    if let Ok(directory) = std::env::var("JOY_RENDER_CAPTURE_DIR") {
        std::fs::create_dir_all(&directory).expect("capture directory");
        let path = std::path::Path::new(&directory).join(format!("{name}.png"));
        image::save_buffer(&path, &pixels, WIDTH, HEIGHT, image::ColorType::Rgba8).expect("png written");
    }
    pixels
}

fn pixel_at(pixels: &[u8], camera: &OrbitCamera, world: Vec3) -> [u8; 3] {
    let frame = camera.camera_frame(WIDTH as f32 / HEIGHT as f32);
    let point = project_to_viewport(world, frame.view_projection(), Vec2::new(WIDTH as f32, HEIGHT as f32))
        .expect("point is on screen");
    let offset = ((point.y as u32 * WIDTH + point.x as u32) * 4) as usize;
    [pixels[offset], pixels[offset + 1], pixels[offset + 2]]
}

/// Luminance of a display pixel in linear light, on the display's 0-255 scale: the presentation pass encodes sRGB, so
/// brightness ratios are compared after decoding.
fn luminance(color: [u8; 3]) -> f32 {
    let linear = color.map(|channel| (srgb_to_linear(f64::from(channel) / 255.0) * 255.0) as f32);
    (0.2126 * linear[0]) + (0.7152 * linear[1]) + (0.0722 * linear[2])
}

fn top_down() -> OrbitCamera {
    OrbitCamera {
        distance: 5.0,
        pitch: 1.45,
        yaw: 0.0,
        ..OrbitCamera::default()
    }
}

#[test]
fn base_color_maps_sample_by_uv() {
    let Some(gpu) = gpu() else {
        return;
    };
    // Left texel red, right texel blue: U runs along +X.
    let texture = TextureAsset::from_rgba8(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
    let textures = HashMap::from([("checker.png", texture)]);
    let maps = SurfaceMaps {
        base_color: Some("checker.png".into()),
        ..Default::default()
    };
    let mut scene = RenderScene::new();
    scene.insert(MeshInstance::new(asset(&quad(0.0, material(maps)), &textures)));
    let camera = top_down();
    let mut renderer = Renderer::new(&gpu, CAPTURE_FORMAT, RendererOptions::default());
    let inputs = FrameInputs {
        ambient: Some(1.0),
        ..FrameInputs::default()
    };
    let pixels = render(&gpu, &mut renderer, &scene, &camera, &inputs, "material-base-color");
    let left = pixel_at(&pixels, &camera, Vec3::new(-0.5, 0.0, 0.0));
    let right = pixel_at(&pixels, &camera, Vec3::new(0.5, 0.0, 0.0));
    assert!(left[0] > 120 && left[2] < 40, "left texel should be red: {left:?}");
    assert!(right[2] > 120 && right[0] < 40, "right texel should be blue: {right:?}");

    // Dropping the scene releases the material; a later frame without it still renders.
    drop(scene);
    render(&gpu, &mut renderer, &RenderScene::new(), &camera, &inputs, "material-released");
}

/// A texture drawn far smaller than its size samples its generated mips: a one-texel checkerboard seen from afar is an
/// even gray instead of shimmering black and white texels.
#[test]
fn minified_textures_average_through_their_mips() {
    let Some(gpu) = gpu() else {
        return;
    };
    let size = 128_u32;
    let checker: Vec<u8> = (0..size * size)
        .flat_map(|index| {
            let value = if ((index % size) + (index / size)).is_multiple_of(2) { 255 } else { 0 };
            [value, value, value, 255]
        })
        .collect();
    let texture = TextureAsset::from_rgba8(size, size, checker).unwrap();
    let textures = HashMap::from([("checker.png", texture)]);
    let maps = SurfaceMaps {
        base_color: Some("checker.png".into()),
        ..Default::default()
    };
    let mut scene = RenderScene::new();
    scene.insert(MeshInstance::new(asset(&quad(0.0, material(maps)), &textures)));

    // From forty units away the two-unit quad spans about a dozen pixels, so each pixel covers roughly ten texels.
    let camera = OrbitCamera {
        distance: 40.0,
        ..top_down()
    };
    let mut renderer = Renderer::new(&gpu, CAPTURE_FORMAT, RendererOptions::default());
    let inputs = FrameInputs {
        ambient: Some(1.0),
        ..FrameInputs::default()
    };
    let pixels = render(&gpu, &mut renderer, &scene, &camera, &inputs, "material-minified-checker");
    let center = pixel_at(&pixels, &camera, Vec3::ZERO);
    let mut block = Vec::new();
    for dy in -2_i32..=2 {
        for dx in -2_i32..=2 {
            let x = ((WIDTH / 2) as i32 + dx) as u32;
            let y = ((HEIGHT / 2) as i32 + dy) as u32;
            let offset = ((y * WIDTH + x) * 4) as usize;
            block.push(luminance([pixels[offset], pixels[offset + 1], pixels[offset + 2]]));
        }
    }
    let (darkest, brightest) =
        block.iter().fold((f32::MAX, f32::MIN), |(low, high), value| (low.min(*value), high.max(*value)));
    assert!(luminance(center) > 10.0, "the checker averages to gray, not black: {center:?}");
    assert!(brightest - darkest < 6.0, "no texel shimmer across the quad: {darkest} to {brightest}");
}

#[test]
fn normal_maps_tilt_shading_toward_their_direction() {
    let Some(gpu) = gpu() else {
        return;
    };
    // A uniform map tilting the surface toward +U (+X) at about 45 degrees.
    let tilted = TextureAsset::from_rgba8(1, 1, vec![218, 128, 218, 255]).unwrap();
    let textures = HashMap::from([("tilted.png", tilted)]);
    let flat_material = material(SurfaceMaps::default());
    let mapped_material = material(SurfaceMaps {
        normal: Some("tilted.png".into()),
        ..Default::default()
    });
    let camera = top_down();
    // Dim enough that the tilted surface stays below display white, so the comparison measures shading, not clipping.
    let lights = [PointLight {
        position: Vec3::new(6.0, 1.0, 0.0),
        color: LinearColor::rgb(8.0, 8.0, 8.0),
        range: 20.0,
        casts_shadow: false,
    }];
    let inputs = FrameInputs {
        ambient: Some(0.0),
        lights: &lights,
        ..FrameInputs::default()
    };
    let mut brightness = Vec::new();
    for (name, material) in [("material-normal-flat", flat_material), ("material-normal-tilted", mapped_material)] {
        let mut scene = RenderScene::new();
        scene.insert(MeshInstance::new(asset(&quad(0.0, material), &textures)));
        let mut renderer = Renderer::new(&gpu, CAPTURE_FORMAT, RendererOptions::default());
        let pixels = render(&gpu, &mut renderer, &scene, &camera, &inputs, name);
        brightness.push(luminance(pixel_at(&pixels, &camera, Vec3::ZERO)));
    }
    assert!(brightness[1] > brightness[0] * 1.5, "tilting toward the light should brighten: {brightness:?}");
}

#[test]
fn pbr_surfaces_flip_normals_only_on_back_faces() {
    let Some(gpu) = gpu() else {
        return;
    };
    // Seen from above and lit only from above. The layered model flips the authored normal on back faces alone, so a front
    // face whose smooth-shaded normal points away from the eye keeps it (and stays dark here), while a back face flips
    // its upward normal down.
    let upward = quad(0.0, material(SurfaceMaps::default()));
    let mut away = upward.clone();
    away.mesh.normals = Some(vec![Vec3::NEG_Y; 4]);
    let mut back_facing = upward.clone();
    back_facing.mesh.indices = vec![0, 1, 2, 0, 2, 3];
    let camera = top_down();
    let lights = [PointLight {
        position: Vec3::new(0.0, 3.0, 0.0),
        color: LinearColor::rgb(30.0, 30.0, 30.0),
        range: 20.0,
        casts_shadow: false,
    }];
    let inputs = FrameInputs {
        ambient: Some(0.0),
        lights: &lights,
        ..FrameInputs::default()
    };
    let mut brightness = Vec::new();
    for (name, mesh) in [("facing-front", upward), ("facing-away", away), ("facing-back", back_facing)] {
        let mut scene = RenderScene::new();
        scene.insert(MeshInstance::new(asset(&mesh, &HashMap::new())));
        let mut renderer = Renderer::new(&gpu, CAPTURE_FORMAT, RendererOptions::default());
        let pixels = render(&gpu, &mut renderer, &scene, &camera, &inputs, &format!("material-{name}"));
        brightness.push(luminance(pixel_at(&pixels, &camera, Vec3::ZERO)));
    }
    assert!(brightness[1] * 3.0 < brightness[0], "front faces keep normals that point away: {brightness:?}");
    assert!(brightness[2] * 3.0 < brightness[0], "back faces flip their normals: {brightness:?}");
}

#[test]
fn image_lighting_lights_surfaces_by_orientation() {
    let Some(gpu) = gpu() else {
        return;
    };
    // Bright sky above the horizon, black ground below, so lighting must follow orientation.
    let (width, height) = (64_u32, 32_u32);
    let mut data = vec![0.0_f32; (width * height * 4) as usize];
    for row in 0..height {
        for column in 0..width {
            let offset = ((row * width + column) * 4) as usize;
            let value = if row < height / 2 { 2.0 } else { 0.0 };
            data[offset..offset + 4].copy_from_slice(&[value, value, value, 1.0]);
        }
    }
    let mut renderer = Renderer::new(&gpu, CAPTURE_FORMAT, RendererOptions::default());
    let pixels = EnvironmentPixels {
        width,
        height,
        data: EnvironmentData::Float(&data),
    };
    let map =
        renderer.prepare_environment_map(&pixels, &EnvironmentMapOptions::default()).expect("environment prepares");
    let bad = EnvironmentPixels {
        width,
        height,
        data: EnvironmentData::Float(&data[4..]),
    };
    assert!(renderer.prepare_environment_map(&bad, &EnvironmentMapOptions::default()).is_err());

    let mut scene = RenderScene::new();
    scene.insert(MeshInstance::new(asset(&sphere(material(SurfaceMaps::default())), &HashMap::new())));
    let camera = OrbitCamera {
        distance: 4.0,
        pitch: 0.0,
        yaw: 0.0,
        ..OrbitCamera::default()
    };
    let dark = FrameInputs {
        ambient: Some(0.0),
        ..FrameInputs::default()
    };
    let lit = FrameInputs {
        ambient: Some(0.0),
        image_lighting: Some(ImageLighting {
            map: &map,
            intensity: 1.0,
            rotation: 0.0,
        }),
        ..FrameInputs::default()
    };
    let unlit_pixels = render(&gpu, &mut renderer, &scene, &camera, &dark, "material-ibl-off");
    let lit_pixels = render(&gpu, &mut renderer, &scene, &camera, &lit, "material-ibl-on");

    // Sample sphere points whose normals point up, sideways at 45 degrees up and down, and down, facing the camera.
    let frame = camera.camera_frame(WIDTH as f32 / HEIGHT as f32);
    let toward_camera = (frame.eye - Vec3::ZERO).normalize();
    let side = toward_camera.cross(Vec3::Y).normalize();
    let point = |normal: Vec3| (normal + toward_camera * 0.6).normalize();
    let up = luminance(pixel_at(&lit_pixels, &camera, point(Vec3::Y)));
    let upper = luminance(pixel_at(&lit_pixels, &camera, point((side + Vec3::Y).normalize())));
    let lower = luminance(pixel_at(&lit_pixels, &camera, point((side - Vec3::Y).normalize())));
    let down = luminance(pixel_at(&lit_pixels, &camera, point(-Vec3::Y)));
    let without = luminance(pixel_at(&unlit_pixels, &camera, point(Vec3::Y)));
    assert!(without < 3.0, "no image lighting should leave the sphere black: {without}");
    assert!(up > 60.0 && up > down * 3.0, "sky above should light upward normals: up {up}, down {down}");
    assert!(upper > lower * 2.0, "oblique normals must sample the correct cube rows: upper {upper}, lower {lower}");
}

#[test]
fn masked_materials_cast_shadows_with_holes() {
    let Some(gpu) = gpu() else {
        return;
    };
    // Left half opaque, right half transparent: the masked right half must not shadow the floor.
    let alpha = TextureAsset::from_rgba8(2, 1, vec![255, 255, 255, 255, 255, 255, 255, 0]).unwrap();
    let textures = HashMap::from([("cutout.png", alpha)]);
    let cutout = Material {
        alpha_mode: AlphaMode::Mask,
        ..material(SurfaceMaps {
            base_color: Some("cutout.png".into()),
            ..Default::default()
        })
    };
    let mut scene = RenderScene::new();
    let floor = quad(0.0, material(SurfaceMaps::default()));
    scene.insert(MeshInstance::new(asset(&floor, &textures)).with_transform(Transform::new(
        Vec3::ZERO,
        Vec3::ZERO,
        Vec3::splat(4.0),
    )));
    scene.insert(MeshInstance::new(asset(&quad(1.0, cutout), &textures)));
    let sun = DirectionalLight {
        // The light is high toward -Z, so the cutout's shadow falls 0.75 units toward +Z, beyond what it occludes.
        direction: Vec3::new(0.0, 0.8, -0.6),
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
    let camera = OrbitCamera {
        distance: 7.0,
        pitch: 1.2,
        yaw: 0.0,
        ..OrbitCamera::default()
    };
    let options = RendererOptions {
        atmosphere: false,
        ..RendererOptions::default()
    };
    let mut renderer = Renderer::new(&gpu, CAPTURE_FORMAT, options);
    let inputs = FrameInputs {
        environment: Some(&environment),
        ambient: Some(0.05),
        ..FrameInputs::default()
    };
    let pixels = render(&gpu, &mut renderer, &scene, &camera, &inputs, "material-masked-shadow");
    // In the shadow's visible strip, floor under the transparent half matches open floor; under the opaque half it is dark.
    let under_hole = luminance(pixel_at(&pixels, &camera, Vec3::new(0.5, 0.0, 1.6)));
    let open_floor = luminance(pixel_at(&pixels, &camera, Vec3::new(3.0, 0.0, 1.6)));
    let under_opaque = luminance(pixel_at(&pixels, &camera, Vec3::new(-0.5, 0.0, 1.6)));
    assert!(under_hole > open_floor * 0.8, "the hole should not cast a shadow: {under_hole} vs {open_floor}");
    assert!(under_opaque < open_floor * 0.5, "the opaque half should shadow the floor: {under_opaque} vs {open_floor}");
}

/// A studio preview lights PBR surfaces with an environment's primary light over a plain background: the sky can be
/// turned off at runtime, and shadow settings (quality, distance, or off) change between frames on one renderer.
#[test]
fn sky_and_shadow_settings_change_between_frames() {
    let Some(gpu) = gpu() else {
        return;
    };
    let mut scene = RenderScene::new();
    scene.insert(
        MeshInstance::new(asset(&quad(0.0, material(SurfaceMaps::default())), &HashMap::new()))
            .with_transform(Transform::new(Vec3::ZERO, Vec3::ZERO, Vec3::splat(4.0))),
    );
    scene.insert(MeshInstance::new(asset(&quad(1.0, material(SurfaceMaps::default())), &HashMap::new())));
    let sun = DirectionalLight {
        direction: Vec3::new(0.0, 0.8, -0.6),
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
    // Looking almost straight down keeps the sky out of the floor samples but in the corners when it draws.
    let camera = OrbitCamera {
        distance: 9.0,
        pitch: 0.35,
        yaw: 0.0,
        ..OrbitCamera::default()
    };
    let mut renderer = Renderer::new(&gpu, CAPTURE_FORMAT, RendererOptions::default());
    let background = LinearColor::new(0.04, 0.05, 0.065, 1.0);
    let inputs = FrameInputs {
        environment: Some(&environment),
        ambient: Some(0.05),
        clear_color: background,
        ..FrameInputs::default()
    };
    let with_sky = render(&gpu, &mut renderer, &scene, &camera, &inputs, "material-studio-sky");
    renderer.set_atmosphere(false);
    assert!(!renderer.atmosphere());
    let without_sky = render(&gpu, &mut renderer, &scene, &camera, &inputs, "material-studio-plain");
    let corner = |pixels: &[u8]| [pixels[0], pixels[1], pixels[2]];
    assert_ne!(corner(&with_sky), corner(&without_sky), "the sky fills the corner while it draws");
    let plain = corner(&without_sky);
    assert!(plain.iter().all(|channel| *channel < 90), "the plain background stays dark: {plain:?}");

    let shadowed = luminance(pixel_at(&without_sky, &camera, Vec3::new(0.0, 0.0, 1.6)));
    assert!(renderer.diagnostics().shadows_active);
    let options = renderer.shadow_options().expect("default shadows");
    renderer.set_shadow_options(Some(joy_renderer::ShadowOptions {
        quality: joy_renderer::ShadowQuality::Cinematic,
        shadow_distance: 30.0,
        ..options
    }));
    let cinematic = render(&gpu, &mut renderer, &scene, &camera, &inputs, "material-studio-cinematic");
    assert!(renderer.diagnostics().shadows_active, "reallocated maps keep casting");
    assert_eq!(renderer.diagnostics().shadow_views, 4, "cinematic quality renders four cascades");
    let cinematic_shadow = luminance(pixel_at(&cinematic, &camera, Vec3::new(0.0, 0.0, 1.6)));
    renderer.set_shadow_options(None);
    let unshadowed = render(&gpu, &mut renderer, &scene, &camera, &inputs, "material-studio-unshadowed");
    assert!(!renderer.diagnostics().shadows_active);
    let open = luminance(pixel_at(&unshadowed, &camera, Vec3::new(0.0, 0.0, 1.6)));
    assert!(shadowed < open * 0.5 && cinematic_shadow < open * 0.5, "{shadowed} / {cinematic_shadow} vs {open}");
}
