// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Drawing helpers the editor's widgets share: port colors that read on every theme, ramps, numbers and fonts.

use egui::{
    Color32,
    FontId,
    Painter,
    Rect,
    pos2,
};

use joy_node_graph::{
    NodeRegistry,
    ParamColor,
    RampStop,
    sample_ramp,
};
use joy_ui::theme::{
    active_palette,
    colors,
    text_styles,
};

/// Opacity of hints against muted text.
const FAINT_OPACITY: f32 = 0.75;

/// Opacity of the shadow under nodes.
const SHADOW_OPACITY: f32 = 0.35;

/// An opaque color from a `0xRRGGBB` number, as hosts register port colors.
pub(crate) fn hex(rgb: u32) -> Color32 {
    let [_, red, green, blue] = rgb.to_be_bytes();
    Color32::from_rgb(red, green, blue)
}

/// `color` with its opacity scaled by `opacity` (0…1).
pub(crate) fn with_opacity(color: Color32, opacity: f32) -> Color32 {
    let [red, green, blue, alpha] = color.to_srgba_unmultiplied();
    let alpha = (f32::from(alpha) * opacity.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_unmultiplied(red, green, blue, alpha)
}

/// A veil over the canvas for grids and guides: white on the dark palettes, black on the light one.
pub(crate) fn tint(opacity: f32) -> Color32 {
    let base = if active_palette().dark { Color32::WHITE } else { Color32::BLACK };
    with_opacity(base, opacity)
}

/// Hints and placeholders: a step quieter than muted text.
pub(crate) fn faint() -> Color32 {
    with_opacity(colors::muted(), FAINT_OPACITY)
}

/// The shadow under a node.
pub(crate) fn shadow() -> Color32 {
    with_opacity(Color32::BLACK, SHADOW_OPACITY)
}

/// The color of wires and dots for a port type: the color the host registered, adjusted until it stands out from the
/// canvas.
pub(crate) fn port_color<T>(registry: &NodeRegistry<T>, port_type: &str) -> Color32 {
    let color = registry.port_type(port_type).map_or(0x99_99_99, |info| info.color);
    legible(hex(color), 0.85, colors::canvas())
}

/// A host's category color for text (library headings, the inspector's eyebrow): as it is on the dark themes, deepened
/// on Light's cream.
pub(crate) fn text_color(color: Color32) -> Color32 {
    legible(color, 1.0, colors::canvas())
}

/// `color` as it is if it stands out from `background` at `opacity` (3:1, what WCAG asks of graphics), or else
/// lightened (on a dark background) or deepened (on a light one), keeping its hue, until it does. Hosts pick port
/// colors for Joy's navy, where they already read; Light's cream would wash a pale one out.
pub(crate) fn legible(color: Color32, opacity: f32, background: Color32) -> Color32 {
    const MIN_CONTRAST: f32 = 3.0;
    let step = if luminance(background) > 0.5 { -0.02 } else { 0.02 };
    let (hue, saturation, mut lightness) = to_hsl(color);
    let mut adjusted = color;
    for _ in 0..50 {
        if contrast(with_opacity(adjusted, opacity), background) >= MIN_CONTRAST {
            break;
        }
        lightness = (lightness + step).clamp(0.0, 1.0);
        adjusted = from_hsl(hue, saturation, lightness);
    }
    adjusted
}

/// Hue (0…6, in sixths of the wheel), saturation and lightness, 0…1.
fn to_hsl(color: Color32) -> (f32, f32, f32) {
    let [r, g, b, _] = color.to_srgba_unmultiplied().map(|c| f32::from(c) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let lightness = (max + min) / 2.0;
    let chroma = max - min;
    if chroma == 0.0 {
        return (0.0, 0.0, lightness);
    }
    let saturation = chroma / (1.0 - (2.0 * lightness - 1.0).abs());
    let hue = if max == r {
        ((g - b) / chroma).rem_euclid(6.0)
    } else if max == g {
        (b - r) / chroma + 2.0
    } else {
        (r - g) / chroma + 4.0
    };
    (hue, saturation, lightness)
}

fn from_hsl(hue: f32, saturation: f32, lightness: f32) -> Color32 {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let x = chroma * (1.0 - (hue.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match hue as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = lightness - chroma / 2.0;
    let byte = |c: f32| ((c + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(byte(r), byte(g), byte(b))
}

/// WCAG relative luminance of an opaque color.
fn luminance(color: Color32) -> f32 {
    let channel = |c: u8| {
        let c = f32::from(c) / 255.0;
        if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

/// The contrast ratio of `color` (composited over `background`) against `background`.
fn contrast(color: Color32, background: Color32) -> f32 {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    let [br, bg, bb, _] = background.to_srgba_unmultiplied();
    let a = f32::from(a) / 255.0;
    let mix = |c: u8, b: u8| (f32::from(c) * a + f32::from(b) * (1.0 - a)).round() as u8;
    let over = Color32::from_rgb(mix(r, br), mix(g, bg), mix(b, bb));
    let (x, y) = (luminance(over), luminance(background));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// A parameter color (sRGB, 0…1) as egui's, each channel rounded to the nearest of 0…255 (halves up, as JavaScript's
/// `Math.round`).
pub(crate) fn color32(color: ParamColor) -> Color32 {
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(byte(color[0]), byte(color[1]), byte(color[2]))
}

/// An egui color as a parameter color.
pub(crate) fn param_color(color: [u8; 3]) -> ParamColor {
    color.map(|c| f64::from(c) / 255.0)
}

/// The ramp as a horizontal gradient, linear between stops like [`sample_ramp`].
pub(crate) fn paint_ramp(painter: &Painter, rect: Rect, stops: &[RampStop]) {
    if stops.is_empty() {
        return;
    }
    let mut sorted = stops.to_vec();
    sorted.sort_by(|a, b| a.position.total_cmp(&b.position));
    let mut columns: Vec<(f32, Color32)> = vec![(0.0, color32(sample_ramp(&sorted, 0.0)))];
    for stop in &sorted {
        let t = stop.position.clamp(0.0, 1.0) as f32;
        columns.push((t, color32(stop.color)));
    }
    columns.push((1.0, color32(sample_ramp(&sorted, 1.0))));
    let mut mesh = egui::Mesh::default();
    for (t, color) in &columns {
        let x = rect.left() + rect.width() * t;
        mesh.colored_vertex(pos2(x, rect.top()), *color);
        mesh.colored_vertex(pos2(x, rect.bottom()), *color);
    }
    for i in 0..columns.len() as u32 - 1 {
        let base = i * 2;
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base + 1, base + 2, base + 3);
    }
    painter.add(mesh);
}

/// Regular text at a size.
pub(crate) fn body(size: f32) -> FontId {
    FontId::proportional(size)
}

/// Emphasized text at a size, in the engine's bold face.
pub(crate) fn strong(size: f32) -> FontId {
    FontId::new(size, text_styles::strong_family())
}

#[cfg(test)]
#[path = "style.test.rs"]
mod tests;
