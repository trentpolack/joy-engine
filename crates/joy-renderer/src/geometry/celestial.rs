// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Baked orbital background geometry for distant views and environment previews.
//!
//! Build once, retain as an unlit mesh, and disable shadow casting. Coordinates are
//! Y-up world units, colors are linear HDR, and the observer is near the origin.
//! These are distant scenic bodies, not collision geometry or a flight-scale planet.

use std::f32::consts::{
    PI,
    TAU,
};

use joy_core::math::Vec3;
use joy_core::{
    RandomSource,
    SeededRandom,
};

use crate::ColorVertex;

/// A distant, cloud-covered world with a sunlit limb and a dark night hemisphere.
#[derive(Clone, Copy, Debug)]
pub struct OrbitalPlanet {
    /// World-space center, beyond the playable volume.
    pub center: Vec3,
    /// Radius in world units, positive and smaller than the center's distance.
    pub radius: f32,
    /// Linear diffuse tint of the land masses.
    pub color: Vec3,
    /// Direction from the world toward the sun; normalized by the builder.
    pub sun_direction: Vec3,
}

/// Append a bounded 128-by-64 tessellation of the visible hemisphere and its
/// atmosphere. Invalid or observer-intersecting bodies append nothing. The fixed
/// geometry budget makes this suitable for browser and native startup alike.
pub fn append_orbital_planet(out: &mut Vec<ColorVertex>, planet: OrbitalPlanet) {
    if !planet.center.is_finite()
        || !planet.center.length_squared().is_finite()
        || !planet.radius.is_finite()
        || planet.radius <= 0.0
        || planet.center.length() <= planet.radius
        || !planet.color.is_finite()
        || planet.color.min_element() < 0.0
        || !planet.sun_direction.is_finite()
    {
        return;
    }
    let toward = -planet.center.normalize();
    let axis = if toward.y.abs() > 0.95 { Vec3::X } else { Vec3::Y };
    let east = axis.cross(toward).normalize();
    let north = toward.cross(east);
    let sample = |angle: f32, radial: f32| {
        let (sin, cos) = angle.sin_cos();
        let x = radial * cos;
        let y = radial * sin;
        let depth = (1.0 - radial * radial).max(0.0).sqrt();
        let normal = east * x + north * y + toward * depth;
        let color = planet_surface_radiance(planet, normal);
        vertex(planet.center + normal * planet.radius, color)
    };
    const SECTORS: usize = 128;
    const BANDS: usize = 64;
    let mut inner = [sample(0.0, 0.0); SECTORS];
    for band in 1..=BANDS {
        let radial = (band as f32 / BANDS as f32 * PI * 0.5).sin();
        let outer: [_; SECTORS] = std::array::from_fn(|i| sample(i as f32 * TAU / SECTORS as f32, radial));
        for i in 0..SECTORS {
            let j = (i + 1) % SECTORS;
            out.extend([inner[i], outer[i], outer[j], inner[i], outer[j], inner[j]]);
        }
        inner = outer;
    }
}

/// Append a deterministic star shell and a low-luminance emission/dust nebula.
/// `radius` is world units and must be positive and finite. `seed` affects only
/// cosmetic geometry. The fixed budget is 9,000 stars and 96-by-48 nebula cells.
pub fn append_starfield(out: &mut Vec<ColorVertex>, radius: f32, seed: i64) {
    if !radius.is_finite() || radius <= 0.0 {
        return;
    }
    let direction = |x: usize, y: usize| {
        let azimuth = x as f32 / 96.0 * TAU;
        let elevation = y as f32 / 48.0 * PI - PI * 0.5;
        Vec3::new(elevation.cos() * azimuth.cos(), elevation.sin(), elevation.cos() * azimuth.sin())
    };
    let nebula = |normal: Vec3| vertex(normal * radius, nebula_radiance(normal, seed));
    for y in 0..48 {
        for x in 0..96 {
            let a = nebula(direction(x, y));
            let b = nebula(direction(x + 1, y));
            let c = nebula(direction(x + 1, y + 1));
            let d = nebula(direction(x, y + 1));
            out.extend([a, b, c, a, c, d]);
        }
    }
    append_stars(out, radius, seed);
}

