// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use super::*;
use joy_engine::node_graph::io::decode_png;

fn map() -> MapPixels {
    let rgba = (0..16u8).flat_map(|i| [i * 10, 128, 255 - i, if i == 3 { 0 } else { 255 }]).collect();
    MapPixels {
        size: 4,
        rgba,
    }
}

#[test]
fn png_layouts_keep_their_channels() {
    let green = decode_png(&encode_map_png(&map(), MapLayout::Green)).unwrap();
    assert_eq!(green.channels, 1);
    assert_eq!(green.data.sample(5), 128);
    let rgba = decode_png(&encode_map_png(&map(), MapLayout::Rgba)).unwrap();
    assert_eq!(rgba.data.sample(3 * 4 + 3), 0);
    let height = decode_png(&encode_height_png(2, &[0.0, 0.5, 1.0, 2.0])).unwrap();
    assert_eq!(height.bit_depth(), 16);
    assert_eq!((0..4).map(|i| height.data.sample(i)).collect::<Vec<_>>(), vec![0, 32768, 65535, 65535]);
}

#[test]
fn webp_round_trips_exactly() {
    let bytes = encode_map_webp(&map(), MapLayout::Rgba).unwrap();
    let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::WebP).unwrap().into_rgba8();
    assert_eq!(decoded.into_raw(), map().rgba);
}

#[test]
fn auto_keeps_small_maps_png_and_big_ones_in_the_smaller_encoding() {
    let encode = |encoding, limit| encode_engine_map(&map(), MapLayout::Rgba, encoding, limit).unwrap();
    assert_eq!(encode(ImageEncoding::Auto, 4_000_000).mime, PNG_MIME);
    assert_eq!(encode(ImageEncoding::Webp, 4_000_000).mime, WEBP_MIME);
    assert_eq!(encode(ImageEncoding::Png, 1).mime, PNG_MIME);
    let png = encode_map_png(&map(), MapLayout::Rgba).len();
    let webp = encode_map_webp(&map(), MapLayout::Rgba).unwrap().len();
    let over = encode(ImageEncoding::Auto, 1);
    assert_eq!(over.bytes.len(), png.min(webp));
    assert_eq!(over.mime, if webp < png { WEBP_MIME } else { PNG_MIME });
}

#[test]
fn uniform_values() {
    assert_eq!(uniform_value(&map(), &[1]), Some(vec![128.0 / 255.0]));
    assert_eq!(uniform_value(&map(), &[0]), None);
}
