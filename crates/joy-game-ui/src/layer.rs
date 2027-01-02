// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The GPU side of game UI: draws a game's page over the rendered scene.

use joy_core::math::Vec2;
use joy_renderer::{
    DisplayOutput,
    GpuContext,
    OutputEncoding,
};
use joy_ui::{
    INTERFACE_FORMAT,
    LinearComposite,
    Viewport,
    clear_interface,
};
use ruin::gpu::Renderer;

use crate::page::{
    GamePage,
    page_viewport,
};

/// Draws pages into presentation views of one format; owned by the shell beside its egui layer.
///
/// Page white is SDR white on every output, as egui's is: extended linear (scRGB) targets draw through the interface
/// composite, and the other encodings take the page's sRGB-encoded output as it is. WebGPU and native devices keep the
/// page's records in storage buffers; WebGL 2 has none, so Ruin keeps them in textures there.
pub struct GameUiLayer {
    renderer: Renderer,
    /// Present for extended linear outputs, where the page draws into an intermediate first.
    composite: Option<LinearComposite>,
}

impl GameUiLayer {
    /// Create a layer for views of `output_format` carrying `display`'s signal. Compiles the page shaders, which can
    /// take a moment: create it while a loading screen is up. The encoding is fixed for the layer's lifetime;
    /// [`set_display_output`](Self::set_display_output) follows later SDR white level changes.
    pub fn new(gpu: &GpuContext, output_format: wgpu::TextureFormat, display: DisplayOutput) -> Self {
        let composite = (display.encoding == OutputEncoding::ExtendedLinear).then(|| {
            LinearComposite::new(gpu.device(), gpu.queue(), output_format, display.effective_sdr_white_level())
        });
        let page_format = if composite.is_some() { INTERFACE_FORMAT } else { output_format };
        Self {
            renderer: Renderer::new(gpu.device(), page_format),
            composite,
        }
    }

    /// Follow a change in the display's SDR white level.
    pub fn set_display_output(&mut self, gpu: &GpuContext, display: DisplayOutput) {
        if let Some(composite) = &self.composite {
            composite.set_sdr_white_level(gpu.queue(), display.effective_sdr_white_level());
        }
    }

    /// Lay `page` out for `viewport` and draw it over `output`, a target of `size_in_pixels`. Only what changed since
    /// the last frame is rebuilt and uploaded. The caller submits `encoder` before painting the next frame.
    pub fn paint(
        &mut self,
        gpu: &GpuContext,
        page: &mut GamePage,
        viewport: Viewport,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        size_in_pixels: [u32; 2],
    ) {
        let logical_size = viewport.logical_size.max(Vec2::ONE);
        page.set_density(viewport.scale_factor);
        // The scene under the page is redrawn every frame, so the page is too, whether or not it changed.
        let _ = self.renderer.update(
            gpu.device(),
            gpu.queue(),
            page.prepare(),
            page_viewport(logical_size),
            viewport.scale_factor,
        );
        let _ = self.renderer.set_view((size_in_pixels[0], size_in_pixels[1]), (0.0, 0.0));

        let Some(composite) = &mut self.composite else {
            self.renderer.render(encoder, output);
            return;
        };

        // Extended linear output: draw into the cleared intermediate, then blend it over the scene.
        let interface = composite.interface_view(gpu.device(), size_in_pixels);
        clear_interface(encoder, interface);
        self.renderer.render(encoder, interface);
        composite.composite(encoder, output);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "layer.test.rs"]
mod tests;