/// Append only the 9,000 seeded stellar points, for a textured nebula background.
/// Radius is positive finite world units; invalid input leaves `out` unchanged.
pub fn append_stars(out: &mut Vec<ColorVertex>, radius: f32, seed: i64) {
    if !radius.is_finite() || radius <= 0.0 {
        return;
    }
    let mut random = SeededRandom::new(seed);
    for _ in 0..9000 {
        let angle = random.next_unit() as f32 * TAU;
        let y = random.next_unit() as f32 * 2.0 - 1.0;
        let horizontal = (1.0 - y * y).sqrt();
        let normal = Vec3::new(horizontal * angle.cos(), y, horizontal * angle.sin());
        let right = normal.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = right.cross(normal);
        let brightness = (random.next_unit() as f32).powi(7);
        let size = radius * (0.00039 + brightness * 0.00082);
        let color = Vec3::new(0.45, 0.62, 1.0).lerp(Vec3::new(1.0, 0.72, 0.42), random.next_unit() as f32)
            * (0.58 + brightness * 5.0);
        let center = normal * radius * 0.985;
        let points = [center - right * size, center + up * size, center + right * size, center - up * size];
        let [a, b, c, d] = points.map(|point| vertex(point, color));
        out.extend([a, b, c, a, c, d]);
    }
}

/// Sample low-frequency orbital radiance for a linear HDR environment map.
/// The same continental albedo, sun direction, and limb tint as the background mesh
/// light reflections. Point stars are omitted: their integrated energy is tiny.
/// `direction` is a unit world-space ray from the origin; invalid rays are black.
/// Planets must obey the same distant-body constraints as `append_orbital_planet`.
pub fn orbital_radiance(direction: Vec3, planets: &[OrbitalPlanet]) -> Vec3 {
    if !direction.is_finite() || !direction.length_squared().is_finite() || direction.length_squared() < 0.0001 {
        return Vec3::ZERO;
    }
    let ray = direction.normalize();
    let mut color = nebula_radiance(ray, 742);
    let mut nearest = f32::INFINITY;
    for planet in planets {
        if !planet.center.is_finite()
            || !planet.center.length_squared().is_finite()
            || !planet.radius.is_finite()
            || planet.radius <= 0.0
            || planet.center.length() <= planet.radius
            || !planet.color.is_finite()
            || planet.color.min_element() < 0.0
            || !planet.sun_direction.is_finite()
        {
            continue;
        }
        let along = ray.dot(planet.center);
        let disc = planet.radius * planet.radius - (planet.center.length_squared() - along * along);
        if along <= 0.0 || disc < 0.0 {
            continue;
        }
        let distance = along - disc.sqrt();
        if distance >= nearest {
            continue;
        }
        nearest = distance;
        let normal = (ray * distance - planet.center) / planet.radius;
        color = planet_surface_radiance(*planet, normal);
    }
    color
}

