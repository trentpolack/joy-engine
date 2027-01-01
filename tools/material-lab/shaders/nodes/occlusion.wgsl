// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Occlusion: ambient occlusion of a height field, 1 = open sky. Ground-truth AO (Jimenez et al. 2016) looking straight
// down: the hemisphere is cut into vertical slices; in each, a walk either way finds the highest horizon, and the
// slice's cosine-weighted visible arc around the surface normal is integrated exactly. Slopes therefore don't darken
// themselves, only what rises above them does.
//
// Distances are in tile widths, heights in tile widths too (height times relief). A per-texel rotation and step offset
// turn the banding of a fixed set of directions into fine, even grain.

struct Params {
  relief: f32,
  radius: f32,
  strength: f32,
  slices: u32,
  steps: u32,
  pad0: u32,
  pad1: u32,
  pad2: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var heights: texture_2d<f32>;
@group(0) @binding(3) var destination: texture_storage_2d<r32float, write>;

const HALF_PI = 1.57079632679;

fn heightAt(uv: vec2f) -> f32 {
  return sampleWrapped(heights, uv).r;
}

fn heightSlope(uv: vec2f, texel: f32) -> vec2f {
  let topLeft = heightAt(uv + vec2f(-texel, -texel));
  let top = heightAt(uv + vec2f(0.0, -texel));
  let topRight = heightAt(uv + vec2f(texel, -texel));
  let left = heightAt(uv + vec2f(-texel, 0.0));
  let right = heightAt(uv + vec2f(texel, 0.0));
  let bottomLeft = heightAt(uv + vec2f(-texel, texel));
  let bottom = heightAt(uv + vec2f(0.0, texel));
  let bottomRight = heightAt(uv + vec2f(texel, texel));
  let dx = (topRight + 2.0*right + bottomRight) - (topLeft + 2.0*left + bottomLeft);
  let dy = (bottomLeft + 2.0*bottom + bottomRight) - (topLeft + 2.0*top + topRight);
  return vec2f(dx, dy)*0.125/texel;
}

// Interleaved gradient noise (Jimenez 2014): 0…1 per texel, spread so that neighboring texels differ as much as
// possible.
fn texelNoise(p: vec2f) -> f32 {
  return fract(52.9829189*fract(dot(p, vec2f(0.06711056, 0.00583715))));
}

/**
 * Elevation in radians (above horizontal) of the highest point seen
 * walking from `uv` along `direction`. Steps bunch up near the start,
 * where small crevices matter, and fade out towards the radius.
 */
fn horizonElevation(uv: vec2f, direction: vec2f, center: f32, texel: f32, jitter: f32) -> f32 {
  var highest = -1.0;
  for(var i = 0u; i < params.steps; i++) {
    let t = (f32(i) + jitter)/f32(params.steps);
    let reach = max(params.radius*t*t, texel*(f32(i) + 1.0));
    let rise = (heightAt(uv + direction*reach) - center)*params.relief;
    let sine = rise/sqrt(rise*rise + reach*reach);
    let ratio = reach/params.radius;
    let fade = clamp(1.0 - ratio*ratio, 0.0, 1.0);
    highest = max(highest, mix(-1.0, sine, fade));
  }
  return asin(clamp(highest, -1.0, 1.0));
}

/**
 * Cosine-weighted visible arc of one slice, between horizons `h1` (≤ 0)
 * and `h2` (≥ 0) measured from straight up, for a normal at angle `n`.
 */
fn sliceVisibility(h1: f32, h2: f32, n: f32) -> f32 {
  let low = n + max(h1 - n, -HALF_PI);
  let high = n + min(h2 - n, HALF_PI);
  return 0.25*(-cos(2.0*low - n) + cos(n) + 2.0*low*sin(n)) + 0.25*(-cos(2.0*high - n) + cos(n) + 2.0*high*sin(n));
}

@compute @workgroup_size(8, 8)
fn occlusion(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let texel = 1.0/f32(size.x);
  let center = heightAt(uv);

  // Texture-space frame: x right, y down, z up out of the surface.
  let normal = normalize(vec3f(-heightSlope(uv, texel)*params.relief, 1.0));
  let rotation = texelNoise(vec2f(id.xy));
  let jitter = texelNoise(vec2f(id.yx) + vec2f(5.588238, 3.7));

  var visibility = 0.0;
  for(var s = 0u; s < params.slices; s++) {
    let angle = (f32(s) + rotation)/f32(params.slices)*PI;
    let direction = vec2f(cos(angle), sin(angle));
    let along = dot(normal.xy, direction);
    let projected = sqrt(along*along + normal.z*normal.z);

    // Height-field normals always point up (z > 0), so a plain arctangent is exact (and avoids atan2 returning π for a
    // zero `along` on some implementations).
    let n = atan(along/normal.z);
    let h1 = horizonElevation(uv, -direction, center, texel, jitter) - HALF_PI;
    let h2 = HALF_PI - horizonElevation(uv, direction, center, texel, jitter);
    visibility += projected*sliceVisibility(h1, h2, n);
  }
  let open = clamp(visibility/f32(params.slices), 0.0, 1.0);
  textureStore(destination, id.xy, vec4f(pow(open, params.strength), 0.0, 0.0, 0.0));
}
