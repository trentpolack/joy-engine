// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The shapes a material is previewed on: built here rather than from FORM so their texture coordinates repeat whole tiles
//! and their vertices can follow the material's heights.

use joy_engine::math::{
    Vec2,
    Vec3,
};
use joy_engine::render_types::Mesh;
use std::f32::consts::PI;

/// The shapes a material is shown on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PreviewShape {
    #[default]
    Sphere,
    Cube,
    Plane,
    Cylinder,
}

impl PreviewShape {
    pub const ALL: [PreviewShape; 4] =
        [PreviewShape::Sphere, PreviewShape::Cube, PreviewShape::Plane, PreviewShape::Cylinder];

    pub fn id(self) -> &'static str {
        match self {
            PreviewShape::Sphere => "sphere",
            PreviewShape::Cube => "cube",
            PreviewShape::Plane => "plane",
            PreviewShape::Cylinder => "cylinder",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            PreviewShape::Sphere => "Sphere",
            PreviewShape::Cube => "Rounded cube",
            PreviewShape::Plane => "Plane",
            PreviewShape::Cylinder => "Cylinder",
        }
    }

    pub fn from_id(id: &str) -> Option<PreviewShape> {
        PreviewShape::ALL.into_iter().find(|shape| shape.id() == id)
    }

    /// World size of one UV tile, so displacement matches the normal map's relief (relief is a fraction of the tile).
    pub fn tile_world_size(self) -> f32 {
        match self {
            PreviewShape::Sphere => PI,
            PreviewShape::Cube => 1.3,
            PreviewShape::Plane => 2.4,
            PreviewShape::Cylinder => PI * 0.75,
        }
    }
}

/// Heights from 0 to 1 (0.5 is the surface), rows top first.
#[derive(Clone, Debug, PartialEq)]
pub struct HeightMap {
    pub width: u32,
    pub height: u32,
    pub values: Vec<f32>,
}

impl HeightMap {
    /// Bilinear and wrapping, at texture coordinates in tiles.
    fn sample(&self, u: f32, v: f32) -> f32 {
        let (width, height) = (self.width.max(1) as i64, self.height.max(1) as i64);
        if self.values.len() != (width * height) as usize {
            return 0.5;
        }
        let x = u * width as f32 - 0.5;
        let y = v * height as f32 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let at = |x: i64, y: i64| self.values[(y.rem_euclid(height) * width + x.rem_euclid(width)) as usize];
        let (x0, y0) = (x0 as i64, y0 as i64);
        let top = at(x0, y0) * (1.0 - fx) + at(x0 + 1, y0) * fx;
        let bottom = at(x0, y0 + 1) * (1.0 - fx) + at(x0 + 1, y0 + 1) * fx;
        top * (1.0 - fy) + bottom * fy
    }
}

/// How far a height pushes the surface out: the material's heights and its relief in world units.
pub struct Displacement<'a> {
    pub heights: &'a HeightMap,
    pub relief: f32,
}

/// `shape` with `tiling` repeats across one UV unit, pushed out by `displacement` when there is one.
pub fn shape_mesh(shape: PreviewShape, tiling: f32, displacement: Option<Displacement<'_>>) -> Mesh {
    let detail = if displacement.is_some() { Detail::Displaced } else { Detail::Smooth };
    let geometry = create_geometry(shape, detail);
    let scale = geometry.uv_scale * tiling;
    let uvs: Vec<Vec2> = geometry.uvs.iter().map(|uv| *uv * scale).collect();
    let positions = geometry
        .positions
        .iter()
        .zip(&geometry.normals)
        .zip(&uvs)
        .map(|((position, normal), uv)| {
            let offset = displacement.as_ref().map_or(0.0, |displacement| {
                // Half height is the surface itself.
                (displacement.heights.sample(uv.x, uv.y) - 0.5) * displacement.relief
            });
            (*position + (*normal * offset)).as_dvec3()
        })
        .collect();
    Mesh {
        normals: Some(geometry.normals),
        uvs: Some(uvs),
        ..Mesh::new(positions, geometry.indices)
    }
}

/// How finely a shape is tessellated: enough to look round, or enough to show displacement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Detail {
    Smooth,
    Displaced,
}

/// A shape, Y-up and about one unit across, with UVs laid out the way the engine's FORM primitives lay them out: (0, 0)
/// is the image's top-left, one tile per face (cube, plane) or around the shape (sphere, cylinder). `uv_scale` is how
/// many tiles one UV unit shows for a similar texel density across shapes (a sphere wraps twice around, for example).
struct Geometry {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    uvs: Vec<Vec2>,
    indices: Vec<u32>,
    uv_scale: Vec2,
}

impl Geometry {
    fn new(uv_scale: [f32; 2]) -> Self {
        Geometry {
            positions: Vec::new(),
            normals: Vec::new(),
            uvs: Vec::new(),
            indices: Vec::new(),
            uv_scale: Vec2::from(uv_scale),
        }
    }

    fn vertex(&mut self, position: [f32; 3], normal: [f32; 3], uv: [f32; 2]) {
        self.positions.push(Vec3::from(position));
        self.normals.push(Vec3::from(normal));
        self.uvs.push(Vec2::from(uv));
    }

    fn vertex_count(&self) -> u32 {
        self.positions.len() as u32
    }

