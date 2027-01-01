// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Helpers for kernels that read and write whole materials. A material is three textures (see src/gpu/textures.ts):
//   albedo    rgba32float  sRGB base color, straight opacity
//   surface   rgba32float  height, roughness, metallic, occlusion
//   emissive  rgba32float  sRGB emitted color
// Kernels bind them as reads in that order and write them back in that order, clamped to 0…1.

/**
 * One texel of a material.
 */
struct Texel {
  color: vec3f,
  opacity: f32,
  height: f32,
  roughness: f32,
  metallic: f32,
  occlusion: f32,
  emissive: vec3f,
}

fn readMaterial(albedo: texture_2d<f32>, surface: texture_2d<f32>, emissive: texture_2d<f32>, uv: vec2f) -> Texel {
  let color = sampleWrapped(albedo, uv);
  let channels = sampleWrapped(surface, uv);
  return Texel(color.rgb, color.a, channels.r, channels.g, channels.b, channels.a, sampleWrapped(emissive, uv).rgb);
}

fn albedoOf(texel: Texel) -> vec4f {
  return clamp(vec4f(texel.color, texel.opacity), vec4f(0.0), vec4f(1.0));
}

fn surfaceOf(texel: Texel) -> vec4f {
  return clamp(vec4f(texel.height, texel.roughness, texel.metallic, texel.occlusion), vec4f(0.0), vec4f(1.0));
}

fn emissiveOf(texel: Texel) -> vec4f {
  return vec4f(clamp(texel.emissive, vec3f(0.0), vec3f(1.0)), 1.0);
}

/**
 * Every channel of `a` towards `b` by `t`.
 */
fn mixTexel(a: Texel, b: Texel, t: f32) -> Texel {
  return Texel(
    mix(a.color, b.color, t),
    mix(a.opacity, b.opacity, t),
    mix(a.height, b.height, t),
    mix(a.roughness, b.roughness, t),
    mix(a.metallic, b.metallic, t),
    mix(a.occlusion, b.occlusion, t),
    mix(a.emissive, b.emissive, t)
  );
}

/**
 * A plain texel: one color, flat mid height, open occlusion, no emission.
 */
fn plainTexel(color: vec3f, roughness: f32, metallic: f32) -> Texel {
  return Texel(color, 1.0, 0.5, roughness, metallic, 1.0, vec3f(0.0));
}

/**
 * How convex the height is around `uv` at `radius` (texture space): the
 * center minus the mean of a ring of eight samples, scaled so typical edges
 * read near ±1. Positive on ridges and edges, negative in cavities.
 */
fn convexity(surface: texture_2d<f32>, uv: vec2f, radius: f32) -> f32 {
  let center = sampleWrapped(surface, uv).r;
  var ring = 0.0;
  for(var i = 0; i < 8; i++) {
    let angle = f32(i)*TAU/8.0;
    ring += sampleWrapped(surface, uv + vec2f(cos(angle), sin(angle))*radius).r;
  }
  return (center - ring/8.0)*8.0;
}

/**
 * Hue, saturation and value of an sRGB color, each 0…1.
 */
fn toHsv(color: vec3f) -> vec3f {
  let k = vec4f(0.0, -1.0/3.0, 2.0/3.0, -1.0);
  let p = mix(vec4f(color.bg, k.wz), vec4f(color.gb, k.xy), step(color.b, color.g));
  let q = mix(vec4f(p.xyw, color.r), vec4f(color.r, p.yzx), step(p.x, color.r));
  let d = q.x - min(q.w, q.y);
  return vec3f(abs(q.z + (q.w - q.y)/(6.0*d + 1e-10)), d/(q.x + 1e-10), q.x);
}

fn fromHsv(hsv: vec3f) -> vec3f {
  let k = vec4f(1.0, 2.0/3.0, 1.0/3.0, 3.0);
  let p = abs(fract(hsv.xxx + k.xyz)*6.0 - k.www);
  return hsv.z*mix(k.xxx, clamp(p - k.xxx, vec3f(0.0), vec3f(1.0)), hsv.y);
}

/**
 * A color nudged in hue, saturation and value by `variation` (0…1) using
 * three random numbers in 0…1: how real materials differ brick to brick.
 */
fn varyColor(color: vec3f, variation: f32, random: vec3f) -> vec3f {
  var hsv = toHsv(color);
  hsv.x = fract(hsv.x + (random.x - 0.5)*0.08*variation);
  hsv.y = clamp(hsv.y*(1.0 + (random.y - 0.5)*0.6*variation), 0.0, 1.0);
  hsv.z = clamp(hsv.z*(1.0 + (random.z - 0.5)*0.7*variation), 0.0, 1.0);
  return fromHsv(hsv);
}

/**
 * Thin random scratches: segments scattered on a jittered grid of `cells`
 * per side, each checking its neighbors so scratches cross cell borders
 * and still tile. Returns 0…1 coverage.
 */
fn scratchField(uv: vec2f, cells: i32, density: f32, lengthFraction: f32, width: f32, angle: f32, spread: f32, seed: u32) -> f32 {
  let period = vec2i(cells);
  let p = uv*f32(cells);
  let cell = vec2i(floor(p));
  var coverage = 0.0;
  for(var y = -1; y <= 1; y++) {
    for(var x = -1; x <= 1; x++) {
      let neighbor = cell + vec2i(x, y);
      let random = randomCell4(wrapCell(neighbor, period), seed);
      if(random.w > density) {
        continue;
      }
      let center = vec2f(neighbor) + random.xy;
      let direction = vec2f(cos(angle + (random.z - 0.5)*spread*PI), sin(angle + (random.z - 0.5)*spread*PI));
      // Neighbors are only checked one cell out, so a scratch spans at most about two cells; more scratches need more
      // cells, not longer ones.
      let halfLength = min(lengthFraction*f32(cells), 1.2)*(0.5 + 0.5*fract(random.w*7.31));
      let offset = p - center;
      let along = clamp(dot(offset, direction), -halfLength, halfLength);
      let distance = length(offset - direction*along)/f32(cells);
      let taper = 1.0 - smoothstep(0.6, 1.0, abs(along)/max(halfLength, 1e-4));
      coverage = max(coverage, (1.0 - smoothstep(width*0.5, width, distance))*taper);
    }
  }
  return coverage;
}

/**
 * Signed distance from `p` to a box of half-size `extent` with corners
 * rounded by `radius`, centered on the origin: negative inside.
 */
fn roundedBox(p: vec2f, extent: vec2f, radius: f32) -> f32 {
  let r = min(radius, min(extent.x, extent.y));
  let q = abs(p) - extent + r;
  return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

/**
 * Tileable fBm in 0…1 at `cells` features across the tile (both axes).
 */
fn fbm01(uv: vec2f, cells: i32, octaves: i32, gain: f32, seed: u32) -> f32 {
  let period = vec2i(max(cells, 1));
  return fbm(uv*vec2f(period), period, Fractal(octaves, gain, seed, 0u))*0.5 + 0.5;
}

/**
 * Tileable fBm in 0…1 with separate feature counts across and down
 * (stretched features: wood grain, brushing).
 */
fn fbmStretched(uv: vec2f, cells: vec2i, octaves: i32, gain: f32, seed: u32) -> f32 {
  let period = max(cells, vec2i(1));
  return fbm(uv*vec2f(period), period, Fractal(octaves, gain, seed, 0u))*0.5 + 0.5;
}
