// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Baking a material to the maps joy-engine loads, and fields to textures for the 2D view.

use crate::constants::AlphaMode;
use crate::gpu::UniformWriter;
use crate::gpu::kernel::{
    KernelSpec,
    WriteFormat::*,
    kernel,
};
use crate::gpu::lab_gpu::LabGpu;
use crate::gpu::recorder::{
    Dispatch,
    Params,
    Recorder,
    WriteTarget,
};
use crate::gpu::textures::{
    Field,
    FieldKind,
    MaterialValue,
};
use crate::nodes::output::output_param;
use crate::shaders::{
    bake as source,
    lib,
    runtime,
};
use joy_engine::compute::wgpu;
use joy_engine::node_graph::{
    ParamValue,
    ParamValues,
};

pub static BAKE_COLOR: KernelSpec = kernel("bake color", source::BAKE_COLOR, "bakeColor", 2, &[Rgba8Unorm, Rgba8Unorm]);
pub static BAKE_HEIGHT: KernelSpec = kernel("bake height", source::SPLIT_HEIGHT, "splitHeight", 1, &[R32Float]);
pub static BAKE_SURFACE: KernelSpec =
    kernel("bake surface", source::BAKE_SURFACE, "bakeSurface", 2, &[Rgba8Unorm, Rgba8Unorm])
        .libraries(&[lib::SHADING]);
pub static DOWNSAMPLE: KernelSpec = kernel("downsample", source::DOWNSAMPLE, "downsample", 1, &[Rgba8Unorm]);
pub static DISPLAY_FIELD: KernelSpec =
    kernel("display field", runtime::DISPLAY_FIELD, "displayField", 1, &[Rgba8Unorm]);

pub static BAKE_KERNELS: [&KernelSpec; 5] = [&BAKE_COLOR, &BAKE_HEIGHT, &BAKE_SURFACE, &DOWNSAMPLE, &DISPLAY_FIELD];

/// The Material Output's settings that shape the bake.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BakeSettings {
    /// How much of the tile's width the 0…1 height range spans.
    pub relief: f64,
    pub normal_strength: f64,
    /// Cavity occlusion from the height: strength 0…1 and reach (fraction of tile).
    pub occlusion: f64,
    pub occlusion_radius: f64,
    pub alpha_mode: AlphaMode,
    pub alpha_cutoff: f64,
}

impl Default for BakeSettings {
    fn default() -> Self {
        BakeSettings {
            relief: 0.02,
            normal_strength: 1.0,
            occlusion: 0.8,
            occlusion_radius: 0.02,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
        }
    }
}

impl BakeSettings {
    /// Read the Material Output node's bake settings from its resolved params.
    pub fn from_params(params: &ParamValues) -> BakeSettings {
        let defaults = BakeSettings::default();
        let number = |key: &str, fallback: f64| match params.get(key) {
            Some(ParamValue::Number(value)) => *value,
            _ => fallback,
        };
        let alpha_mode = match params.get(output_param::ALPHA_MODE) {
            Some(ParamValue::String(mode)) => AlphaMode::from_name(mode),
            _ => AlphaMode::Opaque,
        };
        BakeSettings {
            relief: number(output_param::RELIEF, defaults.relief),
            normal_strength: number(output_param::NORMAL_STRENGTH, defaults.normal_strength),
            occlusion: number(output_param::OCCLUSION, defaults.occlusion),
            occlusion_radius: number(output_param::OCCLUSION_RADIUS, defaults.occlusion_radius),
            alpha_mode,
            alpha_cutoff: number(output_param::ALPHA_CUTOFF, defaults.alpha_cutoff),
        }
    }
}

// Horizon occlusion quality: directions × steps per texel.
const OCCLUSION_DIRECTIONS: u32 = 8;
const OCCLUSION_STEPS: u32 = 8;

/// A material baked to the maps joy-engine loads: 8-bit RGBA textures with full mip chains, plus the full-precision
/// height.
///
/// - `base_color`: sRGB color, alpha = opacity
/// - `normal`: tangent space, OpenGL (green up the image)
/// - `orm`: occlusion, roughness, metallic (the glTF packing)
/// - `emissive`: sRGB emitted color
/// - `height`: r32float, 0…1 (for 16-bit export and preview displacement)
#[derive(Clone, Debug)]
pub struct BakedMaps {
    pub size: u32,
    pub base_color: wgpu::Texture,
    pub normal: wgpu::Texture,
    pub orm: wgpu::Texture,
    pub emissive: wgpu::Texture,
    pub height: Field,
    pub settings: BakeSettings,
}

/// Mip levels of a full chain down to 1×1.
pub fn mip_levels(size: u32) -> u32 {
    size.max(1).ilog2() + 1
}

fn create_map(gpu: &LabGpu, size: u32, mip_levels: u32, label: &str) -> wgpu::Texture {
    gpu.device().create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: mip_levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

fn mip_view(texture: &wgpu::Texture, mip: u32) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor {
        base_mip_level: mip,
        mip_level_count: Some(1),
        ..Default::default()
    })
}

