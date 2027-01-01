// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Copying GPU results back to the CPU, for tests, exports, thumbnails and the command lines. Waits for the GPU; not
//! for per-frame use.

use crate::GpuError;
use crate::device::ComputeDevice;

/// A mip level of a texture to copy back.
#[derive(Clone, Copy, Debug)]
pub struct TextureRegion<'a> {
    /// The texture to read; it needs `COPY_SRC` usage.
    pub texture: &'a wgpu::Texture,
    /// The mip level to read.
    pub mip: u32,
    /// Width of that level in texels.
    pub width: u32,
    /// Height of that level in texels.
    pub height: u32,
    /// Bytes in one texel.
    pub texel_bytes: u32,
}

/// Copy the first `byte_length` bytes of a buffer back.
pub fn read_buffer(device: &ComputeDevice, buffer: &wgpu::Buffer, byte_length: u64) -> Result<Vec<u8>, GpuError> {
    let staging = staging_buffer(device, byte_length);
    let mut encoder = readback_encoder(device);
    encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, byte_length);
    device.queue().submit([encoder.finish()]);
    map_buffer(device, &staging)
}

/// Copy several texture regions back in one submission, rows unpadded.
pub fn read_textures(device: &ComputeDevice, regions: &[TextureRegion<'_>]) -> Result<Vec<Vec<u8>>, GpuError> {
    // Each region's rows start on 256-byte boundaries, and so does each region.
    let mut offsets = Vec::with_capacity(regions.len());
    let mut total = 0;
    for region in regions {
        let bytes_per_row = padded_row(region.width * region.texel_bytes);
        offsets.push((total, bytes_per_row));
        total += u64::from(bytes_per_row) * u64::from(region.height);
    }
    let staging = staging_buffer(device, total);
    let mut encoder = readback_encoder(device);
    for (region, &(offset, bytes_per_row)) in regions.iter().zip(&offsets) {
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: region.texture,
                mip_level: region.mip,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: region.width,
                height: region.height,
                depth_or_array_layers: 1,
            },
        );
    }
    device.queue().submit([encoder.finish()]);
    let padded = map_buffer(device, &staging)?;
    Ok(regions
        .iter()
        .zip(&offsets)
        .map(|(region, &(offset, bytes_per_row))| {
            let row = (region.width * region.texel_bytes) as usize;
            let rows = padded[offset as usize..].chunks(bytes_per_row as usize).take(region.height as usize);
            rows.flat_map(|padded_row| &padded_row[..row]).copied().collect()
        })
        .collect())
}

/// Copy one mip level of a texture back, rows unpadded.
pub fn read_texture(device: &ComputeDevice, region: TextureRegion<'_>) -> Result<Vec<u8>, GpuError> {
    Ok(read_textures(device, &[region])?.remove(0))
}

/// Little-endian bytes as 32-bit words.
pub fn words(bytes: &[u8]) -> Vec<u32> {
    bytes.as_chunks::<4>().0.iter().map(|word| u32::from_le_bytes([word[0], word[1], word[2], word[3]])).collect()
}

/// Little-endian bytes as floats.
pub fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes.as_chunks::<4>().0.iter().map(|word| f32::from_le_bytes([word[0], word[1], word[2], word[3]])).collect()
}

/// Rows of a texture copy must start on 256-byte boundaries.
fn padded_row(bytes: u32) -> u32 {
    bytes.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
}

/// A buffer the GPU copies into and the CPU maps.
fn staging_buffer(device: &ComputeDevice, byte_length: u64) -> wgpu::Buffer {
    device.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: byte_length.max(wgpu::COPY_BUFFER_ALIGNMENT),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn readback_encoder(device: &ComputeDevice) -> wgpu::CommandEncoder {
    device.device().create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("readback"),
    })
}

/// Map a staging buffer (after its copy was submitted) and return its bytes.
fn map_buffer(device: &ComputeDevice, staging: &wgpu::Buffer) -> Result<Vec<u8>, GpuError> {
    let (sender, receiver) = std::sync::mpsc::channel();
    staging.map_async(wgpu::MapMode::Read, .., move |result| {
        let _ = sender.send(result);
    });
    device.wait()?;
    receiver
        .recv()
        .map_err(|_| GpuError::Readback("the GPU didn't finish".into()))?
        .map_err(|error| GpuError::Readback(error.to_string()))?;
    let bytes = staging.get_mapped_range(..).map_err(|error| GpuError::Readback(error.to_string()))?.to_vec();
    staging.unmap();
    Ok(bytes)
}
