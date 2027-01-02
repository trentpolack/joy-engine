// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The device compute work runs on, and the kernels compiled for it.

use std::borrow::Cow;
use std::collections::{
    HashMap,
    HashSet,
};
use std::sync::{
    Arc,
    Mutex,
    MutexGuard,
};

use wgpu::util::DeviceExt;

use crate::GpuError;
use crate::kernel::{
    CompiledKernel,
    KernelShape,
    KernelSpec,
};

/// What a tool asks of its device.
#[derive(Clone, Copy, Debug)]
pub struct DeviceOptions {
    /// Names the device in GPU captures and driver messages.
    pub label: &'static str,
    /// The limits to ask for, from what the adapter supports.
    pub limits: fn(&wgpu::Limits) -> wgpu::Limits,
}

/// Shader compilation (naga) can use a lot of stack; it runs on threads with room to spare.
const COMPILE_STACK_BYTES: usize = 32 * 1024 * 1024;

/// Threads that compile at once: more than this and the driver is the limit.
const MAX_COMPILE_THREADS: usize = 4;

/// Storage buffers are padded to this many bytes.
const STORAGE_ALIGNMENT: usize = 16;

const STORAGE_USAGE: wgpu::BufferUsages =
    wgpu::BufferUsages::STORAGE.union(wgpu::BufferUsages::COPY_SRC).union(wgpu::BufferUsages::COPY_DST);

/// A wgpu device for compute work. Compiles each kernel once. Shared between threads behind an `Arc`: an editor's
/// evaluation and an export can run on it at the same time.
pub struct ComputeDevice {
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter_info: String,
    // Failures are kept too: compiling the same source again fails the same way.
    modules: Mutex<HashMap<u64, Result<wgpu::ShaderModule, String>>>,
    kernels: Mutex<HashMap<u64, Result<Arc<CompiledKernel>, GpuError>>>,
    layouts: Mutex<HashMap<KernelShape, wgpu::BindGroupLayout>>,
}

