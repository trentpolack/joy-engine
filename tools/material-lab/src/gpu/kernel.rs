// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Material Lab's compute kernels. The bindings are [`joy_engine::compute::KernelSpec`]'s: the `frame` uniform
//! (`shaders/lib/common.wgsl`), the kernel's `params`, then the textures it reads and writes, then its lookup tables
//! (ramps, curves).
//!
//! WGSL takes textures as function arguments, so the common library's `loadWrapped` and `sampleWrapped` work on any
//! read binding: every read wraps around the edges, which is what keeps every result tileable. A read may be a 1×1
//! texture (a constant); wrapping makes it read everywhere.

use crate::shaders;

pub use joy_engine::compute::{
    KernelSpec,
    TILE_WORKGROUP_SIZE,
    WriteFormat,
};

/// What every kernel starts with.
pub const PRELUDE: &[&str] = &[shaders::lib::COMMON];

/// A kernel in a WGSL source that reads `reads` textures and writes textures in the given formats: one per field kind
/// (see `textures.rs`), or 8-bit RGBA for baked maps headed for PNG files and the preview.
pub const fn kernel(
    label: &'static str,
    source: &'static str,
    entry: &'static str,
    reads: usize,
    writes: &'static [WriteFormat],
) -> KernelSpec {
    KernelSpec::on_textures(label, source, entry, reads, writes).prelude(PRELUDE)
}
