// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Kernels the runtime itself uses: conversions between port types, image resampling and thumbnails.

use super::kernel::{
    KernelSpec,
    WriteFormat::*,
    kernel,
};
use crate::shaders::{
    lib,
    runtime,
};

pub static GRAY_TO_COLOR: KernelSpec =
    kernel("gray to color", runtime::GRAY_TO_COLOR, "grayToColor", 1, &[Rgba32Float]);
pub static COLOR_TO_GRAY: KernelSpec = kernel("color to gray", runtime::COLOR_TO_GRAY, "colorToGray", 1, &[R32Float]);
pub static RESAMPLE_COLOR: KernelSpec =
    kernel("resample color", runtime::RESAMPLE_COLOR, "resampleColor", 1, &[Rgba32Float]);
pub static THUMBNAIL_FIELD: KernelSpec =
    kernel("thumbnail field", runtime::THUMBNAIL_FIELD, "thumbnailField", 1, &[Rgba8Unorm]);
pub static THUMBNAIL_MATERIAL: KernelSpec =
    kernel("thumbnail material", runtime::THUMBNAIL_MATERIAL, "thumbnailMaterial", 3, &[Rgba8Unorm])
        .libraries(&[lib::SHADING]);

/// Every runtime kernel.
pub static ALL: [&KernelSpec; 5] =
    [&GRAY_TO_COLOR, &COLOR_TO_GRAY, &RESAMPLE_COLOR, &THUMBNAIL_FIELD, &THUMBNAIL_MATERIAL];
