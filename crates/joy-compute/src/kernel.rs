// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Compute kernels: a WGSL entry point and the shape of its bindings.
//!
//! Every kernel uses one bind group laid out the same way:
//!
//! | binding | what |
//! |---|---|
//! | 0 | the tool's frame uniform (resolution, document seed…) |
//! | 1 | the kernel's own `params` uniform |
//! | 2… | textures it reads, `texture_2d<f32>`, with `textureLoad` |
//! | then | textures it writes, `texture_storage_2d<format, write>` |
//! | then | read-only storage buffers |
//! | then | read-write storage buffers |
//!
//! The layout is explicit, so a kernel may leave a binding unused. A tool whose fields are textures (Material Lab) uses
//! the first groups and a buffer for lookup tables; one whose fields are buffers uses the last two.

use std::borrow::Cow;
use std::hash::{
    DefaultHasher,
    Hash,
    Hasher,
};

/// 2D kernels run in 8 × 8 workgroups.
pub const TILE_WORKGROUP_SIZE: u32 = 8;

/// The most textures a kernel writes: WebGPU guarantees only four storage textures per stage.
pub const MAX_TEXTURE_WRITES: usize = 4;

/// The formats a kernel can write to a texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WriteFormat {
    /// One 32-bit float: masks and heights.
    R32Float,
    /// Four 16-bit floats: colors.
    Rgba16Float,
    /// Four 32-bit floats: packed material values.
    Rgba32Float,
    /// Four bytes: images on their way to the CPU or a screen.
    Rgba8Unorm,
}

impl WriteFormat {
    /// The format as WGSL spells it in `texture_storage_2d<…>`.
    pub fn wgsl_name(self) -> &'static str {
        match self {
            WriteFormat::R32Float => "r32float",
            WriteFormat::Rgba16Float => "rgba16float",
            WriteFormat::Rgba32Float => "rgba32float",
            WriteFormat::Rgba8Unorm => "rgba8unorm",
        }
    }

    /// The matching wgpu format.
    pub fn texture_format(self) -> wgpu::TextureFormat {
        match self {
            WriteFormat::R32Float => wgpu::TextureFormat::R32Float,
            WriteFormat::Rgba16Float => wgpu::TextureFormat::Rgba16Float,
            WriteFormat::Rgba32Float => wgpu::TextureFormat::Rgba32Float,
            WriteFormat::Rgba8Unorm => wgpu::TextureFormat::Rgba8Unorm,
        }
    }
}

/// A compute kernel: its source, entry point and binding shape. Usually a constant; kernels generated at run time own
/// their source.
#[derive(Clone, Debug)]
pub struct KernelSpec {
    /// Names the shader in errors and GPU captures.
    pub label: &'static str,
    /// The WGSL holding the entry point, after the libraries.
    pub source: Cow<'static, str>,
    /// The entry point's name.
    pub entry: &'static str,
    /// How many of each kind of binding the kernel has.
    pub shape: KernelShape,
    /// WGSL every one of the tool's kernels starts with (its frame uniform).
    pub prelude: &'static [&'static str],
    /// WGSL placed after the prelude and before `source`.
    pub libraries: &'static [&'static str],
    /// Writes WGSL to place after `source`, from `source` (accessors for the buffers it declares).
    pub generate: Option<fn(&str) -> String>,
}

/// How many bindings of each kind a kernel has after its two uniforms. Kernels with the same shape share a bind group
/// layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct KernelShape {
    pub texture_reads: usize,
    pub texture_writes: &'static [WriteFormat],
    pub buffer_reads: usize,
    pub buffer_writes: usize,
}

impl KernelSpec {
    /// A kernel that reads `reads` textures and writes textures in the given formats.
    pub const fn on_textures(
        label: &'static str,
        source: &'static str,
        entry: &'static str,
        reads: usize,
        writes: &'static [WriteFormat],
    ) -> Self {
        assert!(writes.len() <= MAX_TEXTURE_WRITES, "WebGPU guarantees four storage textures per stage");
        let shape = KernelShape {
            texture_reads: reads,
            texture_writes: writes,
            buffer_reads: 0,
            buffer_writes: 0,
        };
        KernelSpec::with_shape(label, source, entry, shape)
    }

    /// A kernel that reads `reads` storage buffers and writes `writes`.
    pub const fn on_buffers(
        label: &'static str,
        source: &'static str,
        entry: &'static str,
        reads: usize,
        writes: usize,
    ) -> Self {
        let shape = KernelShape {
            texture_reads: 0,
            texture_writes: &[],
            buffer_reads: reads,
            buffer_writes: writes,
        };
        KernelSpec::with_shape(label, source, entry, shape)
    }

    const fn with_shape(label: &'static str, source: &'static str, entry: &'static str, shape: KernelShape) -> Self {
        let source = Cow::Borrowed(source);
        KernelSpec {
            label,
            source,
            entry,
            shape,
            prelude: &[],
            libraries: &[],
            generate: None,
        }
    }

    /// The same kernel reading `tables` storage buffers (ramps, curves) too.
    pub const fn tables(mut self, tables: usize) -> Self {
        self.shape.buffer_reads = tables;
        self
    }

    /// The same kernel with the WGSL every one of the tool's kernels starts with.
    pub const fn prelude(mut self, prelude: &'static [&'static str]) -> Self {
        self.prelude = prelude;
        self
    }

    /// The same kernel with WGSL libraries placed before its source.
    pub const fn libraries(mut self, libraries: &'static [&'static str]) -> Self {
        self.libraries = libraries;
        self
    }

    /// The same kernel with WGSL written from its source placed after it.
    pub const fn generate(mut self, generate: fn(&str) -> String) -> Self {
        self.generate = Some(generate);
        self
    }

    /// `label:entry`, for messages.
    pub fn name(&self) -> String {
        format!("{}:{}", self.label, self.entry)
    }

    /// The full WGSL: the prelude, the libraries, the source, then what's generated from it.
    pub fn assembled_source(&self) -> String {
        let mut parts: Vec<&str> = self.prelude.iter().chain(self.libraries).copied().collect();
        parts.push(&self.source);
        let generated = self.generate.map(|generate| generate(&self.source));
        parts.extend(generated.as_deref());
        parts.join("\n")
    }

    /// Identifies the shader module: kernels that differ only in their entry point share one.
    pub(crate) fn module_key(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        (self.label, &self.source, self.prelude, self.libraries).hash(&mut hasher);
        hasher.finish()
    }

    /// Identifies the compiled pipeline.
    pub fn key(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        (self.module_key(), self.entry, self.shape).hash(&mut hasher);
        hasher.finish()
    }
}

/// A compiled kernel: its pipeline and the bind group layout it uses.
#[derive(Debug)]
pub struct CompiledKernel {
    /// The pipeline to dispatch.
    pub pipeline: wgpu::ComputePipeline,
    /// The layout its bind group follows.
    pub layout: wgpu::BindGroupLayout,
}

#[cfg(test)]
#[path = "kernel.test.rs"]
mod tests;