/// Fill mips 1… of an 8-bit texture from mip 0 (normals renormalized).
///
/// Each level is read from a copy of the one above it rather than from the texture itself. OpenGL has no texture views:
/// wgpu's GL backend binds a sampled view by clamping the whole texture's base and max level to it, and an image store
/// to a level outside that range is dropped, so reading mip N - 1 while writing mip N of the same texture left every
/// mip below the first empty there. The copies are small (a third of mip 0 in all).
fn record_mips(
    recorder: &mut Recorder,
    texture: &wgpu::Texture,
    size: u32,
    levels: u32,
    params: &wgpu::Buffer,
) -> Result<(), String> {
    for mip in 1..levels {
        let source_extent = (size >> (mip - 1)).max(1);
        let source = recorder.scratch_texture(
            texture.format(),
            source_extent,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            "mip source",
        );
        recorder.copy_texture_level(texture, mip - 1, &source, source_extent);

        let source_view = source.create_view(&wgpu::TextureViewDescriptor::default());
        let target = mip_view(texture, mip);
        let extent = (size >> mip).max(1);
        recorder.run(
            &DOWNSAMPLE,
            Dispatch::new(Params::Buffer(params)).read(&source_view).write(WriteTarget {
                view: &target,
                width: extent,
                height: extent,
            }),
        )?;
    }
    Ok(())
}

/// What a bake reads.
pub struct BakeOptions<'a> {
    pub gpu: &'a LabGpu,
    /// The frame and empty uniforms of the executor that made the material.
    pub frame_uniform: &'a wgpu::Buffer,
    pub empty_uniform: &'a wgpu::Buffer,
    pub material: &'a MaterialValue,
    pub detail_normal: Option<&'a Field>,
    pub settings: BakeSettings,
    /// Texels per side; the material's own size by default.
    pub size: Option<u32>,
}

/// Bake a material to engine maps. The material is only read.
pub fn bake_material(options: BakeOptions) -> Result<BakedMaps, String> {
    let BakeOptions {
        gpu,
        material,
        settings,
        ..
    } = options;
    let size = options
        .size
        .unwrap_or_else(|| material.albedo.size().max(material.surface.size()).max(material.emissive.size()).max(4));
    gpu.compile_all(&BAKE_KERNELS);
    let mut recorder = Recorder::new(gpu, options.frame_uniform, options.empty_uniform, size, "bake");

    // Keep a full-size copy of the height for export and displacement.
    let height = gpu.acquire_field(FieldKind::Gray, size);
    let levels = mip_levels(size);
    let maps = BakedMaps {
        size,
        base_color: create_map(gpu, size, levels, "baked base color"),
        normal: create_map(gpu, size, levels, "baked normal"),
        orm: create_map(gpu, size, levels, "baked orm"),
        emissive: create_map(gpu, size, levels, "baked emissive"),
        height,
        settings,
    };
    let top = |texture: &wgpu::Texture| mip_view(texture, 0);
    let (base_color, emissive, normal, orm) =
        (top(&maps.base_color), top(&maps.emissive), top(&maps.normal), top(&maps.orm));
    let target = |view| WriteTarget {
        view,
        width: size,
        height: size,
    };

    recorder.run(
        &BAKE_COLOR,
        Dispatch::plain()
            .reads([&material.albedo, &material.emissive])
            .write(target(&base_color))
            .write(target(&emissive)),
    )?;
    let detail = match options.detail_normal {
        Some(field) => field.clone(),
        None => recorder.scratch_constant(FieldKind::Color, &[0.5, 0.5, 1.0, 1.0]),
    };
    let surface_params = UniformWriter::new()
        .f32(settings.relief)
        .f32(settings.normal_strength)
        .f32(settings.occlusion)
        .f32(settings.occlusion_radius)
        .u32(u32::from(options.detail_normal.is_some()))
        .u32(OCCLUSION_DIRECTIONS)
        .u32(OCCLUSION_STEPS)
        .u32(0);
    recorder.run(
        &BAKE_SURFACE,
        Dispatch::new(surface_params).reads([&material.surface, &detail]).write(target(&normal)).write(target(&orm)),
    )?;
    recorder.run(&BAKE_HEIGHT, Dispatch::plain().reads([&material.surface]).write(&maps.height))?;

    // Mip chains.
    let normal_params = recorder.uniform(&UniformWriter::new().u32(1).u32(0).u32(0).u32(0));
    let plain_params = recorder.uniform(&UniformWriter::new().u32(0).u32(0).u32(0).u32(0));
    for (texture, params) in [
        (&maps.base_color, &plain_params),
        (&maps.normal, &normal_params),
        (&maps.orm, &plain_params),
        (&maps.emissive, &plain_params),
    ] {
        record_mips(&mut recorder, texture, size, levels, params)?;
    }
    recorder.submit();
    Ok(maps)
}

// Fields smaller than this (constants) are shown at this size, so the 2D view still has something to filter.
const MIN_DISPLAY_SIZE: u32 = 64;

/// A gray or color field as an 8-bit texture with mips for the 2D view.
pub fn display_field(
    gpu: &LabGpu,
    frame_uniform: &wgpu::Buffer,
    empty_uniform: &wgpu::Buffer,
    field: &Field,
) -> Result<wgpu::Texture, String> {
    let size = field.size().max(MIN_DISPLAY_SIZE);
    let levels = mip_levels(size);
    gpu.compile_all(&BAKE_KERNELS);
    let texture = create_map(gpu, size, levels, "display field");
    let mut recorder = Recorder::new(gpu, frame_uniform, empty_uniform, size, "display field");
    let top = mip_view(&texture, 0);
    let params = UniformWriter::new().u32(u32::from(field.kind() == FieldKind::Color)).u32(0).u32(0).u32(0);
    recorder.run(
        &DISPLAY_FIELD,
        Dispatch::new(params).reads([field]).write(WriteTarget {
            view: &top,
            width: size,
            height: size,
        }),
    )?;
    let plain = recorder.uniform(&UniformWriter::new().u32(0).u32(0).u32(0).u32(0));
    record_mips(&mut recorder, &texture, size, levels, &plain)?;
    recorder.submit();
    Ok(texture)
}
