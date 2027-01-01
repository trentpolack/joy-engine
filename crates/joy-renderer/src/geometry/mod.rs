// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Immediate triangle builders for arcade and effect geometry.
//!
//! Each function appends non-indexed triangles to a caller-owned [`ColorVertex`] list in the caller's logical world
//! units, with straight-alpha RGBA colors. Angles are radians. The lists feed the scene renderer's transient triangles
//! ([`FrameInputs`](crate::FrameInputs)), which expect linear light; presentations that author palettes and baked face
//! shading in display (sRGB) values build in those values and decode the finished list with
//! [`decode_display_colors`]. Math runs in `f64` and rounds once per vertex.

pub mod celestial;
pub mod mechanical;

use std::f64::consts::{
    PI,
    TAU,
};

use serde::{
    Deserialize,
    Serialize,
};

use crate::ColorVertex;
use joy_core::LinearColor;
use joy_core::color::srgb_to_linear;
use joy_core::math::{
    DVec3,
    deterministic,
};

/// One flat-shaded triangle of a [`ShadedShape`]: three corners and a brightness multiplier baked from its facing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShadedTriangle {
    /// Corners in the shape's local units, Z up out of the play plane.
    pub corners: [DVec3; 3],

    /// Multiplies the color the triangle draws with; may exceed one.
    pub shade: f64,
}

/// A named list of flat-shaded triangles for arcade presentation, drawn with [`add_shaded_shape`].
///
/// Unlike a [`Mesh`](joy_render_types::Mesh), a shape carries no attributes or materials: its lighting is baked into
/// each triangle's shade, so arcade games can draw imported models as stylized, fixed-light silhouettes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShadedShape {
    /// Shape name for diagnostics.
    pub name: String,

    /// The triangles, in drawing order.
    pub triangles: Vec<ShadedTriangle>,
}

/// Append one vertex at `(x, y, z)`.
fn push(vertices: &mut Vec<ColorVertex>, x: f64, y: f64, z: f64, color: LinearColor) {
    vertices.push(ColorVertex {
        position: [x as f32, y as f32, z as f32],
        color: color.to_array(),
    });
}

/// Decode every vertex color of `vertices` from display (sRGB-encoded) values to the linear light the renderer blends,
/// in place; alpha is unchanged.
///
/// RGB follows the exact sRGB curve, continued past one and mirrored below zero, so shading multipliers that brighten a
/// face beyond its palette color keep their effect. Decode the finished list rather than each palette entry: arcade
/// palettes and the shades [`add_shaded_shape`] bakes are display-space multiplications, and decoding afterwards keeps
/// them as authored. Consecutive vertices usually share a color (a triangle, a fan), so each distinct run decodes once.
pub fn decode_display_colors(vertices: &mut [ColorVertex]) {
    let mut previous: Option<([f32; 3], [f32; 3])> = None;
    for vertex in vertices {
        let display = [vertex.color[0], vertex.color[1], vertex.color[2]];
        let linear = match previous {
            Some((encoded, decoded)) if encoded == display => decoded,
            _ => {
                let decoded = display.map(|channel| srgb_to_linear(f64::from(channel)) as f32);
                previous = Some((display, decoded));
                decoded
            }
        };
        vertex.color[..3].copy_from_slice(&linear);
    }
}

/// Append an equilateral triangle whose corners lie `radius` from its center.
pub fn add_triangle(
    vertices: &mut Vec<ColorVertex>,
    x: f32,
    y: f32,
    radius: f32,
    color: LinearColor,
    rotation: f32,
    z: f32,
) {
    let (x, y, radius, rotation, z) =
        (f64::from(x), f64::from(y), f64::from(radius), f64::from(rotation), f64::from(z));

    for index in 0..3 {
        let angle = rotation + ((f64::from(index) * TAU) / 3.0);
        push(vertices, x + (deterministic::cos(angle) * radius), y + (deterministic::sin(angle) * radius), z, color);
    }
}

/// Append a square as two triangles. `radius` reaches a corner, not an edge; a rotation of π/4 is axis-aligned.
pub fn add_quad(
    vertices: &mut Vec<ColorVertex>,
    x: f32,
    y: f32,
    radius: f32,
    color: LinearColor,
    rotation: f32,
    z: f32,
) {
    let (x, y, radius, rotation, z) =
        (f64::from(x), f64::from(y), f64::from(radius), f64::from(rotation), f64::from(z));
    let corner = |index: u32| {
        let angle = rotation + ((f64::from(index) * TAU) / 4.0);
        (x + (deterministic::cos(angle) * radius), y + (deterministic::sin(angle) * radius))
    };

    for index in [0, 1, 2, 0, 2, 3] {
        let (corner_x, corner_y) = corner(index);
        push(vertices, corner_x, corner_y, z, color);
    }
}

