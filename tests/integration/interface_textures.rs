// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Interface images a tool drops in the frame that draws them: the frame still draws, and the image goes afterward.

use joy_engine::egui;
use joy_engine::{
    App,
    AppResult,
    Frame,
    HeadlessOptions,
    HeadlessShell,
    RenderTarget,
};

/// Draws a fresh image every frame and lets go of it at once.
struct Flicker;

impl App for Flicker {
    fn render(&mut self, _frame: &mut Frame<'_>, _target: &mut RenderTarget<'_>) -> AppResult {
        Ok(())
    }

    fn ui(&mut self, context: &egui::Context, _frame: &mut Frame<'_>) {
        let image = egui::ColorImage::filled([4, 4], egui::Color32::RED);
        let texture = context.load_texture("flicker", image, egui::TextureOptions::NEAREST);
        let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        context.debug_painter().image(texture.id(), context.content_rect(), whole, egui::Color32::WHITE);
    }
}

#[test]
fn an_image_dropped_in_the_frame_that_draws_it_is_still_drawn() {
    let options = HeadlessOptions {
        width: 32,
        height: 32,
        ..HeadlessOptions::default()
    };
    let Some(mut shell) = HeadlessShell::new_or_skip(options) else { return };
    shell.start(&mut Flicker).expect("the app starts");
    for _ in 0..3 {
        shell.step_with_ui(&mut Flicker, egui::RawInput::default()).expect("the frame runs");
        let pixels = shell.capture().expect("the frame reads back");
        let center = ((16 * 32) + 16) * 4;
        assert_eq!(pixels[center..center + 3], [255, 0, 0]);
    }
}
