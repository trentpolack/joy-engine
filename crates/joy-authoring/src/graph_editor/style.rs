// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Colors the editor's parts share: port and category colors that read on every theme.

use joy_core::color::Color;
use joy_node_graph::{
    NodeRegistry,
    ParamColor,
};
use joy_ui::theme::colors;

/// The color of wires and dots for a port type: the color the host registered, adjusted until it stands out from the
/// canvas.
pub(crate) fn port_color<T>(registry: &NodeRegistry<T>, port_type: &str) -> Color {
    let color = registry.port_type(port_type).map_or(0x99_99_99, |info| info.color);
    legible(Color::from_rgb_hex(color), 0.85, colors::canvas())
}

/// A host's category color for text (library headings, the inspector's eyebrow): as it is on the dark themes, deepened
/// on Light's cream.
pub(crate) fn text_color(color: Color) -> Color {
    legible(color, 1.0, colors::canvas())
}

/// `color` as it is if it stands out from `background` at `opacity` (3:1, what WCAG asks of graphics), or else
/// lightened (on a dark background) or deepened (on a light one), keeping its hue, until it does. Hosts pick port
/// colors for Joy's navy, where they already read; Light's cream would wash a pale one out.
pub(crate) fn legible(color: Color, opacity: f32, background: Color) -> Color {
    const MIN_CONTRAST: f32 = 3.0;
    let step = if luminance(background) > 0.5 { -0.02 } else { 0.02 };
    let (hue, saturation, mut lightness) = to_hsl(color);
    let mut adjusted = color;
    for _ in 0..50 {
        if contrast(adjusted, opacity, background) >= MIN_CONTRAST {
            break;
        }
        lightness = (lightness + step).clamp(0.0, 1.0);
        adjusted = from_hsl(hue, saturation, lightness);
    }
    adjusted
}

/// Hue (0…6, in sixths of the wheel), saturation and lightness, 0…1.
fn to_hsl(color: Color) -> (f32, f32, f32) {
    let Color {
        red: r,
        green: g,
        blue: b,
        ..
    } = color;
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

fn from_hsl(hue: f32, saturation: f32, lightness: f32) -> Color {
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
    Color::rgb(r + m, g + m, b + m)
}

/// WCAG relative luminance of an opaque color.
fn luminance(color: Color) -> f32 {
    let light = color.to_linear();
    (0.2126 * light.red) + (0.7152 * light.green) + (0.0722 * light.blue)
}

/// The contrast ratio of `color` at `opacity` over `background`, against `background`.
fn contrast(color: Color, opacity: f32, background: Color) -> f32 {
    let mix = |above: f32, below: f32| (above * opacity) + (below * (1.0 - opacity));
    let over = Color::rgb(
        mix(color.red, background.red),
        mix(color.green, background.green),
        mix(color.blue, background.blue),
    );
    let (x, y) = (luminance(over), luminance(background));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// A parameter color (sRGB, 0…1) for the page.
pub(crate) fn parameter_color(color: ParamColor) -> Color {
    Color::rgb(color[0] as f32, color[1] as f32, color[2] as f32)
}

#[cfg(test)]
#[path = "style.test.rs"]
mod tests;
