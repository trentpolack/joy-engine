// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! File helpers for tools that export: PNG (8- and 16-bit), ZIP (stored), CRC-32, base64, and writing a
//! file in place.
//!
//! The `png` crate does its own deflating, so there's no separate zlib API. PNG bytes differ from those the retired
//! TypeScript version wrote (a different deflate), while the pixels they hold are the same. ZIP archives are byte for
//! byte the same.

mod base64;
mod crc32;
mod file;
mod png;
mod zip;

pub use self::base64::{
    Base64Error,
    base64_to_bytes,
    bytes_to_base64,
};
pub use self::crc32::crc32;
pub use self::file::write_file;
pub use self::png::{
    PngData,
    PngError,
    PngImage,
    decode_png,
    encode_png,
    png_to_gray,
};
pub use self::zip::{
    ZipEntry,
    ZipError,
    ZipTimestamp,
    create_zip,
    read_zip,
};
