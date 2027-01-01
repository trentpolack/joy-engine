// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Records kernel dispatches and copies over material fields.

use std::sync::Arc;

use joy_engine::compute::{
    Binding,
    GpuError,
    KernelSpec,
    TILE_WORKGROUP_SIZE,
    UniformWriter,
    wgpu,
};

use super::lab_gpu::LabGpu;
use super::textures::{
    Field,
    FieldKind,
};

pub use joy_engine::compute::Params;

/// A texture a kernel writes: its view and its size in texels.
#[derive(Clone, Copy)]
pub struct WriteTarget<'a> {
    pub view: &'a wgpu::TextureView,
    pub width: u32,
    pub height: u32,
}

impl<'a> From<&'a Field> for WriteTarget<'a> {
    fn from(field: &'a Field) -> Self {
        WriteTarget {
            view: field.view(),
            width: field.size(),
            height: field.size(),
        }
    }
}

/// What one dispatch binds.
pub struct Dispatch<'a> {
    pub params: Params<'a>,
    pub reads: Vec<&'a wgpu::TextureView>,
    pub writes: Vec<WriteTarget<'a>>,
    pub tables: Vec<&'a wgpu::Buffer>,
    /// Texels to cover when not the whole first write (a thumbnail in an atlas).
    pub size: Option<(u32, u32)>,
}

impl<'a> Dispatch<'a> {
    pub fn new(params: impl Into<Params<'a>>) -> Self {
        Dispatch {
            params: params.into(),
            reads: Vec::new(),
            writes: Vec::new(),
            tables: Vec::new(),
            size: None,
        }
    }

    /// No params of its own.
    pub fn plain() -> Self {
        Dispatch::new(Params::None)
    }

    pub fn read(mut self, view: &'a wgpu::TextureView) -> Self {
        self.reads.push(view);
        self
    }

    pub fn reads<I: IntoIterator<Item = &'a Field>>(mut self, fields: I) -> Self {
        self.reads.extend(fields.into_iter().map(Field::view));
        self
    }

    pub fn write(mut self, target: impl Into<WriteTarget<'a>>) -> Self {
        self.writes.push(target.into());
        self
    }

    pub fn table(mut self, buffer: &'a wgpu::Buffer) -> Self {
        self.tables.push(buffer);
        self
    }

    pub fn size(mut self, width: u32, height: u32) -> Self {
        self.size = Some((width, height));
        self
    }
}

/// A [`joy_engine::compute::Recorder`] over material fields, with the scratch fields its work needs. They go back to
/// the pool when the recorder drops, so drop it only after submitting.
pub struct Recorder<'g> {
    pub gpu: &'g LabGpu,
    recorder: joy_engine::compute::Recorder,
    label: String,
    /// The working size: what outputs and scratch fields are allocated at.
    pub size: u32,
    scratch_fields: Vec<Field>,
}

impl<'g> Recorder<'g> {
    /// `frame_uniform` is the `frame` every kernel binds at 0 (see `shaders/lib/common.wgsl`); `empty_uniform` is bound
    /// at 1 for kernels without parameters.
    pub fn new(
        gpu: &'g LabGpu,
        frame_uniform: &wgpu::Buffer,
        empty_uniform: &wgpu::Buffer,
        size: u32,
        label: impl Into<String>,
    ) -> Self {
        let label = label.into();
        let device = Arc::clone(gpu.compute());
        let recorder =
            joy_engine::compute::Recorder::new(device, frame_uniform.clone(), empty_uniform.clone(), label.clone());
        Recorder {
            gpu,
            recorder,
            label,
            size,
            scratch_fields: Vec::new(),
        }
    }

    /// A temporary field at `size`, kept until the recorder drops.
    pub fn scratch(&mut self, kind: FieldKind, size: u32) -> Field {
        let field = self.gpu.acquire_field(kind, size);
        self.scratch_fields.push(field.clone());
        field
    }

    /// A temporary 1×1 field holding a constant.
    pub fn scratch_constant(&mut self, kind: FieldKind, value: &[f64]) -> Field {
        let field = self.gpu.constant_field(kind, value);
        self.scratch_fields.push(field.clone());
        field
    }

    /// A temporary storage buffer holding `bytes`.
    pub fn storage(&self, bytes: &[u8], label: &str) -> wgpu::Buffer {
        self.recorder.storage(bytes, label)
    }

    /// A temporary uniform buffer from a writer.
    pub fn uniform(&self, writer: &UniformWriter) -> wgpu::Buffer {
        self.recorder.uniform(writer)
    }

    /// Record one dispatch of `kernel` covering its first write (8 × 8 workgroups) or the dispatch's own size.
    pub fn run(&mut self, kernel: &KernelSpec, dispatch: Dispatch<'_>) -> Result<(), GpuError> {
        let (width, height) = dispatch
            .size
            .or_else(|| dispatch.writes.first().map(|target| (target.width, target.height)))
            .unwrap_or((self.size, self.size));
        let reads = dispatch.reads.iter().map(|view| Binding::Texture(view));
        let writes = dispatch.writes.iter().map(|target| Binding::Texture(target.view));
        let tables = dispatch.tables.iter().map(|table| Binding::Buffer(table));
        let bindings: Vec<Binding<'_>> = reads.chain(writes).chain(tables).collect();
        let workgroups = (width.div_ceil(TILE_WORKGROUP_SIZE), height.div_ceil(TILE_WORKGROUP_SIZE));
        self.recorder.dispatch(kernel, dispatch.params, &bindings, workgroups)
    }

    /// Copy one field into another of the same kind and size.
    pub fn copy_field(&mut self, source: &Field, destination: &Field) {
        let size = source.size();
        self.recorder.encoder().copy_texture_to_texture(
            source.texture().as_image_copy(),
            destination.texture().as_image_copy(),
            wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
        );
    }

    /// A temporary single-level texture.
    pub fn scratch_texture(
        &self,
        format: wgpu::TextureFormat,
        size: u32,
        usage: wgpu::TextureUsages,
        label: &str,
    ) -> wgpu::Texture {
        self.gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some(&format!("{}: {label}", self.label)),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    }

    /// Copy a square mip level of one texture into mip 0 of another.
    pub fn copy_texture_level(&mut self, source: &wgpu::Texture, mip: u32, destination: &wgpu::Texture, size: u32) {
        self.recorder.encoder().copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: source,
                mip_level: mip,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            destination.as_image_copy(),
            wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Submit everything recorded so far.
    pub fn submit(&mut self) {
        self.recorder.submit();
    }
}
