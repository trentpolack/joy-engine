// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! PNG, ZIP, CRC-32 and base64 against the retired TypeScript version: ZIP archives byte for byte, PNGs by the pixels
//! they hold (the TypeScript's PNGs decode here to the same samples and the same grayscale). The goldens are the frozen
//! `tests/fixtures/io.json` it wrote.

use crate::support::fixture;
use joy_node_graph::io::*;
use serde_json::Value;

fn bytes(value: &Value) -> Vec<u8> {
    value.as_array().unwrap().iter().map(|byte| byte.as_u64().unwrap() as u8).collect()
}

fn image_from(case: &Value) -> PngImage {
    let samples = case["data"].as_array().unwrap().iter().map(|sample| sample.as_u64().unwrap());
    let data = match case["bitDepth"].as_u64().unwrap() {
        16 => PngData::Bits16(samples.map(|sample| sample as u16).collect()),
        _ => PngData::Bits8(samples.map(|sample| sample as u8).collect()),
    };
    PngImage {
        width: case["width"].as_u64().unwrap() as u32,
        height: case["height"].as_u64().unwrap() as u32,
        channels: case["channels"].as_u64().unwrap() as u8,
        data,
    }
}

#[test]
fn crc32_and_base64_match_the_typescript() {
    let data = fixture("io.json");
    for case in data["crc32"].as_array().unwrap() {
        assert_eq!(u64::from(crc32(case[0].as_str().unwrap().as_bytes())), case[1].as_u64().unwrap());
    }
    for case in data["base64"].as_array().unwrap() {
        let raw = bytes(&case[0]);
        assert_eq!(bytes_to_base64(&raw), case[1].as_str().unwrap());
        assert_eq!(base64_to_bytes(case[1].as_str().unwrap()).unwrap(), raw);
    }
    // What `atob` accepts: missing padding, whitespace, stray trailing bits.
    for case in data["atob"].as_array().unwrap() {
        assert_eq!(base64_to_bytes(case[0].as_str().unwrap()).unwrap(), bytes(&case[1]), "{}", case[0]);
    }
    assert!(base64_to_bytes("a").is_err());
    assert!(base64_to_bytes("ab$=").is_err());
}

#[test]
fn zip_archives_match_the_typescript_byte_for_byte() {
    let golden = base64_to_bytes(fixture("io.json")["zip"].as_str().unwrap()).unwrap();
    let entries = vec![
        ZipEntry::new("hello.txt", "hello"),
        ZipEntry::new("folder/bytes.bin", (0..=255).collect::<Vec<u8>>()),
        ZipEntry::new("ünïcode/ëmpty.txt", Vec::new()),
    ];
    let modified = ZipTimestamp {
        year: 2026,
        month: 10,
        day: 16,
        hour: 13,
        minute: 45,
        second: 31,
    };
    let archive = create_zip(&entries, modified);
    assert_eq!(archive, golden);
    assert_eq!(read_zip(&archive).unwrap(), entries);
    assert_eq!(read_zip(&create_zip(&[], modified)).unwrap(), []);
    assert_eq!(read_zip(b"not a zip at all, but long enough"), Err(ZipError::NotZip));
    assert_eq!(read_zip(&archive[..archive.len() - 1]), Err(ZipError::NotZip));
}

#[test]
fn typescript_pngs_decode_to_the_same_samples() {
    for case in fixture("io.json")["pngs"].as_array().unwrap() {
        let original = image_from(case);
        let decoded = decode_png(&base64_to_bytes(case["png"].as_str().unwrap()).unwrap()).unwrap();
        assert_eq!(decoded, original);
        let gray: Vec<u64> = png_to_gray(&decoded).iter().map(|value| u64::from(value.to_bits())).collect();
        let expected: Vec<u64> = case["gray"].as_array().unwrap().iter().map(|bits| bits.as_u64().unwrap()).collect();
        assert_eq!(gray, expected);

        // And what this side writes reads back the same.
        let encoded = encode_png(&original).unwrap();
        assert_eq!(decode_png(&encoded).unwrap(), original);
    }
}

#[test]
fn palette_pngs_expand_to_rgb() {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 3, 1);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_palette(vec![255, 0, 0, 0, 255, 0]);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[1, 0, 7]).unwrap();
    writer.finish().unwrap();
    let image = decode_png(&bytes).unwrap();
    assert_eq!(image.channels, 3);
    // Index 7 is past the palette and reads black.
    assert_eq!(image.data, PngData::Bits8(vec![0, 255, 0, 255, 0, 0, 0, 0, 0]));
}

#[test]
fn pngs_refuse_what_they_cant_hold() {
    assert_eq!(decode_png(b"GIF89a, not a PNG"), Err(PngError::NotPng));

    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 2, 2);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Four);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[0x12, 0x34]).unwrap();
    writer.finish().unwrap();
    assert_eq!(decode_png(&bytes), Err(PngError::UnsupportedBitDepth(4)));

    let image = PngImage {
        width: 2,
        height: 2,
        channels: 5,
        data: PngData::Bits8(vec![0; 20]),
    };
    assert_eq!(encode_png(&image), Err(PngError::Channels(5)));
    let image = PngImage {
        width: 2,
        height: 2,
        channels: 1,
        data: PngData::Bits16(vec![0; 3]),
    };
    assert_eq!(
        encode_png(&image),
        Err(PngError::SampleCount {
            expected: 4,
            actual: 3
        })
    );
}

#[test]
fn sixteen_bit_heightmaps_keep_every_level() {
    let samples: Vec<u16> = (0..64 * 64).map(|i| (i * 16) as u16).collect();
    let image = PngImage {
        width: 64,
        height: 64,
        channels: 1,
        data: PngData::Bits16(samples),
    };
    let decoded = decode_png(&encode_png(&image).unwrap()).unwrap();
    assert_eq!(decoded.bit_depth(), 16);
    assert_eq!(decoded, image);
    let gray = png_to_gray(&decoded);
    assert_eq!(gray[1], (16.0_f64 / 65535.0) as f32);
}
