// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! A material's maps on the CPU, their image encodings, and the engine material they make.

use crate::export::engine_material::{
    AlphaMode,
    EngineMaterial,
    EngineMaterialTextures,
    EngineTextureSlot,
    data_url_byte_length,
    engine_limits,
    engine_material_name,
};
use joy_engine::math::deterministic;
use joy_engine::node_graph::io::{
    PngData,
    PngImage,
    bytes_to_base64,
    encode_png,
};
use joy_engine::node_graph::js;

/// A map on the CPU: 8-bit RGBA, row-major, row 0 at the top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapPixels {
    pub size: u32,
    pub rgba: Vec<u8>,
}

/// How engine maps are encoded. PNG is lossless; WebP is smaller, which matters because the engine embeds at most 4 MB
/// per map. Auto uses PNG and falls back to WebP for maps that wouldn't fit.
///
/// WebP is lossless: the `image` crate's encoder is the only WebP encoder in pure Rust and it writes no lossy WebP, so
/// WebP maps are exact but much bigger than a lossy encoder's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImageEncoding {
    #[default]
    Auto,
    Png,
    Webp,
}

impl ImageEncoding {
    pub const ALL: [ImageEncoding; 3] = [ImageEncoding::Auto, ImageEncoding::Png, ImageEncoding::Webp];

    pub fn id(self) -> &'static str {
        match self {
            ImageEncoding::Auto => "auto",
            ImageEncoding::Png => "png",
            ImageEncoding::Webp => "webp",
        }
    }

    pub fn from_id(id: &str) -> Option<ImageEncoding> {
        ImageEncoding::ALL.into_iter().find(|encoding| encoding.id() == id)
    }
}

/// An encoded image file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedImage {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

pub const PNG_MIME: &str = "image/png";
pub const WEBP_MIME: &str = "image/webp";

/// Which channels of a map an encoding keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapLayout {
    Rgba,
    Rgb,
    Red,
    Green,
    Blue,
}

impl MapLayout {
    fn channel(self) -> usize {
        match self {
            MapLayout::Green => 1,
            MapLayout::Blue => 2,
            _ => 0,
        }
    }
}

fn png(size: u32, channels: u8, data: PngData) -> Vec<u8> {
    encode_png(&PngImage {
        width: size,
        height: size,
        channels,
        data,
    })
    .expect("map sizes and layouts are valid PNGs")
}

/// Encode a map as PNG keeping only the channels `layout` names: one gray channel for single-channel maps (the engine
/// reads their red channel), RGB or RGBA for color.
pub fn encode_map_png(map: &MapPixels, layout: MapLayout) -> Vec<u8> {
    match layout {
        MapLayout::Rgba => png(map.size, 4, PngData::Bits8(map.rgba.clone())),
        MapLayout::Rgb => {
            let rgb = map.rgba.as_chunks::<4>().0.iter().flat_map(|texel| [texel[0], texel[1], texel[2]]).collect();
            png(map.size, 3, PngData::Bits8(rgb))
        }
        _ => {
            let channel = layout.channel();
            let gray = map.rgba.as_chunks::<4>().0.iter().map(|texel| texel[channel]).collect();
            png(map.size, 1, PngData::Bits8(gray))
        }
    }
}

/// Encode a 0…1 height as a 16-bit grayscale PNG (no terracing).
pub fn encode_height_png(size: u32, heights: &[f32]) -> Vec<u8> {
    let data = heights.iter().map(|height| (f64::from(*height).clamp(0.0, 1.0) * 65535.0).round() as u16).collect();
    png(size, 1, PngData::Bits16(data))
}