/// A retained orbital body whose cloud detail is sampled per pixel, rather than
/// interpolated between vertex colors. The immutable 2048-square albedo/radiance
/// texture is shared across draws; geometry remains a bounded 128-by-64 shell.
/// Uses the same solar and atmospheric approximation as `orbital_radiance`.
pub fn orbital_planet_mesh(planet: OrbitalPlanet) -> Result<crate::MeshAsset, crate::RenderError> {
    use crate::{
        MaterialAsset,
        MeshAsset,
        TextureAsset,
    };
    use joy_core::LinearColor;
    use joy_core::color::linear_to_srgb;
    use joy_core::math::Vec2;
    use joy_render_types::{
        Material,
        Mesh,
    };
    let mut vertices = Vec::new();
    append_orbital_planet(&mut vertices, planet);
    if vertices.is_empty() {
        return Err(crate::RenderError::InvalidFrame("Invalid distant orbital body".into()));
    }
    let toward = -planet.center.normalize();
    let axis = if toward.y.abs() > 0.95 { Vec3::X } else { Vec3::Y };
    let east = axis.cross(toward).normalize();
    let north = toward.cross(east);
    const EDGE: u32 = 2048;
    const RADIANCE_SCALE: f32 = 4.0;
    let mut pixels = Vec::with_capacity((EDGE * EDGE * 4) as usize);
    for y in 0..EDGE {
        let v = (y as f32 + 0.5) / EDGE as f32 * 2.0 - 1.0;
        for x in 0..EDGE {
            let u = (x as f32 + 0.5) / EDGE as f32 * 2.0 - 1.0;
            let radius = (u * u + v * v).sqrt().max(1.0);
            let (u, v) = (u / radius, v / radius);
            let normal = east * u + north * v + toward * (1.0 - u * u - v * v).max(0.0).sqrt();
            let color = planet_surface_radiance(planet, normal);
            pixels.extend(color.to_array().map(|value| {
                (linear_to_srgb(f64::from(value / RADIANCE_SCALE)).clamp(0.0, 1.0) * 255.0).round() as u8
            }));
            pixels.push(255);
        }
    }
    let texture = TextureAsset::from_rgba8(EDGE, EDGE, pixels)?;
    let mut material =
        Material::unlit(LinearColor::rgb(RADIANCE_SCALE, RADIANCE_SCALE, RADIANCE_SCALE)).with_name("Orbital planet");
    if let joy_render_types::Shading::Unlit(ref mut unlit) = material.shading {
        unlit.base_color_map = Some("orbital-radiance".into());
    }
    let asset = MaterialAsset::with_textures(material, |_| Some(texture.clone()))?;
    let mut mesh = Mesh::new(
        vertices.iter().map(|v| Vec3::from(v.position).as_dvec3()).collect(),
        (0..vertices.len() as u32).collect(),
    );
    mesh.uvs = Some(
        vertices
            .iter()
            .map(|v| {
                let normal = (Vec3::from(v.position) - planet.center) / planet.radius;
                Vec2::new(normal.dot(east) * 0.5 + 0.5, normal.dot(north) * 0.5 + 0.5)
            })
            .collect(),
    );
    MeshAsset::with_materials(&mesh, vec![asset])
}