/// Append a triangle fan approximating a filled circle with `segments` slices.
pub fn add_circle(
    vertices: &mut Vec<ColorVertex>,
    x: f32,
    y: f32,
    radius: f32,
    color: LinearColor,
    segments: u32,
    z: f32,
) {
    let (x, y, radius, z) = (f64::from(x), f64::from(y), f64::from(radius), f64::from(z));
    let segments_f = f64::from(segments);

    for index in 0..segments {
        let first = (f64::from(index) / segments_f) * TAU;
        let second = (f64::from(index + 1) / segments_f) * TAU;
        push(vertices, x, y, z, color);
        push(vertices, x + (deterministic::cos(first) * radius), y + (deterministic::sin(first) * radius), z, color);
        push(vertices, x + (deterministic::cos(second) * radius), y + (deterministic::sin(second) * radius), z, color);
    }
}

/// Append a flat-shaded shape scaled, rotated about Z, and offset to `(x, y, z)`. Each triangle's shade multiplies the
/// color's RGB, which may exceed one in the HDR scene (clipping channels separately would shift hue); alpha is
/// unchanged.
#[allow(clippy::too_many_arguments)] // Games call every builder with positional shape values.
pub fn add_shaded_shape(
    vertices: &mut Vec<ColorVertex>,
    shape: &ShadedShape,
    x: f32,
    y: f32,
    scale: f32,
    rotation: f32,
    color: LinearColor,
    z: f32,
) {
    let (x, y, scale, rotation, z) = (f64::from(x), f64::from(y), f64::from(scale), f64::from(rotation), f64::from(z));
    let (sine, cosine) = deterministic::sin_cos(rotation);
    for triangle in &shape.triangles {
        let channel = |value: f32| (f64::from(value) * triangle.shade) as f32;
        let shaded = LinearColor::new(channel(color.red), channel(color.green), channel(color.blue), color.alpha);
        for corner in &triangle.corners {
            let local_x = corner.x * scale;
            let local_y = corner.y * scale;
            push(
                vertices,
                x + (local_x * cosine) - (local_y * sine),
                y + (local_x * sine) + (local_y * cosine),
                z + (corner.z * scale),
                shaded,
            );
        }
    }
}

/// Append a regular polygon with `sides` equal radial samples.
#[allow(clippy::too_many_arguments)] // Games call every builder with positional shape values.
pub fn add_polygon(
    vertices: &mut Vec<ColorVertex>,
    x: f32,
    y: f32,
    radius: f32,
    color: LinearColor,
    sides: usize,
    rotation: f32,
    z: f32,
) {
    add_radial_polygon(vertices, x, y, radius, color, &vec![1.0; sides], rotation, z);
}

/// Append a triangle fan from evenly spaced radial multipliers; a sample of 1 lies at `radius`.
#[allow(clippy::too_many_arguments)] // Games call every builder with positional shape values.
pub fn add_radial_polygon(
    vertices: &mut Vec<ColorVertex>,
    x: f32,
    y: f32,
    radius: f32,
    color: LinearColor,
    shape: &[f32],
    rotation: f32,
    z: f32,
) {
    add_gradient_radial_polygon(vertices, x, y, radius, color, color, shape, rotation, z);
}

/// Append an irregular triangle fan whose center and edge colors interpolate into a soft radial falloff.
#[allow(clippy::too_many_arguments)] // Games call every builder with positional shape values.
pub fn add_gradient_radial_polygon(
    vertices: &mut Vec<ColorVertex>,
    x: f32,
    y: f32,
    radius: f32,
    center_color: LinearColor,
    edge_color: LinearColor,
    shape: &[f32],
    rotation: f32,
    z: f32,
) {
    let (x, y, radius, rotation, z) =
        (f64::from(x), f64::from(y), f64::from(radius), f64::from(rotation), f64::from(z));
    let count = shape.len();
    for index in 0..count {
        let first_angle = rotation + (((index as f64) / (count as f64)) * PI * 2.0);
        let second_angle = rotation + ((((index + 1) as f64) / (count as f64)) * PI * 2.0);
        let first = f64::from(shape[index]);
        let second = f64::from(shape[(index + 1) % count]);
        push(vertices, x, y, z, center_color);
        push(
            vertices,
            x + (deterministic::cos(first_angle) * radius * first),
            y + (deterministic::sin(first_angle) * radius * first),
            z,
            edge_color,
        );
        push(
            vertices,
            x + (deterministic::cos(second_angle) * radius * second),
            y + (deterministic::sin(second_angle) * radius * second),
            z,
            edge_color,
        );
    }
}