impl ComputeDevice {
    /// A device without a window, for command lines and tests. Prefers Vulkan, Metal or DirectX 12, then OpenGL; the
    /// `WGPU_BACKEND` environment variable picks one instead.
    pub fn headless(options: &DeviceOptions) -> Result<Self, GpuError> {
        let chosen = std::env::var_os("WGPU_BACKEND").is_some();
        let preferences: &[Option<wgpu::Backends>] =
            if chosen { &[None] } else { &[Some(wgpu::Backends::PRIMARY), Some(wgpu::Backends::all())] };
        let mut last_error = GpuError::NoAdapter("no backend".into());
        for backends in preferences {
            let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
            if let Some(backends) = backends {
                descriptor.backends = *backends;
            }
            let request = wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                ..Default::default()
            };
            let device = pollster::block_on(wgpu::Instance::new(descriptor).request_adapter(&request))
                .map_err(|error| GpuError::NoAdapter(error.to_string()))
                .and_then(|adapter| Self::on_adapter(&adapter, options));
            match device {
                Ok(device) => return Ok(device),
                Err(error) => last_error = error,
            }
        }
        Err(last_error)
    }

    /// A device of its own on an adapter someone else chose: in an editor, the one the engine renders with. Sharing the
    /// renderer's *device* would let a long build's submissions race the shell reconfiguring the window's surface (wgpu
    /// fails that when another thread submits during its wait for idle), and would queue the window's frames behind the
    /// build's work.
    pub fn on_adapter(adapter: &wgpu::Adapter, options: &DeviceOptions) -> Result<Self, GpuError> {
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some(options.label),
            required_limits: (options.limits)(&adapter.limits()),
            ..Default::default()
        }))
        .map_err(|error| GpuError::Device(error.to_string()))?;
        // A node's errors are caught by its error scope. A stray one elsewhere (a bake, a readback) is worth a log
        // line, not wgpu's default of ending the thread.
        let label = options.label;
        device.on_uncaptured_error(Arc::new(move |error| log::error!("{label}: {error}")));
        Ok(Self::from_device(device, queue, &adapter.get_info()))
    }

    /// Compute work on a device someone else made.
    pub fn from_device(device: wgpu::Device, queue: wgpu::Queue, info: &wgpu::AdapterInfo) -> Self {
        ComputeDevice {
            device,
            queue,
            adapter_info: describe_adapter(info),
            modules: Mutex::default(),
            kernels: Mutex::default(),
            layouts: Mutex::default(),
        }
    }

    /// The wgpu device, for resources this crate has no helper for.
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// The queue the device's work is submitted to.
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// The adapter's name, driver and backend, for a status bar.
    pub fn adapter_info(&self) -> &str {
        &self.adapter_info
    }

    /// Compile a kernel (once; later calls share the result). A shader that fails to compile reports the compiler's
    /// messages with the lines they're about.
    pub fn compile(&self, spec: &KernelSpec) -> Result<Arc<CompiledKernel>, GpuError> {
        if let Some(existing) = lock(&self.kernels).get(&spec.key()) {
            return existing.clone();
        }
        self.compile_all(&[spec]);
        lock(&self.kernels).get(&spec.key()).cloned().unwrap_or_else(|| {
            let message = "The compiler crashed.".to_owned();
            Err(GpuError::Compile {
                kernel: spec.name(),
                message,
            })
        })
    }

    /// Compile several kernels at once. Errors stay with their kernels and come back from [`compile`](Self::compile),
    /// so one bad shader doesn't stop the rest.
    pub fn compile_all(&self, specs: &[&KernelSpec]) {
        let pending: Vec<&KernelSpec> = {
            let kernels = lock(&self.kernels);
            let mut seen = HashSet::new();
            specs.iter().copied().filter(|spec| !kernels.contains_key(&spec.key()) && seen.insert(spec.key())).collect()
        };
        if pending.is_empty() {
            return;
        }
        let threads = std::thread::available_parallelism().map_or(2, |count| count.get()).min(MAX_COMPILE_THREADS);
        std::thread::scope(|scope| {
            let workers: Vec<_> = pending
                .chunks(pending.len().div_ceil(threads))
                .map(|group| {
                    std::thread::Builder::new()
                        .name("shader compile".into())
                        .stack_size(COMPILE_STACK_BYTES)
                        .spawn_scoped(scope, move || {
                            for spec in group {
                                let result = self.compile_uncached(spec);
                                lock(&self.kernels).insert(spec.key(), result);
                            }
                        })
                        .expect("a compile thread starts")
                })
                .collect();
            // Joined by hand so a crashed compiler fails its kernel, not the app.
            for worker in workers {
                let _ = worker.join();
            }
        });
    }

    fn compile_uncached(&self, spec: &KernelSpec) -> Result<Arc<CompiledKernel>, GpuError> {
        let failure = |message| GpuError::Compile {
            kernel: spec.name(),
            message,
        };
        let module = self.module(spec).map_err(failure)?;
        let layout = self.bind_group_layout(spec);
        let errors = self.capture_errors();
        let pipeline_layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(spec.label),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(&spec.name()),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some(spec.entry),
            compilation_options: Default::default(),
            cache: None,
        });
        match errors.finish() {
            Some(error) => Err(failure(error)),
            None => Ok(Arc::new(CompiledKernel {
                pipeline,
                layout,
            })),
        }
    }

    /// The compiled module for a kernel's source. Only kernels with a fixed source keep theirs: one generated per edit
    /// (a pixel script) would pile up.
    fn module(&self, spec: &KernelSpec) -> Result<wgpu::ShaderModule, String> {
        let key = spec.module_key();
        if let Some(existing) = lock(&self.modules).get(&key) {
            return existing.clone();
        }
        let module = self.compile_module(spec);
        if matches!(spec.source, Cow::Borrowed(_)) {
            lock(&self.modules).insert(key, module.clone());
        }
        module
    }

    fn compile_module(&self, spec: &KernelSpec) -> Result<wgpu::ShaderModule, String> {
        let code = spec.assembled_source();
        let errors = self.capture_errors();
        let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(spec.label),
            source: wgpu::ShaderSource::Wgsl(code.as_str().into()),
        });
        let info = pollster::block_on(module.get_compilation_info());
        let error = errors.finish();
        let lines: Vec<&str> = code.lines().collect();
        let messages: Vec<String> = info
            .messages
            .iter()
            .filter(|message| message.message_type == wgpu::CompilationMessageType::Error)
            .map(|message| match &message.location {
                Some(location) => {
                    let line = location.line_number as usize;
                    let text = lines.get(line.wrapping_sub(1)).map_or("", |text| text.trim());
                    format!("line {line}: {}\n    {text}", message.message)
                }
                None => message.message.clone(),
            })
            .collect();
        match (messages.is_empty(), error) {
            (false, _) => Err(messages.join("\n")),
            (true, Some(error)) => Err(error),
            (true, None) => Ok(module),
        }
    }

    /// The bind group layout shared by every kernel of this shape.
    fn bind_group_layout(&self, spec: &KernelSpec) -> wgpu::BindGroupLayout {
        let shape = spec.shape;
        let mut layouts = lock(&self.layouts);
        if let Some(layout) = layouts.get(&shape) {
            return layout.clone();
        }
        let buffer = |ty| wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let mut types = vec![buffer(wgpu::BufferBindingType::Uniform); 2];
        types.extend((0..shape.texture_reads).map(|_| wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float {
                filterable: false,
            },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        }));
        types.extend(shape.texture_writes.iter().map(|format| wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format: format.texture_format(),
            view_dimension: wgpu::TextureViewDimension::D2,
        }));
        types.extend((0..shape.buffer_reads).map(|_| {
            buffer(wgpu::BufferBindingType::Storage {
                read_only: true,
            })
        }));
        types.extend((0..shape.buffer_writes).map(|_| {
            buffer(wgpu::BufferBindingType::Storage {
                read_only: false,
            })
        }));
        let entries: Vec<wgpu::BindGroupLayoutEntry> = (0..)
            .zip(types)
            .map(|(binding, ty)| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty,
                count: None,
            })
            .collect();
        let layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(spec.label),
            entries: &entries,
        });
        layouts.insert(shape, layout.clone());
        layout
    }

    /// A uniform buffer holding `bytes`.
    pub fn create_uniform(&self, bytes: &[u8], label: &str) -> wgpu::Buffer {
        self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytes,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        })
    }

    /// A storage buffer holding `bytes` (lookup tables, images), padded to 16 bytes.
    pub fn create_storage(&self, bytes: &[u8], label: &str) -> wgpu::Buffer {
        let mut padded = bytes.to_vec();
        padded.resize(bytes.len().div_ceil(STORAGE_ALIGNMENT).max(1) * STORAGE_ALIGNMENT, 0);
        self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: &padded,
            usage: STORAGE_USAGE,
        })
    }

    /// A zeroed storage buffer of at least `byte_length` bytes.
    pub fn create_zeroed_storage(&self, byte_length: u64, label: &str) -> wgpu::Buffer {
        // wgpu zeroes new buffers.
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: byte_length.next_multiple_of(STORAGE_ALIGNMENT as u64).max(STORAGE_ALIGNMENT as u64),
            usage: STORAGE_USAGE,
            mapped_at_creation: false,
        })
    }

    /// Block until the GPU has finished everything submitted so far.
    pub fn wait(&self) -> Result<(), GpuError> {
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map(|_| ())
            .map_err(|error| GpuError::Device(error.to_string()))
    }

    /// Collects this thread's validation and out-of-memory errors until [`ErrorCapture::finish`], to blame them on
    /// whatever was running.
    pub fn capture_errors(&self) -> ErrorCapture {
        let memory = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let validation = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        ErrorCapture {
            validation,
            memory,
        }
    }
}

impl std::fmt::Debug for ComputeDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ComputeDevice({})", self.adapter_info)
    }
}

/// See [`ComputeDevice::capture_errors`].
#[must_use = "errors are dropped unless it's finished"]
pub struct ErrorCapture {
    // Scopes close in the reverse of the order they opened.
    validation: wgpu::ErrorScopeGuard,
    memory: wgpu::ErrorScopeGuard,
}

impl ErrorCapture {
    /// The first error since the capture started, if any.
    pub fn finish(self) -> Option<String> {
        let validation = pollster::block_on(self.validation.pop());
        let memory = pollster::block_on(self.memory.pop());
        validation.or(memory).map(|error| error.to_string())
    }
}

/// "name · driver (Backend)".
fn describe_adapter(info: &wgpu::AdapterInfo) -> String {
    let parts: Vec<&str> =
        [info.name.as_str(), info.driver.as_str()].into_iter().filter(|part| !part.is_empty()).collect();
    let description = if parts.is_empty() { "GPU".to_owned() } else { parts.join(" · ") };
    format!("{description} ({:?})", info.backend)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}
