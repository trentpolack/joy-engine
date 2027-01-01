// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! A PNG codec for heightmaps and texture maps: 8- and 16-bit grayscale, grayscale with alpha, RGB and RGBA (and 8-bit
//! palette on read). Image libraries tend to decode to 8 bits per channel, which flattens a 16-bit heightmap into
//! terraces, so imports and exports go through this instead.

use std::io::Cursor;

const SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

/// An image's samples, row-major with channels interleaved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PngData {
    /// 8 bits per sample.
    Bits8(Vec<u8>),
    /// 16 bits per sample.
    Bits16(Vec<u16>),
}

impl PngData {
    /// The number of samples (pixels times channels).
    pub fn len(&self) -> usize {
        match self {
            PngData::Bits8(samples) => samples.len(),
            PngData::Bits16(samples) => samples.len(),
        }
    }

    /// Whether there are no samples.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Sample `i` as a number (0…255 or 0…65535).
    pub fn sample(&self, i: usize) -> u16 {
        match self {
            PngData::Bits8(samples) => u16::from(samples[i]),
            PngData::Bits16(samples) => samples[i],
        }
    }
}

/// A decoded or to-be-encoded image: 1 (gray), 2 (gray and alpha), 3 (RGB) or 4 (RGBA) channels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PngImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Samples per pixel: 1 gray, 2 gray and alpha, 3 RGB, or 4 RGBA.
    pub channels: u8,
    /// The samples, row by row from the top, with channels interleaved.
    pub data: PngData,
}

impl PngImage {
    /// 8 or 16.
    pub fn bit_depth(&self) -> u8 {
        match self.data {
            PngData::Bits8(_) => 8,
            PngData::Bits16(_) => 16,
        }
    }
}

/// Why a PNG couldn't be read or written.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PngError {
    /// The bytes aren't a PNG.
    #[error("Not a PNG file.")]
    NotPng,
    /// The image has fewer than 8 bits per sample.
    #[error("{0}-bit PNGs are not supported; use 8 or 16 bits per channel.")]
    UnsupportedBitDepth(u8),
    /// A palette image without its palette.
    #[error("Palette PNG without a palette.")]
    MissingPalette,
    /// A channel count PNG has no color type for.
    #[error("A PNG image has 1 to 4 channels, not {0}.")]
    Channels(u8),
    #[error("The image needs {expected} samples but has {actual}.")]
    /// The number of samples doesn't match the image's size.
    SampleCount {
        /// Width times height times channels.
        expected: usize,
        /// The samples the image holds.
        actual: usize,
    },
    /// The `png` crate's message for anything else (truncated or corrupt data).
    #[error("{0}")]
    Codec(String),
}

/// Encodes an image as PNG with Paeth filtering on every row (best for smooth heightmaps).
pub fn encode_png(image: &PngImage) -> Result<Vec<u8>, PngError> {
    let color = match image.channels {
        1 => png::ColorType::Grayscale,
        2 => png::ColorType::GrayscaleAlpha,
        3 => png::ColorType::Rgb,
        4 => png::ColorType::Rgba,
        channels => return Err(PngError::Channels(channels)),
    };
    let expected = image.width as usize * image.height as usize * usize::from(image.channels);
    if image.data.len() != expected {
        return Err(PngError::SampleCount {
            expected,
            actual: image.data.len(),
        });
    }

    // Samples big-endian, as PNG stores them.
    let (depth, bytes) = match &image.data {
        PngData::Bits8(samples) => (png::BitDepth::Eight, samples.clone()),
        PngData::Bits16(samples) => {
            (png::BitDepth::Sixteen, samples.iter().flat_map(|sample| sample.to_be_bytes()).collect())
        }
    };
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, image.width, image.height);
    encoder.set_color(color);
    encoder.set_depth(depth);
    encoder.set_filter(png::Filter::Paeth);
    let mut writer = encoder.write_header().map_err(codec)?;
    writer.write_image_data(&bytes).map_err(codec)?;
    writer.finish().map_err(codec)?;
    Ok(out)
}

/// Decodes a PNG. Palette images expand to RGB; 1-, 2- and 4-bit images are refused. Interlaced images decode too.
pub fn decode_png(bytes: &[u8]) -> Result<PngImage, PngError> {
    if bytes.len() < SIGNATURE.len() || bytes[..SIGNATURE.len()] != SIGNATURE {
        return Err(PngError::NotPng);
    }
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder.read_info().map_err(codec)?;
    let info = reader.info();
    let (width, height, color, depth) = (info.width, info.height, info.color_type, info.bit_depth);
    let palette = info.palette.as_ref().map(|palette| palette.to_vec());
    if !matches!(depth, png::BitDepth::Eight | png::BitDepth::Sixteen) {
        return Err(PngError::UnsupportedBitDepth(depth as u8));
    }

    let size = reader.output_buffer_size().ok_or_else(|| PngError::Codec("The image is too large.".into()))?;
    let mut raw = vec![0; size];
    let frame = reader.next_frame(&mut raw).map_err(codec)?;
    raw.truncate(frame.buffer_size());

    let pixels = width as usize * height as usize;
    if color == png::ColorType::Indexed {
        let palette = palette.ok_or(PngError::MissingPalette)?;
        let mut data = vec![0; pixels * 3];
        for (i, &index) in raw.iter().take(pixels).enumerate() {
            // An index past the palette reads black.
            if let Some(rgb) = palette.get(usize::from(index) * 3..usize::from(index) * 3 + 3) {
                data[i * 3..i * 3 + 3].copy_from_slice(rgb);
            }
        }
        return Ok(PngImage {
            width,
            height,
            channels: 3,
            data: PngData::Bits8(data),
        });
    }

    let channels = color.samples() as u8;
    let data = match depth {
        png::BitDepth::Sixteen => {
            PngData::Bits16(raw.as_chunks::<2>().0.iter().map(|pair| u16::from_be_bytes([pair[0], pair[1]])).collect())
        }
        _ => PngData::Bits8(raw),
    };
    Ok(PngImage {
        width,
        height,
        channels,
        data,
    })
}

/// One 0…1 value per pixel: luminance (Rec. 709 weights) for color images, the first channel otherwise.
pub fn png_to_gray(image: &PngImage) -> Vec<f32> {
    let pixels = image.width as usize * image.height as usize;
    let scale = if image.bit_depth() == 16 { 1.0 / 65535.0 } else { 1.0 / 255.0 };
    let channels = usize::from(image.channels);
    let sample = |i: usize| f64::from(image.data.sample(i));
    (0..pixels)
        .map(|i| {
            let base = i * channels;
            let value = if channels >= 3 {
                ((0.2126 * sample(base)) + (0.7152 * sample(base + 1)) + (0.0722 * sample(base + 2))) * scale
            } else {
                sample(base) * scale
            };
            value as f32
        })
        .collect()
}

fn codec(error: impl std::fmt::Display) -> PngError {
    PngError::Codec(error.to_string())
}
