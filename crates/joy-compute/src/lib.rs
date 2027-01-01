// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! GPU compute for authoring tools (rendering layer): what sits between a graph of nodes ([`joy_node_graph`]) and pixels
//! from the GPU.
//!
//! - [`ComputeDevice`]: a wgpu device of the tool's own, without a window, with every compiled kernel cached (failures
//!   too).
//! - [`KernelSpec`]: a WGSL entry point and the shape of its bindings.
//! - [`Recorder`]: dispatches and copies in one command encoder, with the uniforms and tables they need.
//! - [`UniformWriter`]: a kernel's parameters as the bytes WGSL reads.
//! - [`Pool`], [`Pooled`]: buffers and textures that go back for reuse when the last handle to them drops.
//! - [`readback`]: results on the CPU.
//! - [`HASH_LIBRARY`]: the WGSL hash deterministic noise is built on.
//!
//! A tool keeps what makes it that tool: the kinds of field its wires carry, its WGSL, and what a node sees while it
//! runs. Tools name wgpu types through [`wgpu`] here instead of depending on it.
//!
//! Work runs beside the renderer rather than through it: a long build on `joy-renderer`'s device would hold up the
//! window's frames (see [`ComputeDevice::on_adapter`]). Everything here blocks the calling thread until the GPU
//! answers, which browsers don't allow, so the crate is empty in WebAssembly builds.

#![cfg(not(target_arch = "wasm32"))]

mod device;
mod kernel;
mod pool;
pub mod readback;
mod recorder;
mod uniforms;

pub use device::{
    ComputeDevice,
    DeviceOptions,
    ErrorCapture,
};
pub use kernel::{
    CompiledKernel,
    KernelSpec,
    MAX_TEXTURE_WRITES,
    TILE_WORKGROUP_SIZE,
    WriteFormat,
};
pub use pool::{
    Pool,
    Pooled,
};
pub use recorder::{
    Binding,
    Params,
    Recorder,
};
pub use uniforms::{
    UniformWriter,
    f32_bytes,
};
pub use wgpu;

/// Integer hashing for deterministic noise: `pcg`, `hashCell`, `hashToUnit`, `randomCell`, `randomCell2` and
/// `octaveSeed`. The bits are fixed: a change would rebuild every saved document differently.
pub const HASH_LIBRARY: &str = include_str!("shaders/hash.wgsl");

/// What can go wrong on the GPU.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum GpuError {
    /// No usable adapter; carries the driver's reason.
    #[error("No GPU adapter is available (a Vulkan, Metal, DirectX 12 or OpenGL driver is needed): {0}")]
    NoAdapter(String),
    /// The device couldn't be created, or was lost; carries the reason.
    #[error("The GPU device couldn't be created or was lost: {0}")]
    Device(String),
    /// The compiler's messages, with the offending lines.
    #[error("Shader \"{kernel}\" failed to compile:\n{message}")]
    Compile {
        /// The kernel's name.
        kernel: String,
        /// What the compiler said.
        message: String,
    },
    /// A command was refused; carries wgpu's message.
    #[error("GPU error: {0}")]
    Validation(String),
    /// A result couldn't be mapped for reading; carries the reason.
    #[error("Couldn't read the result back from the GPU: {0}")]
    Readback(String),
}

impl From<GpuError> for String {
    fn from(error: GpuError) -> Self {
        error.to_string()
    }
}

impl From<GpuError> for joy_node_graph::NodeError {
    fn from(error: GpuError) -> Self {
        joy_node_graph::NodeError::Message(error.to_string())
    }
}
