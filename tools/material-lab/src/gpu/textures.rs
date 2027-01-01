// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Fields (square textures nodes read and write), the pool they come from, and the values that travel along wires.

use joy_engine::compute::{
    Pool,
    Pooled,
    wgpu,
};

/// What a field's texels hold.
///
/// Gray: one f32 channel (heights, masks, roughness), `r32float`. Color: RGBA with sRGB-encoded RGB and straight alpha,
/// `rgba32float`.
///   Full float rather than half: color-typed filters (levels, blur, warp,
///   blend) also carry heights, and half floats would quantize a height to
///   about 1/2048, which shows up in normals at high relief.
/// Surface: a material's non-color channels in one texel, `rgba32float`:
///   height, roughness, metallic, ambient occlusion. Height keeps full f32
///   precision because normals and occlusion are derived from its slopes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FieldKind {
    Gray,
    Color,
    Surface,
}

impl FieldKind {
    pub fn format(self) -> wgpu::TextureFormat {
        match self {
            FieldKind::Gray => wgpu::TextureFormat::R32Float,
            FieldKind::Color | FieldKind::Surface => wgpu::TextureFormat::Rgba32Float,
        }
    }

    /// Bytes per texel, for pool accounting and readback.
    pub fn texel_bytes(self) -> u32 {
        match self {
            FieldKind::Gray => 4,
            FieldKind::Color | FieldKind::Surface => 16,
        }
    }

    pub fn channels(self) -> usize {
        match self {
            FieldKind::Gray => 1,
            FieldKind::Color | FieldKind::Surface => 4,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            FieldKind::Gray => "gray",
            FieldKind::Color => "color",
            FieldKind::Surface => "surface",
        }
    }
}

// Every pooled texture: kernels read and write it, previews and exports copy out of it.
const FIELD_USAGE: wgpu::TextureUsages = wgpu::TextureUsages::STORAGE_BINDING
    .union(wgpu::TextureUsages::TEXTURE_BINDING)
    .union(wgpu::TextureUsages::COPY_SRC)
    .union(wgpu::TextureUsages::COPY_DST);

/// Idle pooled textures beyond this many bytes are dropped after an evaluation.
const POOL_BUDGET_BYTES: u64 = 512 * 1024 * 1024;

/// A field's texture and the whole-texture view kernels bind.
struct FieldTexture {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

/// Idle field textures by kind and size.
#[derive(Default)]
pub struct FieldPool(Pool<(FieldKind, u32), FieldTexture>);

impl FieldPool {
    /// A field of `size`² texels (contents undefined).
    pub fn acquire(&self, device: &wgpu::Device, kind: FieldKind, size: u32) -> Field {
        let bytes = u64::from(size) * u64::from(size) * u64::from(kind.texel_bytes());
        let texture = self.0.acquire((kind, size), bytes, || {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(kind.id()),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: kind.format(),
                usage: FIELD_USAGE,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            FieldTexture {
                texture,
                view,
            }
        });
        Field {
            kind,
            size,
            texture,
        }
    }

    /// Drop idle textures beyond the budget.
    pub fn trim(&self) {
        self.0.trim(POOL_BUDGET_BYTES);
    }
}

/// A square texture of `size`² texels from the pool. Size 1 is a constant. Cloning shares the texture; it goes back to
/// the pool when the last handle drops.
#[derive(Clone)]
pub struct Field {
    kind: FieldKind,
    size: u32,
    texture: Pooled<(FieldKind, u32), FieldTexture>,
}

impl Field {
    pub fn kind(&self) -> FieldKind {
        self.kind
    }

    pub fn size(&self) -> u32 {
        self.size
    }

    pub fn texture(&self) -> &wgpu::Texture {
        &self.texture.texture
    }

    pub fn view(&self) -> &wgpu::TextureView {
        &self.texture.view
    }
}

impl std::fmt::Debug for Field {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Field({} {}²)", self.kind.id(), self.size)
    }
}

/// A whole PBR surface on one wire.
///
/// albedo: base color (sRGB) and opacity. surface: height 0…1, roughness, metallic and occlusion (1 = open). emissive:
/// emitted color (sRGB), alpha unused.
///
/// Channels that don't vary are 1×1 fields. Material kernels write all three (three storage textures, inside WebGPU's
/// guaranteed four).
#[derive(Clone, Debug)]
pub struct MaterialValue {
    pub albedo: Field,
    pub surface: Field,
    pub emissive: Field,
}

impl MaterialValue {
    /// The three fields, in the order layer kernels read them.
    pub fn fields(&self) -> [&Field; 3] {
        [&self.albedo, &self.surface, &self.emissive]
    }
}

/// Anything a node output holds.
#[derive(Clone, Debug)]
pub enum NodeValue {
    Field(Field),
    Material(MaterialValue),
}

impl NodeValue {
    pub fn as_field(&self) -> Option<&Field> {
        match self {
            NodeValue::Field(field) => Some(field),
            NodeValue::Material(_) => None,
        }
    }
}
