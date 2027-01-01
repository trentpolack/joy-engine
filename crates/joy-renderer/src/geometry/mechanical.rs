// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Lofted shells and lathed machinery for procedural vehicles, props, and authoring previews.

use crate::SurfaceVertex;
use joy_core::LinearColor;
use joy_core::math::{
    Quat,
    Vec2,
    Vec3,
};

/// One transverse section of a closed loft, in local metres.
#[derive(Clone, Copy, Debug)]
pub struct LoftSection {
    /// Offset of this section. Successive sections advance along local +Z.
    pub center: Vec3,
    /// Positive X and Y half-extents of the rounded cross-section.
    pub radii: Vec2,
}

/// Join 2–64 offset sections into a capped, rounded shell. The caller owns
/// the triangle buffer. Normals follow both the changing radii and center line,
/// with a hard break at each cap. UVs use the widest section's approximate
/// perimeter and axial distance in metres, so the seams align along the loft.
///
/// Supply 4–96 segments, a world-space origin, a unit rotation, and linear
/// color. Coordinates are bounded to ±1,000,000 m, radii and axial steps to
/// at least 0.0001 m. Invalid input returns false and leaves the buffer intact.
pub fn append_lofted_surface(
    out: &mut Vec<SurfaceVertex>,
    sections: &[LoftSection],
    segments: usize,
    origin: Vec3,
    rotation: Quat,
    color: LinearColor,
) -> bool {
    if !(2..=64).contains(&sections.len())
        || !(4..=96).contains(&segments)
        || !origin.is_finite()
        || !rotation.is_normalized()
        || color.to_array().iter().any(|c| !c.is_finite())
        || sections.iter().any(|section| {
            !section.center.is_finite()
                || section.center.abs().max_element() > 1.0e6
                || !section.radii.is_finite()
                || section.radii.min_element() < 0.0001
                || section.radii.max_element() > 1.0e6
        })
        || sections.windows(2).any(|pair| pair[1].center.z - pair[0].center.z < 0.0001)
    {
        return false;
    }

    let last = sections.len() - 1;
    let perimeter = sections.iter().map(|s| (s.radii.x + s.radii.y) * 3.45).fold(0.0, f32::max);
    let vertex = |point: Vec3, normal: Vec3, uv: Vec2| SurfaceVertex {
        position: (origin + rotation * point).to_array(),
        normal: (rotation * normal).to_array(),
        color: color.to_array(),
        uv: uv.to_array(),
    };

    // Flatten the crown and sides of an ellipse without singular derivatives
    // on the axes. Reuse the first angle at the texture seam for exact closure.
    let column = |index: usize, row: usize| {
        let angle = (index % segments) as f32 * std::f32::consts::TAU / segments as f32;
        let (y, x) = angle.sin_cos();
        let shape = Vec2::new(x * (1.0 + 0.34 * y * y), y * (1.0 + 0.34 * x * x));
        let tangent = Vec2::new(-y * (1.34 - 1.02 * x * x), x * (1.34 - 1.02 * y * y));
        let section = sections[row];
        let offset = (section.radii * shape).extend(0.0);
        let point = section.center + offset;
        let delta = |a: LoftSection, b: LoftSection| {
            ((b.center - a.center) + ((b.radii - a.radii) * shape).extend(0.0)).normalize()
        };
        let before = row.saturating_sub(1);
        let after = (row + 1).min(last);
        let previous = delta(sections[before], sections[before + 1]);
        let next = delta(sections[after - 1], sections[after]);
        let normal = (tangent * section.radii).extend(0.0).cross(previous + next).normalize();
        let uv = Vec2::new(perimeter * index as f32 / segments as f32, section.center.z);
        vertex(point, normal, uv)
    };
    let mut ring = [column(0, 0); 97];
    for (row, section) in sections.iter().enumerate() {
        let mut left = column(0, row);
        let mut above_left = ring[0];
        ring[0] = left;
        for (i, above) in ring.iter_mut().enumerate().take(segments + 1).skip(1) {
            let right = column(i, row);
            if row != 0 {
                out.extend([above_left, *above, right, above_left, right, left]);
            }
            if row == 0 || row == last {
                let normal = if row == 0 { Vec3::NEG_Z } else { Vec3::Z };
                let hub = vertex(section.center, normal, Vec2::ZERO);
                let cap = |mut rim: SurfaceVertex| {
                    rim.normal = hub.normal;
                    rim.uv = (rotation.conjugate() * (Vec3::from(rim.position) - Vec3::from(hub.position)))
                        .truncate()
                        .to_array();
                    rim
                };
                if row == 0 {
                    out.extend([hub, cap(right), cap(left)]);
                } else {
                    out.extend([hub, cap(left), cap(right)]);
                }
            }
            above_left = *above;
            *above = right;
            left = right;
        }
    }
    true
}

/// Append a surface of revolution around local +Z, transformed into world space.
/// Profile points are `(radius, axial_distance)` in metres, ordered along the
/// outside then back along the inside for hollow bells. Radius-zero endpoints
/// close a solid. Adjacent profile spans keep their hard crease; azimuthal normals
/// are smooth. UVs measure circumference and profile travel in metres.
///
/// Returns false without mutation for invalid input. Profiles are bounded to
/// 2–128 points and rings to 3–96 segments. The caller owns and reuses `out`.
pub fn append_revolved_surface(
    out: &mut Vec<SurfaceVertex>,
    profile: &[Vec2],
    segments: usize,
    center: Vec3,
    rotation: Quat,
    color: LinearColor,
) -> bool {
    if !(2..=128).contains(&profile.len())
        || !(3..=96).contains(&segments)
        || !center.is_finite()
        || !rotation.is_finite()
        || !rotation.is_normalized()
        || profile.iter().any(|p| !p.is_finite() || p.x < 0.0 || p.abs().max_element() > 1.0e6)
        || color.to_array().iter().any(|v| !v.is_finite())
    {
        return false;
    }
    let mut travel = 0.0;
    for pair in profile.windows(2) {
        let delta = pair[1] - pair[0];
        let length = delta.length();
        if length < 0.00001 {
            continue;
        }
        let slope = Vec2::new(delta.y, -delta.x) / length;
        let vertex = |point: Vec2, index: usize, v: f32| {
            let angle = index as f32 / segments as f32 * std::f32::consts::TAU;
            let (sin, cos) = angle.sin_cos();
            SurfaceVertex {
                position: (center + rotation * Vec3::new(point.x * cos, point.x * sin, point.y)).to_array(),
                normal: (rotation * Vec3::new(slope.x * cos, slope.x * sin, slope.y)).to_array(),
                color: color.to_array(),
                uv: [angle * pair[0].x.max(pair[1].x), v],
            }
        };
        for index in 0..segments {
            let a = vertex(pair[0], index, travel);
            let b = vertex(pair[0], index + 1, travel);
            let c = vertex(pair[1], index + 1, travel + length);
            let d = vertex(pair[1], index, travel + length);
            out.extend([a, b, c, a, c, d]);
        }
        travel += length;
    }
    true
}

#[cfg(test)]
#[path = "mechanical.test.rs"]
mod tests;