/// Encode a map as lossless WebP: RGB (gray repeated for single-channel layouts) or RGBA.
pub fn encode_map_webp(map: &MapPixels, layout: MapLayout) -> Result<Vec<u8>, String> {
    let single = (!matches!(layout, MapLayout::Rgba | MapLayout::Rgb)).then(|| layout.channel());
    let channels = if layout == MapLayout::Rgba { 4 } else { 3 };
    let mut pixels = Vec::with_capacity(map.rgba.len() / 4 * channels);
    for texel in map.rgba.as_chunks::<4>().0 {
        match single {
            Some(channel) => pixels.extend_from_slice(&[texel[channel]; 3]),
            None => pixels.extend_from_slice(&texel[..3]),
        }
        if channels == 4 {
            pixels.push(texel[3]);
        }
    }
    let color = if channels == 4 { image::ExtendedColorType::Rgba8 } else { image::ExtendedColorType::Rgb8 };
    let mut bytes = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut bytes)
        .encode(&pixels, map.size, map.size, color)
        .map_err(|error| format!("Couldn't encode WebP: {error}"))?;
    Ok(bytes)
}

/// Encode a map for embedding in an engine material, honoring the encoding choice and the per-map limit: under Auto,
/// maps at or under `limit_bytes` stay PNG, and bigger ones take whichever of PNG and WebP is smaller (lossless WebP
/// isn't always: on detailed normal maps the `image` crate's encoder comes out bigger than PNG).
pub fn encode_engine_map(
    map: &MapPixels,
    layout: MapLayout,
    encoding: ImageEncoding,
    limit_bytes: usize,
) -> Result<EncodedImage, String> {
    if encoding == ImageEncoding::Webp {
        return Ok(EncodedImage {
            mime: WEBP_MIME,
            bytes: encode_map_webp(map, layout)?,
        });
    }
    let png = encode_map_png(map, layout);
    if encoding == ImageEncoding::Png || png.len() <= limit_bytes {
        return Ok(EncodedImage {
            mime: PNG_MIME,
            bytes: png,
        });
    }
    let webp = encode_map_webp(map, layout)?;
    Ok(if webp.len() < png.len() {
        EncodedImage {
            mime: WEBP_MIME,
            bytes: webp,
        }
    } else {
        EncodedImage {
            mime: PNG_MIME,
            bytes: png,
        }
    })
}

/// A data URL for an encoded image.
pub fn data_url(image: &EncodedImage) -> String {
    format!("data:{};base64,{}", image.mime, bytes_to_base64(&image.bytes))
}

/// Whether every texel of a map holds the same value in the given channels, and that value (0…1) when it does.
pub fn uniform_value(map: &MapPixels, channels: &[usize]) -> Option<Vec<f64>> {
    let first: Vec<u8> = channels.iter().map(|channel| map.rgba[*channel]).collect();
    for texel in map.rgba.as_chunks::<4>().0.iter().skip(1) {
        if channels.iter().zip(&first).any(|(channel, value)| texel[*channel] != *value) {
            return None;
        }
    }
    Some(first.iter().map(|value| f64::from(*value) / 255.0).collect())
}

/// The four maps an engine material embeds: base color (sRGB, alpha is opacity), a tangent-space normal map (OpenGL:
/// green up), ORM (occlusion, roughness and metallic in red, green and blue, linear) and emission (sRGB). All the same
/// size.
#[derive(Clone, Copy, Debug)]
pub struct EngineMaps<'a> {
    pub base_color: &'a MapPixels,
    pub normal: &'a MapPixels,
    pub orm: &'a MapPixels,
    pub emissive: &'a MapPixels,
}

/// One map's place in the engine's texture budget.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BudgetLine {
    pub slot: EngineTextureSlot,
    pub bytes: usize,
    pub mime: &'static str,
}

/// An engine material and what its maps cost.
pub struct EngineBuild {
    pub material: EngineMaterial,
    pub budget: Vec<BudgetLine>,
    pub notes: Vec<String>,
}

