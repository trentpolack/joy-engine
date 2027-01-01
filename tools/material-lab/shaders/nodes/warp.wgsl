// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Warp: read the input at positions pushed by a gray map. In slope mode the push follows the map's gradient (towards
// higher values), so features bend around its bumps; in angle mode the map's value picks the direction (0…1 is one full
// turn) and the push is always `intensity` long.

struct Params {
  // Slope mode: tile widths pushed per unit of slope (height change across the whole tile), already scaled. Angle mode:
  // the push, in tile widths.
  intensity: f32,
  mode: u32,
  pad0: u32,
  pad1: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var warpMap: texture_2d<f32>;
@group(0) @binding(4) var mask: texture_2d<f32>;
@group(0) @binding(5) var destination: texture_storage_2d<rgba32float, write>;

const MODE_SLOPE = 0u;

fn mapAt(uv: vec2f) -> f32 {
  return sampleWrapped(warpMap, uv).r;
}

/**
 * Sobel gradient of the warp map, in value per tile width, one destination
 * texel either side.
 */
fn mapSlope(uv: vec2f, texel: vec2f) -> vec2f {
  let topLeft = mapAt(uv + vec2f(-texel.x, -texel.y));
  let top = mapAt(uv + vec2f(0.0, -texel.y));
  let topRight = mapAt(uv + vec2f(texel.x, -texel.y));
  let left = mapAt(uv + vec2f(-texel.x, 0.0));
  let right = mapAt(uv + vec2f(texel.x, 0.0));
  let bottomLeft = mapAt(uv + vec2f(-texel.x, texel.y));
  let bottom = mapAt(uv + vec2f(0.0, texel.y));
  let bottomRight = mapAt(uv + vec2f(texel.x, texel.y));
  let dx = (topRight + 2.0*right + bottomRight) - (topLeft + 2.0*left + bottomLeft);
  let dy = (bottomLeft + 2.0*bottom + bottomRight) - (topLeft + 2.0*top + topRight);
  return vec2f(dx, dy)*0.125/texel;
}

@compute @workgroup_size(8, 8)
fn warp(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  var push = vec2f(0.0);
  if(params.mode == MODE_SLOPE) {
    push = mapSlope(uv, 1.0/vec2f(size))*params.intensity;
  }
  else {
    let angle = mapAt(uv)*TAU;
    push = vec2f(cos(angle), sin(angle))*params.intensity;
  }
  let base = sampleWrapped(source, uv);
  let warped = sampleWrapped(source, uv + push);
  let amount = clamp(sampleWrapped(mask, uv).r, 0.0, 1.0);
  textureStore(destination, id.xy, mix(base, warped, amount));
}
