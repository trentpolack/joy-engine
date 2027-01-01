// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Recording kernel dispatches and copies.

use std::sync::Arc;

use crate::GpuError;
use crate::device::ComputeDevice;
use crate::kernel::KernelSpec;
use crate::uniforms::UniformWriter;

/// Something a kernel binds after its uniforms.
#[derive(Clone, Copy, Debug)]
pub enum Binding<'a> {
    /// A texture the kernel reads or writes.
    Texture(&'a wgpu::TextureView),
    /// A storage buffer the kernel reads or writes.
    Buffer(&'a wgpu::Buffer),
}

/// A kernel's `params` uniform: none (an empty one is bound), packed now, or a buffer made once with
/// [`Recorder::uniform`] for a loop that dispatches the same parameters many times.
#[derive(Debug)]
pub enum Params<'a> {
    /// The kernel takes none.
    None,
    /// Values to upload in a uniform buffer of their own.
    Writer(UniformWriter),
    /// A uniform buffer that exists already.
    Buffer(&'a wgpu::Buffer),
}

impl From<UniformWriter> for Params<'_> {
    fn from(writer: UniformWriter) -> Self {
        Params::Writer(writer)
    }
}

impl<'a> From<&'a wgpu::Buffer> for Params<'a> {
    fn from(buffer: &'a wgpu::Buffer) -> Self {
        Params::Buffer(buffer)
    }
}

/// Records kernel dispatches and copies into one command encoder, reusing a single compute pass between copies.
///
/// Lifetime: record, then [`submit`](Self::submit), any number of times. Work that was never submitted is dropped with
/// the recorder. Pooled fields that recorded work uses must outlive the submission (see [`crate::Pool`]).
pub struct Recorder {
    // The pass borrows the encoder, so it's declared (and dropped) first.
    pass: Option<wgpu::ComputePass<'static>>,
    encoder: Option<wgpu::CommandEncoder>,

    device: Arc<ComputeDevice>,
    frame_uniform: wgpu::Buffer,
    empty_uniform: wgpu::Buffer,
    label: String,
}

impl Recorder {
    /// Binds `frame_uniform` at 0 for every kernel, and `empty_uniform` at 1 for kernels without parameters.
    pub fn new(
        device: Arc<ComputeDevice>,
        frame_uniform: wgpu::Buffer,
        empty_uniform: wgpu::Buffer,
        label: impl Into<String>,
    ) -> Self {
        Recorder {
            pass: None,
            encoder: None,
            device,
            frame_uniform,
            empty_uniform,
            label: label.into(),
        }
    }

    /// The device the commands run on.
    pub fn device(&self) -> &Arc<ComputeDevice> {
        &self.device
    }

    /// A storage buffer holding `bytes`. wgpu keeps it alive until the work that uses it completes.
    pub fn storage(&self, bytes: &[u8], label: &str) -> wgpu::Buffer {
        self.device.create_storage(bytes, &format!("{}: {label}", self.label))
    }

    /// A zeroed storage buffer of at least `byte_length` bytes.
    pub fn zeroed_storage(&self, byte_length: u64, label: &str) -> wgpu::Buffer {
        self.device.create_zeroed_storage(byte_length, &format!("{}: {label}", self.label))
    }

    /// A uniform buffer, to reuse when a loop dispatches the same parameters many times.
    pub fn uniform(&self, writer: &UniformWriter) -> wgpu::Buffer {
        self.device.create_uniform(&writer.bytes(), &format!("{}: params", self.label))
    }

    /// Record one dispatch of `kernel` over `workgroups`, with its bindings in the kernel's order (see
    /// [`crate::KernelSpec`]). Fails when the kernel doesn't compile or the bindings don't match its shape.
    pub fn dispatch(
        &mut self,
        kernel: &KernelSpec,
        params: Params<'_>,
        bindings: &[Binding<'_>],
        workgroups: (u32, u32),
    ) -> Result<(), GpuError> {
        let compiled = self.device.compile(kernel)?;
        check_bindings(kernel, bindings)?;
        let params = match params {
            Params::None => self.empty_uniform.clone(),
            Params::Writer(writer) => self.uniform(&writer),
            Params::Buffer(buffer) => buffer.clone(),
        };
        let uniforms = [self.frame_uniform.as_entire_binding(), params.as_entire_binding()];
        let resources = bindings.iter().map(|binding| match binding {
            Binding::Texture(view) => wgpu::BindingResource::TextureView(view),
            Binding::Buffer(buffer) => buffer.as_entire_binding(),
        });
        let entries: Vec<wgpu::BindGroupEntry<'_>> = (0..)
            .zip(uniforms.into_iter().chain(resources))
            .map(|(binding, resource)| wgpu::BindGroupEntry {
                binding,
                resource,
            })
            .collect();
        let bind_group = self.device.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(kernel.label),
            layout: &compiled.layout,
            entries: &entries,
        });

        let pass = self.compute_pass();
        pass.set_pipeline(&compiled.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(workgroups.0, workgroups.1, 1);
        Ok(())
    }

    /// The encoder, for copies. Ends the current compute pass.
    pub fn encoder(&mut self) -> &mut wgpu::CommandEncoder {
        self.pass = None;
        let (device, label) = (&self.device, &self.label);
        self.encoder.get_or_insert_with(|| {
            device.device().create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some(label),
            })
        })
    }

    /// Submit everything recorded so far.
    pub fn submit(&mut self) {
        self.pass = None;
        if let Some(encoder) = self.encoder.take() {
            self.device.queue().submit([encoder.finish()]);
        }
    }

    fn compute_pass(&mut self) -> &mut wgpu::ComputePass<'static> {
        if self.pass.is_none() {
            let label = self.label.clone();
            let descriptor = wgpu::ComputePassDescriptor {
                label: Some(&label),
                timestamp_writes: None,
            };
            self.pass = Some(self.encoder().begin_compute_pass(&descriptor).forget_lifetime());
        }
        self.pass.as_mut().expect("begun above")
    }
}

/// Whether `bindings` are what the kernel declares. wgpu would notice too, but not in terms of the kernel.
fn check_bindings(kernel: &KernelSpec, bindings: &[Binding<'_>]) -> Result<(), GpuError> {
    let shape = kernel.shape;
    let textures = shape.texture_reads + shape.texture_writes.len();
    let buffers = shape.buffer_reads + shape.buffer_writes;
    let (first, last) = bindings.split_at(textures.min(bindings.len()));
    let matches = first.len() == textures
        && last.len() == buffers
        && first.iter().all(|binding| matches!(binding, Binding::Texture(_)))
        && last.iter().all(|binding| matches!(binding, Binding::Buffer(_)));
    if matches {
        return Ok(());
    }
    Err(GpuError::Validation(format!(
        "Kernel \"{}\" takes {textures} textures, then {buffers} buffers; it was given {} bindings.",
        kernel.name(),
        bindings.len()
    )))
}
