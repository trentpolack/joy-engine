// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Materials on the GPU, over [`joy_engine::compute`]: fields in pooled textures, the recorder and context nodes work
//! with, and the executor that runs a graph of them.

pub mod builtin_kernels;
pub mod executor;
pub mod images;
pub mod kernel;
pub mod lab_gpu;
pub mod node_context;
pub mod readback;
pub mod recorder;
pub mod textures;

pub use joy_engine::compute::UniformWriter;

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
