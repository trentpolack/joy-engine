// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Directional Warp: read the input from one fixed direction, as far as the gray map's value times the intensity.
// Streaks, drips and wind-blown smears.

struct Params {
  // The full-strength offset (map value 1), in tile widths.
  offsetX: f32,
  offsetY: f32,
  pad0: f32,
  pad1: f32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var warpMap: texture_2d<f32>;
@group(0) @binding(4) var mask: texture_2d<f32>;
@group(0) @binding(5) var destination: texture_storage_2d<rgba32float, write>;

@compute @workgroup_size(8, 8)
fn directionalWarp(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let push = vec2f(params.offsetX, params.offsetY)*sampleWrapped(warpMap, uv).r;
  let base = sampleWrapped(source, uv);
  let warped = sampleWrapped(source, uv + push);
  let amount = clamp(sampleWrapped(mask, uv).r, 0.0, 1.0);
  textureStore(destination, id.xy, mix(base, warped, amount));
}
