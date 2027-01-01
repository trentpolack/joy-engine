// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Prepended to every Material Lab kernel.
//
// Texture space: (0, 0) is the top-left corner of the tile and (1, 1) the bottom-right; texel (x, y) is centered on ((x
// + 0.5)/w, (y + 0.5)/h). Every read wraps around the edges, so every result tiles. A read texture may be any size,
// including 1×1 for a constant; `sampleWrapped` resamples it to whatever the kernel writes.

const PI = 3.14159265358979;
const TAU = 6.28318530717959;

/**
 * The frame every kernel binds at 0: the material's working resolution and
 * seed. A kernel's own output size is `textureDimensions` of what it writes,
 * which differs from `frame.size` for constants and thumbnails.
 */
struct Frame {
  size: u32,
  seed: u32,
  texel: f32,
  pad0: u32,
}

@group(0) @binding(0) var<uniform> frame: Frame;

/**
 * Texture-space position of an output texel's center.
 */
fn texelUv(id: vec2u, size: vec2u) -> vec2f {
  return (vec2f(id) + 0.5)/vec2f(size);
}

/**
 * `value` wrapped into 0…period - 1, negative values included.
 *
 * WGSL defines `%` for negative operands, but GLSL ES leaves the result
 * undefined and wgpu's OpenGL backend passes `%` straight through, so on
 * llvmpipe's GL driver `((value % period) + period) % period` picked the
 * wrong cells along the tile's top and left edges. Only ever take the
 * remainder of a non-negative value, then mirror it for negative ones; the
 * result is the same as WGSL's on every other backend.
 */
fn wrapInteger(value: i32, period: i32) -> i32 {
  let remainder = abs(value) % period;
  return select(remainder, (period - remainder) % period, value < 0);
}

/**
 * Both coordinates wrapped into 0…size - 1 (see `wrapInteger`).
 */
fn wrapIndex(p: vec2i, size: vec2i) -> vec2i {
  let remainder = abs(p) % size;
  return select(remainder, (size - remainder) % size, p < vec2i(0));
}

/**
 * One texel, with coordinates wrapped into the texture.
 */
fn loadWrapped(source: texture_2d<f32>, p: vec2i) -> vec4f {
  let size = vec2i(textureDimensions(source));
  return textureLoad(source, wrapIndex(p, size), 0);
}

/**
 * Bilinear read at a texture-space position; outside 0…1 wraps. At an output
 * texel center of a same-sized texture this returns that texel exactly.
 */
fn sampleWrapped(source: texture_2d<f32>, uv: vec2f) -> vec4f {
  let size = vec2f(textureDimensions(source));
  let q = uv*size - 0.5;
  let base = floor(q);
  let f = q - base;
  let p = vec2i(base);
  let a = loadWrapped(source, p);
  let b = loadWrapped(source, p + vec2i(1, 0));
  let c = loadWrapped(source, p + vec2i(0, 1));
  let d = loadWrapped(source, p + vec2i(1, 1));
  return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

/**
 * The input texel matching an output texel when sizes agree (no filtering);
 * a nearest read otherwise.
 */
fn readTexel(source: texture_2d<f32>, uv: vec2f) -> vec4f {
  let size = vec2f(textureDimensions(source));
  return loadWrapped(source, vec2i(floor(uv*size)));
}

/**
 * Rec. 709 luma of an (sRGB-encoded) color, the gray a color converts to.
 */
fn luminance(color: vec3f) -> f32 {
  return dot(color, vec3f(0.2126, 0.7152, 0.0722));
}

/**
 * sRGB transfer functions, piecewise like joy-engine's `linearColor`.
 */
fn srgbToLinear(color: vec3f) -> vec3f {
  return select(color/12.92, pow((max(color, vec3f(0.0)) + 0.055)/1.055, vec3f(2.4)), color >= vec3f(0.04045));
}

fn linearToSrgb(color: vec3f) -> vec3f {
  let c = max(color, vec3f(0.0));
  return select(c*12.92, 1.055*pow(c, vec3f(1.0/2.4)) - 0.055, c >= vec3f(0.0031308));
}

/**
 * Smooth 0…1 ramp with a width that can't go to zero (soft thresholds).
 */
fn softStep(edge: f32, width: f32, x: f32) -> f32 {
  let half = max(width, 1e-5)*0.5;
  return smoothstep(edge - half, edge + half, x);
}

/**
 * Rotate a texture-space offset by `angle` radians (clockwise on screen,
 * since y points down).
 */
fn rotate2(p: vec2f, angle: f32) -> vec2f {
  let c = cos(angle);
  let s = sin(angle);
  return vec2f(c*p.x - s*p.y, s*p.x + c*p.y);
}