    /// Two triangles per grid cell, counter-clockwise seen from outside.
    fn grid(&mut self, base: u32, columns: u32, rows: u32) {
        let stride = columns + 1;
        for row in 0..rows {
            for column in 0..columns {
                let a = base + row * stride + column;
                let (b, c) = (a + 1, a + stride);
                self.indices.extend_from_slice(&[a, c, b, b, c, c + 1]);
            }
        }
    }
}

fn create_geometry(shape: PreviewShape, detail: Detail) -> Geometry {
    let dense = detail == Detail::Displaced;
    match shape {
        PreviewShape::Cube => rounded_cube(1.3, 0.12, if dense { 48 } else { 24 }),
        PreviewShape::Plane => plane(2.4, if dense { 160 } else { 1 }),
        PreviewShape::Cylinder => cylinder(0.75, 1.7, if dense { 160 } else { 96 }, if dense { 96 } else { 1 }),
        PreviewShape::Sphere => sphere(1.0, if dense { 192 } else { 96 }, if dense { 96 } else { 48 }),
    }
}

fn sphere(radius: f32, columns: u32, rows: u32) -> Geometry {
    let mut geometry = Geometry::new([2.0, 1.0]);
    for row in 0..=rows {
        let v = row as f32 / rows as f32;
        let theta = v * PI;
        for column in 0..=columns {
            let u = column as f32 / columns as f32;
            let phi = u * PI * 2.0;
            let normal = [theta.sin() * phi.sin(), theta.cos(), theta.sin() * phi.cos()];
            geometry.vertex(normal.map(|value| value * radius), normal, [u, v]);
        }
    }
    geometry.grid(0, columns, rows);
    geometry
}

fn plane(size: f32, divisions: u32) -> Geometry {
    let mut geometry = Geometry::new([1.0, 1.0]);
    for row in 0..=divisions {
        let v = row as f32 / divisions as f32;
        for column in 0..=divisions {
            let u = column as f32 / divisions as f32;
            geometry.vertex([(u - 0.5) * size, 0.0, (v - 0.5) * size], [0.0, 1.0, 0.0], [u, v]);
        }
    }
    geometry.grid(0, divisions, divisions);
    geometry
}

fn cylinder(radius: f32, height: f32, columns: u32, rows: u32) -> Geometry {
    let mut geometry = Geometry::new([1.0, 1.0]);
    // Side: UV wraps twice around; v runs top to bottom.
    for row in 0..=rows {
        let v = row as f32 / rows as f32;
        for column in 0..=columns {
            let u = column as f32 / columns as f32;
            let phi = u * PI * 2.0;
            let (x, z) = (phi.sin(), phi.cos());
            geometry.vertex(
                [x * radius, (0.5 - v) * height, z * radius],
                [x, 0.0, z],
                [u * 2.0, v * (height / (PI * radius))],
            );
        }
    }
    geometry.grid(0, columns, rows);
    // Caps: planar UVs.
    for top in [true, false] {
        let y = if top { height / 2.0 } else { -height / 2.0 };
        let normal = [0.0, if top { 1.0 } else { -1.0 }, 0.0];
        let center = geometry.vertex_count();
        geometry.vertex([0.0, y, 0.0], normal, [0.5, 0.5]);
        for column in 0..=columns {
            let phi = (column as f32 / columns as f32) * PI * 2.0;
            let (x, z) = (phi.sin(), phi.cos());
            let v = 0.5 + if top { z } else { -z } * 0.5;
            geometry.vertex([x * radius, y, z * radius], normal, [0.5 + x * 0.5, v]);
        }
        for column in 0..columns {
            let a = center + 1 + column;
            let triangle = if top { [center, a, a + 1] } else { [center, a + 1, a] };
            geometry.indices.extend_from_slice(&triangle);
        }
    }
    geometry
}

/// A cube with rounded edges: each face is a grid whose points are pulled onto a rounded box (an inner box plus a
/// sphere of `radius`), with one UV tile per face.
fn rounded_cube(size: f32, radius: f32, divisions: u32) -> Geometry {
    let mut geometry = Geometry::new([1.0, 1.0]);
    let half = size / 2.0;
    let inner = half - radius;
    // Face frames: normal, then the directions u and v run along.
    let faces: [[[f32; 3]; 3]; 6] = [
        [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]],
        [[0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]],
        [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, -1.0, 0.0]],
        [[-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
        [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
    ];
    for [normal, u_axis, v_axis] in faces {
        let base = geometry.vertex_count();
        for row in 0..=divisions {
            let v = row as f32 / divisions as f32;
            for column in 0..=divisions {
                let u = column as f32 / divisions as f32;
                let point: [f32; 3] = std::array::from_fn(|axis| {
                    normal[axis] * half + u_axis[axis] * (u - 0.5) * size + v_axis[axis] * (v - 0.5) * size
                });
                let clamped = point.map(|value| value.clamp(-inner, inner));
                let offset = Vec3::from(point) - Vec3::from(clamped);
                let direction = if offset.length() == 0.0 { offset } else { offset.normalize() };
                let position = Vec3::from(clamped) + direction * radius;
                geometry.vertex(position.to_array(), direction.to_array(), [u, v]);
            }
        }
        geometry.grid(base, divisions, divisions);
    }
    geometry
}

#[cfg(test)]
#[path = "shapes.test.rs"]
mod tests;