/// The engine material for a material's maps, named for the engine from `name`. Channels that are the same everywhere
/// become factors instead of textures (a plain metallic of 0 costs nothing), which keeps documents inside the engine's
/// 32 MB budget.
pub fn build_engine_material(
    name: &str,
    maps: &EngineMaps,
    alpha_mode: AlphaMode,
    alpha_cutoff: f64,
    encoding: ImageEncoding,
) -> Result<EngineBuild, String> {
    let mut material = EngineMaterial {
        name: engine_material_name(name),
        base_color: vec![1.0, 1.0, 1.0, 1.0],
        metallic: 1.0,
        roughness: 1.0,
        emissive: vec![1.0, 1.0, 1.0],
        alpha_mode,
        alpha_cutoff,
        textures: EngineMaterialTextures::default(),
    };
    let mut budget = Vec::new();
    let mut notes = Vec::new();
    let mut embed = |material: &mut EngineMaterial, slot, map: &MapPixels, layout| -> Result<(), String> {
        let image = encode_engine_map(map, layout, encoding, engine_limits::TEXTURE_BYTES)?;
        let source = data_url(&image);
        budget.push(BudgetLine {
            slot,
            bytes: data_url_byte_length(&source),
            mime: image.mime,
        });
        material.textures.set(slot, Some(source));
        Ok(())
    };

    // Base color and opacity.
    if let Some(base) = uniform_value(maps.base_color, &[0, 1, 2, 3]) {
        material.base_color = vec![srgb_to_linear(base[0]), srgb_to_linear(base[1]), srgb_to_linear(base[2]), base[3]];
    } else {
        let opaque = uniform_value(maps.base_color, &[3]).is_some_and(|value| value[0] == 1.0);
        let layout = if opaque { MapLayout::Rgb } else { MapLayout::Rgba };
        embed(&mut material, EngineTextureSlot::BaseColor, maps.base_color, layout)?;
    }

    // A flat normal map is the same as none.
    let normal = uniform_value(maps.normal, &[0, 1, 2]);
    if normal.is_none_or(|normal| (normal[0] - 0.5).abs() > 0.01 || (normal[1] - 0.5).abs() > 0.01) {
        embed(&mut material, EngineTextureSlot::Normal, maps.normal, MapLayout::Rgb)?;
    }

    // Scalars: the engine reads each map's red channel.
    match uniform_value(maps.orm, &[1]) {
        Some(roughness) => material.roughness = roughness[0],
        None => embed(&mut material, EngineTextureSlot::Roughness, maps.orm, MapLayout::Green)?,
    }
    match uniform_value(maps.orm, &[2]) {
        Some(metallic) => material.metallic = metallic[0],
        None => embed(&mut material, EngineTextureSlot::Metallic, maps.orm, MapLayout::Blue)?,
    }
    if uniform_value(maps.orm, &[0]).is_none_or(|occlusion| occlusion[0] < 1.0) {
        embed(&mut material, EngineTextureSlot::Ao, maps.orm, MapLayout::Red)?;
    }

    // Emission: none, one color, or a map.
    match uniform_value(maps.emissive, &[0, 1, 2]) {
        Some(emissive) => material.emissive = emissive.into_iter().map(srgb_to_linear).collect(),
        None => embed(&mut material, EngineTextureSlot::Emissive, maps.emissive, MapLayout::Rgb)?,
    }

    // Maps Auto switched to WebP and that fit now (one that's still too big is reported as a problem instead).
    let webp: Vec<&str> = budget
        .iter()
        .filter(|line| line.mime == WEBP_MIME && line.bytes <= engine_limits::TEXTURE_BYTES)
        .map(|line| line.slot.id())
        .collect();
    if !webp.is_empty() && encoding == ImageEncoding::Auto {
        notes.push(format!("Encoded {} as WebP to fit the engine's 4 MB per map.", webp.join(", ")));
    }
    Ok(EngineBuild {
        material,
        budget,
        notes,
    })
}

/// An sRGB value (0…1) in linear light, to four decimals.
fn srgb_to_linear(value: f64) -> f64 {
    let linear = if value <= 0.04045 { value / 12.92 } else { deterministic::powf((value + 0.055) / 1.055, 2.4) };
    js::round(linear * 10000.0) / 10000.0
}

#[cfg(test)]
#[path = "maps.test.rs"]
mod tests;
