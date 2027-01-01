// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Embedded image assets decoded onto the GPU.

use super::lab_gpu::LabGpu;
use joy_engine::compute::{
    f32_bytes,
    wgpu,
};
use joy_engine::node_graph::GraphAsset;
use joy_engine::node_graph::io::{
    PngImage,
    base64_to_bytes,
    decode_png,
};
use std::collections::{
    BTreeMap,
    HashMap,
};

const PNG_MIME: &str = "image/png";

/// Large enough for a 4096² scan; larger images are refused rather than silently downscaled.
pub const MAX_IMAGE_SIZE: u32 = 8192;

/// RGBA floats, row by row.
#[derive(Clone, Debug, PartialEq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<f32>,
}

/// Decode an embedded image asset to RGBA floats holding the file's values (sRGB color as stored, 0…1). PNGs keep their
/// full 16-bit precision, so imported heightmaps don't terrace; JPEG and WebP load at 8 bits.
pub fn decode_image(asset: &GraphAsset) -> Result<RgbaImage, String> {
    let bytes = base64_to_bytes(&asset.data).map_err(|error| format!("The image's data is damaged: {error}."))?;
    let image = if asset.mime == PNG_MIME {
        png_to_rgba(&decode_png(&bytes).map_err(|error| format!("The PNG couldn't be read: {error}."))?)
    } else {
        decode_other(&bytes, &asset.mime)?
    };
    if image.width > MAX_IMAGE_SIZE || image.height > MAX_IMAGE_SIZE {
        return Err(format!("Images can be at most {MAX_IMAGE_SIZE} pixels on a side."));
    }
    Ok(image)
}

/// Decode an embedded image asset into an `rgba32float` texture.
pub fn decode_image_asset(gpu: &LabGpu, asset: &GraphAsset) -> Result<wgpu::TextureView, String> {
    let image = decode_image(asset)?;
    let texture = gpu.device().create_texture(&wgpu::TextureDescriptor {
        label: Some(&format!("image {}", asset.name)),
        size: wgpu::Extent3d {
            width: image.width,
            height: image.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    gpu.queue().write_texture(
        texture.as_image_copy(),
        &f32_bytes(&image.rgba),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(image.width * 16),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width: image.width,
            height: image.height,
            depth_or_array_layers: 1,
        },
    );
    Ok(texture.create_view(&wgpu::TextureViewDescriptor::default()))
}

/// Expand any PNG layout to RGBA floats.
pub fn png_to_rgba(png: &PngImage) -> RgbaImage {
    let pixels = png.width as usize * png.height as usize;
    let scale = if png.bit_depth() == 16 { 1.0 / 65535.0 } else { 1.0 / 255.0 };
    let channels = usize::from(png.channels);
    let sample = |i: usize| (f64::from(png.data.sample(i)) * scale) as f32;
    let mut rgba = Vec::with_capacity(pixels * 4);
    for i in 0..pixels {
        let base = i * channels;
        if channels <= 2 {
            let gray = sample(base);
            let alpha = if channels == 2 { sample(base + 1) } else { 1.0 };
            rgba.extend_from_slice(&[gray, gray, gray, alpha]);
        } else {
            let alpha = if channels == 4 { sample(base + 3) } else { 1.0 };
            rgba.extend_from_slice(&[sample(base), sample(base + 1), sample(base + 2), alpha]);
        }
    }
    RgbaImage {
        width: png.width,
        height: png.height,
        rgba,
    }
}

fn decode_other(bytes: &[u8], mime: &str) -> Result<RgbaImage, String> {
    let format = match mime {
        "image/jpeg" => image::ImageFormat::Jpeg,
        "image/webp" => image::ImageFormat::WebP,
        "image/gif" => image::ImageFormat::Gif,
        _ => return Err(format!("Can't decode {mime} images here; use a PNG.")),
    };
    let decoded = image::load_from_memory_with_format(bytes, format)
        .map_err(|error| format!("The image couldn't be read: {error}."))?
        .into_rgba8();
    let (width, height) = decoded.dimensions();
    let rgba = decoded.into_raw().into_iter().map(|byte| f32::from(byte) / 255.0).collect();
    Ok(RgbaImage {
        width,
        height,
        rgba,
    })
}

/// Decoded image assets by id. Asset ids name their content, so a cached texture never goes stale; failed decodes
/// aren't cached.
#[derive(Debug, Default)]
pub struct ImageCache {
    textures: HashMap<String, wgpu::TextureView>,
}

impl ImageCache {
    /// The texture for `asset_id`, decoding it the first time; `None` when the document has no such asset.
    pub fn load(
        &mut self,
        gpu: &LabGpu,
        assets: &BTreeMap<String, GraphAsset>,
        asset_id: &str,
    ) -> Result<Option<wgpu::TextureView>, String> {
        let Some(asset) = assets.get(asset_id) else { return Ok(None) };
        if let Some(existing) = self.textures.get(asset_id) {
            return Ok(Some(existing.clone()));
        }
        let texture = decode_image_asset(gpu, asset)?;
        self.textures.insert(asset_id.to_owned(), texture.clone());
        Ok(Some(texture))
    }
}
