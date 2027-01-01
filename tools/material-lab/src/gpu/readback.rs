// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Copying fields and baked maps back to the CPU, for tests, exports, and the preview. Waits for the GPU; not for
//! per-frame use.

use joy_engine::compute::readback::{
    TextureRegion,
    floats,
    read_texture,
};
use joy_engine::compute::{
    GpuError,
    wgpu,
};

use super::lab_gpu::LabGpu;
use super::textures::Field;

/// A field's texels on the CPU: `size * size * channels` floats, row-major, row 0 at the top. Gray fields have one
/// channel, the others four.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldPixels {
    pub size: u32,
    pub channels: usize,
    pub data: Vec<f32>,
}

/// Copy a field back to the CPU.
pub fn read_field(gpu: &LabGpu, field: &Field) -> Result<FieldPixels, GpuError> {
    let (kind, size) = (field.kind(), field.size());
    let texel_bytes = kind.texel_bytes();
    let region = TextureRegion {
        texture: field.texture(),
        mip: 0,
        width: size,
        height: size,
        texel_bytes,
    };
    Ok(FieldPixels {
        size,
        channels: kind.channels(),
        data: floats(&read_texture(gpu, region)?),
    })
}

/// Read an 8-bit RGBA texture's mip level (a baked map) back, rows unpadded.
pub fn read_rgba8(
    gpu: &LabGpu,
    texture: &wgpu::Texture,
    mip: u32,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, GpuError> {
    read_texture(
        gpu,
        TextureRegion {
            texture,
            mip,
            width,
            height,
            texel_bytes: 4,
        },
    )
}
