// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for `src/layer.rs`.

use joy_renderer::{
    BackendPreference,
    CAPTURE_FORMAT,
    OffscreenTarget,
};

use super::*;

const SIZE: u32 = 128;

/// A gray panel on the left half, and text, which exercises the glyph atlas.
const PAGE: &str = r#"<style>
body { margin: 0 }
#panel { width: 50%; height: 100%; position: absolute; background: #bcbcbc }
#label { position: absolute; left: 4px; top: 4px; font: 700 40px Archivo; color: #fff }
</style><div id="panel"><div id="label">III</div></div>"#;

/// sRGB-encoded half-bright linear light, the panel's color.
const ENCODED_GRAY: u8 = 0xbc;

fn gpu(backend: BackendPreference) -> Option<GpuContext> {
    match pollster::block_on(GpuContext::headless(backend)) {
        Ok(gpu) => Some(gpu),
        Err(error) => {
            eprintln!("skipping GPU test: {error}");
            None
        }
    }
}

/// Draw the page over an unlit target; returns its RGBA pixels.
fn draw(gpu: &GpuContext, display: DisplayOutput) -> Vec<u8> {
    let target = OffscreenTarget::new(gpu, SIZE, SIZE).expect("the target is supported");
    let mut layer = GameUiLayer::new(gpu, CAPTURE_FORMAT, display);
    let mut page = GamePage::open("page.html", |_| Ok::<_, String>(PAGE)).expect("the page opens");
    let viewport = Viewport {
        logical_size: Vec2::splat(SIZE as f32 * 0.5),
        scale_factor: 2.0,
    };
    let mut encoder = gpu.device().create_command_encoder(&Default::default());
    clear_interface(&mut encoder, target.view());
    layer.paint(gpu, &mut page, viewport, &mut encoder, target.view(), [SIZE, SIZE]);
    gpu.queue().submit([encoder.finish()]);
    target.read_rgba(gpu).expect("the target reads back")
}

fn red_at(pixels: &[u8], x: u32, y: u32) -> u8 {
    pixels[(((y * SIZE) + x) * 4) as usize]
}

fn assert_page(pixels: &[u8], panel: u8) {
    assert!(red_at(pixels, 50, 120).abs_diff(panel) <= 1, "the panel is {}", red_at(pixels, 50, 120));
    assert_eq!(red_at(pixels, 100, 64), 0, "the scene shows beside the page");
    assert!(pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[0] == 255), "the label draws");
}

#[test]
fn pages_draw_in_device_pixels_over_the_scene() {
    let Some(gpu) = gpu(BackendPreference::Auto) else {
        return;
    };
    assert_page(&draw(&gpu, DisplayOutput::STANDARD), ENCODED_GRAY);
}

/// The GL backend runs with WebGL 2's limits, so this covers the path without storage buffers that browsers take.
#[test]
fn pages_draw_within_webgl_2_limits() {
    let Some(gpu) = gpu(BackendPreference::WebGl) else {
        return;
    };
    assert_eq!(gpu.device().limits().max_storage_buffers_per_shader_stage, 0);
    assert_page(&draw(&gpu, DisplayOutput::STANDARD), ENCODED_GRAY);
}

/// The 8-bit target stands in for an scRGB surface: half-bright linear light is stored as half.
#[test]
fn pages_are_linear_light_on_extended_linear_outputs() {
    let Some(gpu) = gpu(BackendPreference::Auto) else {
        return;
    };
    let display = DisplayOutput::extended(OutputEncoding::ExtendedLinear, 1.0, 1.0);
    assert_page(&draw(&gpu, display), 128);
}