/// Append an annulus as two triangles per segment. `width` is the half thickness; the inner radius clamps to zero.
#[allow(clippy::too_many_arguments)] // Games call every builder with positional shape values.
pub fn add_ring(
    vertices: &mut Vec<ColorVertex>,
    x: f32,
    y: f32,
    radius: f32,
    width: f32,
    color: LinearColor,
    segments: u32,
    z: f32,
) {
    let (x, y, radius, width, z) = (f64::from(x), f64::from(y), f64::from(radius), f64::from(width), f64::from(z));

    let inner = (radius - width).max(0.0);
    let outer = radius + width;
    for index in 0..segments {
        let first = (f64::from(index) / f64::from(segments)) * PI * 2.0;
        let second = (f64::from(index + 1) / f64::from(segments)) * PI * 2.0;
        let corners = [(inner, first), (outer, first), (outer, second), (inner, second)];
        for corner in [0, 1, 2, 0, 2, 3] {
            let (corner_radius, angle) = corners[corner];
            push(
                vertices,
                x + (deterministic::cos(angle) * corner_radius),
                y + (deterministic::sin(angle) * corner_radius),
                z,
                color,
            );
        }
    }
}

/// A flat ring on a Y-up ground plane: selection circles, targeting rings, blob shadows, and area markers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundRing {
    /// Center in world meters; the ring lies in the horizontal plane at `center.y`.
    pub center: DVec3,
    /// Outer radius in meters.
    pub radius: f64,
    /// Band width inward from the outer radius in meters; a width at least the radius fills a disc.
    pub width: f64,
    /// Segments around the ring (more for large rings near the camera).
    pub segments: u32,
}

/// Append a [`GroundRing`] in the XZ plane as two triangles per segment, colored with straight-alpha linear `rgba`.
pub fn append_ground_ring(vertices: &mut Vec<ColorVertex>, ring: &GroundRing, rgba: [f32; 4]) {
    let inner = (ring.radius - ring.width).max(0.0);
    let center = ring.center;
    for index in 0..ring.segments {
        let first = (f64::from(index) / f64::from(ring.segments)) * PI * 2.0;
        let second = (f64::from(index + 1) / f64::from(ring.segments)) * PI * 2.0;
        let corners = [
            [
                center.x + (deterministic::cos(first) * ring.radius),
                center.z + (deterministic::sin(first) * ring.radius),
            ],
            [
                center.x + (deterministic::cos(second) * ring.radius),
                center.z + (deterministic::sin(second) * ring.radius),
            ],
            [center.x + (deterministic::cos(second) * inner), center.z + (deterministic::sin(second) * inner)],
            [center.x + (deterministic::cos(first) * inner), center.z + (deterministic::sin(first) * inner)],
        ];
        for corner in [0, 1, 2, 0, 2, 3] {
            let [x, z] = corners[corner];
            vertices.push(ColorVertex {
                position: [x as f32, center.y as f32, z as f32],
                color: rgba,
            });
        }
    }
}

/// Append a butt-ended segment from `a` to `b` as two triangles; `width` is the full thickness.
#[allow(clippy::too_many_arguments)] // Games call every builder with positional shape values.
pub fn add_line(
    vertices: &mut Vec<ColorVertex>,
    ax: f32,
    ay: f32,
    bx: f32,
    by: f32,
    width: f32,
    color: LinearColor,
    z: f32,
) {
    let (ax, ay, bx, by, width, z) =
        (f64::from(ax), f64::from(ay), f64::from(bx), f64::from(by), f64::from(width), f64::from(z));

    let angle = deterministic::atan2(by - ay, bx - ax) + (PI / 2.0);
    let offset_x = (deterministic::cos(angle) * width) / 2.0;
    let offset_y = (deterministic::sin(angle) * width) / 2.0;
    let corners = [
        (ax - offset_x, ay - offset_y),
        (ax + offset_x, ay + offset_y),
        (bx + offset_x, by + offset_y),
        (bx - offset_x, by - offset_y),
    ];

    for corner in [0, 1, 2, 0, 2, 3] {
        let (corner_x, corner_y) = corners[corner];
        push(vertices, corner_x, corner_y, z, color);
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
