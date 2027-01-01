// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The GPU Material Lab works on: a compute device, its pooled field textures, and constant fields.

use std::ops::Deref;
use std::sync::Arc;

use joy_engine::compute::{
    ComputeDevice,
    DeviceOptions,
    GpuError,
    f32_bytes,
    wgpu,
};

use super::textures::{
    Field,
    FieldKind,
    FieldPool,
};

/// The largest texture Material Lab makes.
const MAX_TEXTURE_SIZE: u32 = 8192;

/// 4096² exports need room; everything else stays within WebGPU's defaults (four storage textures per stage).
const DEVICE: DeviceOptions = DeviceOptions {
    label: "material-lab",
    limits: |supported| wgpu::Limits {
        max_texture_dimension_2d: supported.max_texture_dimension_2d.min(MAX_TEXTURE_SIZE),
        max_buffer_size: supported.max_buffer_size,
        max_storage_buffer_binding_size: supported.max_storage_buffer_binding_size,
        ..wgpu::Limits::default()
    },
};

/// A compute device and the fields pooled on it. In the app, the evaluation thread and an export work on it at once.
pub struct LabGpu {
    device: Arc<ComputeDevice>,
    fields: FieldPool,
}

impl std::fmt::Debug for LabGpu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "LabGpu({})", self.adapter_info())
    }
}

impl LabGpu {
    /// A device without a window, for the command line and tests.
    pub fn headless() -> Result<Arc<LabGpu>, GpuError> {
        ComputeDevice::headless(&DEVICE).map(LabGpu::on_device)
    }

    /// A device of its own on the adapter the editor's renderer chose (see [`ComputeDevice::on_adapter`]).
    pub fn on_adapter(adapter: &wgpu::Adapter) -> Result<Arc<LabGpu>, GpuError> {
        ComputeDevice::on_adapter(adapter, &DEVICE).map(LabGpu::on_device)
    }

    fn on_device(device: ComputeDevice) -> Arc<LabGpu> {
        Arc::new(LabGpu {
            device: Arc::new(device),
            fields: FieldPool::default(),
        })
    }

    /// The device, for recording on.
    pub fn compute(&self) -> &Arc<ComputeDevice> {
        &self.device
    }

    /// A field of `size`² texels from the pool (contents undefined).
    pub fn acquire_field(&self, kind: FieldKind, size: u32) -> Field {
        self.fields.acquire(self.device.device(), kind, size)
    }

    /// A 1×1 field holding `value` (RGBA; gray fields use the first component, missing components are 0 and alpha 1).
    pub fn constant_field(&self, kind: FieldKind, value: &[f64]) -> Field {
        let field = self.acquire_field(kind, 1);
        let component = |i: usize, fallback: f64| value.get(i).copied().unwrap_or(fallback) as f32;
        let data: Vec<f32> = match kind {
            FieldKind::Gray => vec![component(0, 0.0)],
            _ => vec![component(0, 0.0), component(1, 0.0), component(2, 0.0), component(3, 1.0)],
        };
        self.queue().write_texture(
            field.texture().as_image_copy(),
            &f32_bytes(&data),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(kind.texel_bytes()),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        field
    }

    /// Drop idle field textures beyond the budget.
    pub fn trim_pool(&self) {
        self.fields.trim();
    }
}

impl Deref for LabGpu {
    type Target = ComputeDevice;

    fn deref(&self) -> &ComputeDevice {
        &self.device
    }
}