fn planet_surface_radiance(planet: OrbitalPlanet, normal: Vec3) -> Vec3 {
    let toward = -planet.center.normalize();
    let sun = planet.sun_direction.normalize_or(Vec3::Y);
    let solar = normal.dot(sun);
    // At orbital distances the visible horizon is well inside the front
    // hemisphere. The local view vector reaches grazing incidence there.
    let view = -(planet.center + normal * planet.radius).normalize_or(-toward);
    let depth = normal.dot(view).clamp(0.0, 1.0);
    // Continental shelves occupy a different frequency band from weather. The
    // previous high-frequency cloud noise erased the perceived planetary scale.
    let warp = Vec3::new(
        fractal(normal * 3.1),
        fractal(normal * 3.1 + Vec3::splat(19.0)),
        fractal(normal * 3.1 + Vec3::splat(43.0)),
    );
    let terrain = fractal(normal * 3.9 + warp * 1.15)
        + (fractal(normal * 41.0) - 0.5) * 0.10
        + (noise(normal * 137.0) - 0.5) * 0.015;
    let land = smooth(0.51, 0.535, terrain);
    let mountains = (fractal(normal * 62.0) - 0.45).max(0.0);
    let ocean = Vec3::new(0.009, 0.030, 0.062).lerp(Vec3::new(0.025, 0.13, 0.18), smooth(0.40, 0.50, terrain));
    let ground = planet.color * (0.65 + terrain * 0.5) + Vec3::splat(mountains * 0.08);
    let ice = smooth(0.78, 0.97, normal.y.abs() + (terrain - 0.5) * 0.15);
    let albedo = ocean.lerp(ground, land).lerp(Vec3::new(0.58, 0.68, 0.73), ice);
    let flow = normal + Vec3::new(warp.y, warp.z, warp.x) * 0.18;
    let weather = fractal(flow * 7.5);
    let ribbons = (normal.y * 32.0 + warp.x * 8.0 + weather * 7.0).sin() * 0.06;
    let turbulence = fractal(flow * 81.0 + warp * 5.0);
    let filaments = fractal(flow * 217.0 + warp * 11.0);
    let coverage = smooth(0.44, 0.60, weather + ribbons);
    let clouds = coverage * smooth(0.34, 0.66, turbulence + (filaments - 0.5) * 0.40);
    let wisps = smooth(0.53, 0.71, fractal(flow * 29.0)) * clouds * 0.22;
    let sunlight = smooth(-0.025, 0.08, solar) * solar.max(0.0);
    let cloud_shadow = 1.0 - smooth(0.47, 0.63, fractal((flow + sun * 0.012) * 7.5) + ribbons) * 0.44;
    let surface = albedo * sunlight * cloud_shadow * 2.1;
    let cloud_color = Vec3::new(0.81, 0.86, 0.92) * (sunlight * (1.05 + turbulence * 1.15) + 0.009);
    let mut result = surface.lerp(cloud_color, (clouds + wisps).min(0.96));
    // Broad ocean glint and a thin sun-dependent Rayleigh limb share the same
    // light direction used by the scene and its image-based lighting.
    let half = (sun + view).normalize_or(view);
    let glint = normal.dot(half).max(0.0).powf(180.0) * (1.0 - land) * (1.0 - clouds);
    let air = (1.0 - depth).powi(3) * (0.045 + smooth(-0.24, 0.32, solar));
    let sunset = (1.0 - (solar * 7.0).abs()).max(0.0) * (1.0 - depth).powi(3);
    result += Vec3::new(1.0, 0.85, 0.63) * glint * 1.4;
    result += Vec3::new(0.18, 0.55, 1.32) * air + Vec3::new(1.25, 0.34, 0.09) * sunset * 0.6;
    result + albedo * Vec3::new(0.017, 0.034, 0.078) + Vec3::new(0.002, 0.006, 0.018)
}

