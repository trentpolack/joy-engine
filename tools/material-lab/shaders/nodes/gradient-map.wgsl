// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Gradient Map: color a gray input through a baked ramp (sRGB entries sampled evenly over 0…1), interpolating between
// entries.

struct Params {
  entries: u32,
  pad0: u32,
  pad1: u32,
  pad2: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(4) var<storage, read> ramp: array<vec4f>;

@compute @workgroup_size(8, 8)
fn gradientMap(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let value = clamp(sampleWrapped(source, texelUv(id.xy, size)).r, 0.0, 1.0);
  let position = value*f32(params.entries - 1u);
  let first = min(u32(position), params.entries - 2u);
  let color = mix(ramp[first], ramp[first + 1u], position - f32(first));
  textureStore(destination, id.xy, vec4f(color.rgb, 1.0));
}