fn smooth(low: f32, high: f32, value: f32) -> f32 {
    let t = ((value - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn nebula_radiance(ray: Vec3, seed: i64) -> Vec3 {
    let position = ray * 4.0 + Vec3::splat((seed % 71) as f32);
    let warp =
        Vec3::new(fractal(position), fractal(position + Vec3::splat(13.0)), fractal(position + Vec3::splat(29.0)));
    // Nested, warped density fields carve away the bright edges of the band.
    // Work in direction space so the field closes around the longitude seam.
    let field = position * 2.7 + warp * 3.6;
    let cloud = fractal(field);
    let eddies = fractal(field * 3.1 + warp * 5.0);
    let fine = fractal(field * 10.0 + Vec3::splat(eddies * 3.0));
    let ridge = cloud + (eddies - 0.5) * 0.42 + (fine - 0.5) * 0.19;
    let distance = ray.y - ray.x * 0.46 - ray.z * 0.14 + (warp.x - 0.5) * 0.35;
    let band = (-(distance * 3.3).powi(2)).exp();
    let vein = (1.0 - ((ridge - 0.53) * 3.2).abs()).max(0.0).powi(5);
    let dust = smooth(0.44, 0.68, fractal(position * 4.7 + warp * 3.7) + (fine - 0.5) * 0.25);
    let transmission = (1.0 - dust * 0.97) * band * 0.38;
    let blue = Vec3::new(0.038, 0.16, 0.35) * (0.10 + smooth(0.29, 0.75, ridge));
    let amber = Vec3::new(0.62, 0.17, 0.062) * smooth(0.42, 0.75, warp.z + distance * 0.52);
    let wisps = Vec3::new(0.17, 0.22, 0.35) * vein * eddies;
    let emission = (blue + amber) * (0.19 + vein + fine * 0.5) + wisps;
    emission * transmission + Vec3::new(0.002, 0.0045, 0.013) * (1.0 + band * 2.5)
}

/// Retained 2048×1024 nebula texture with independently resolved star geometry.
/// Directional sampling avoids visible latitude seams. One immutable texture is
/// uploaded per asset, with no per-frame noise generation. Invalid radii fail.
/// This shares its low-frequency radiance with [`orbital_radiance`].
pub fn starfield_mesh(radius: f32, seed: i64) -> Result<crate::MeshAsset, crate::RenderError> {
    use crate::{
        MaterialAsset,
        MeshAsset,
        TextureAsset,
    };
    use joy_core::math::Vec2;
    use joy_core::{
        LinearColor,
        color::linear_to_srgb,
    };
    use joy_render_types::{
        Material,
        Mesh,
    };
    if !radius.is_finite() || radius <= 0.0 {
        return Err(crate::RenderError::InvalidFrame("Invalid starfield radius".into()));
    }
    const WIDTH: u32 = 2048;
    const HEIGHT: u32 = 1024;
    let direction = |u: f32, v: f32| {
        let a = u * TAU;
        let e = (v - 0.5) * PI;
        Vec3::new(e.cos() * a.cos(), e.sin(), e.cos() * a.sin())
    };
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let ray = direction((x as f32 + 0.5) / WIDTH as f32, (y as f32 + 0.5) / HEIGHT as f32);
            pixels.extend(
                nebula_radiance(ray, seed)
                    .to_array()
                    .map(|value| (linear_to_srgb(f64::from(value)).clamp(0.0, 1.0) * 255.0).round() as u8),
            );
            pixels.push(255);
        }
    }
    let texture = TextureAsset::from_rgba8(WIDTH, HEIGHT, pixels)?;
    let mut material = Material::unlit(LinearColor::WHITE).with_name("Nebula");
    if let joy_render_types::Shading::Unlit(ref mut unlit) = material.shading {
        unlit.base_color_map = Some("nebula-radiance".into());
    }
    let material = MaterialAsset::with_textures(material, |_| Some(texture.clone()))?;
    let mut positions = Vec::new();
    let mut uvs = Vec::new();
    for y in 0..48 {
        for x in 0..96 {
            for (dx, dy) in [(0, 0), (1, 0), (1, 1), (0, 0), (1, 1), (0, 1)] {
                let uv = Vec2::new((x + dx) as f32 / 96.0, (y + dy) as f32 / 48.0);
                positions.push((direction(uv.x, uv.y) * radius).as_dvec3());
                uvs.push(uv);
            }
        }
    }
    let mut mesh = Mesh::new(positions, (0..uvs.len() as u32).collect());
    mesh.uvs = Some(uvs);
    MeshAsset::with_materials(&mesh, vec![material])
}

fn vertex(position: Vec3, color: Vec3) -> ColorVertex {
    ColorVertex {
        position: position.to_array(),
        color: color.extend(1.0).to_array(),
    }
}

fn fractal(point: Vec3) -> f32 {
    noise(point) * 0.57 + noise(point * 2.07) * 0.28 + noise(point * 4.13) * 0.15
}

fn noise(point: Vec3) -> f32 {
    let cell = point.floor();
    let local = point - cell;
    let blend = local * local * (Vec3::splat(3.0) - local * 2.0);
    let hash = |offset: Vec3| {
        let p = cell + offset;
        let mut value = (p.x as i32 as u32).wrapping_mul(374761393)
            ^ (p.y as i32 as u32).wrapping_mul(668265263)
            ^ (p.z as i32 as u32).wrapping_mul(2246822519);
        value = (value ^ (value >> 13)).wrapping_mul(1274126177);
        (value ^ (value >> 16)) as f32 / u32::MAX as f32
    };
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let plane = |z| {
        mix(
            mix(hash(Vec3::new(0.0, 0.0, z)), hash(Vec3::new(1.0, 0.0, z)), blend.x),
            mix(hash(Vec3::new(0.0, 1.0, z)), hash(Vec3::new(1.0, 1.0, z)), blend.x),
            blend.y,
        )
    };
    mix(plane(0.0), plane(1.0), blend.z)
}
