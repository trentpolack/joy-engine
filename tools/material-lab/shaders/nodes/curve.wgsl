// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Curve: remap RGB through a baked lookup table (the curve sampled evenly over 0…1), interpolating between entries.
// Alpha passes through; the mask blends the result over the input.

struct Params {
  entries: u32,
  pad0: u32,
  pad1: u32,
  pad2: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var mask: texture_2d<f32>;
@group(0) @binding(4) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(5) var<storage, read> lut: array<f32>;

fn remap(value: f32) -> f32 {
  let position = clamp(value, 0.0, 1.0)*f32(params.entries - 1u);
  let first = min(u32(position), params.entries - 2u);
  return mix(lut[first], lut[first + 1u], position - f32(first));
}

@compute @workgroup_size(8, 8)
fn curve(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let color = sampleWrapped(source, uv);
  let remapped = vec3f(remap(color.r), remap(color.g), remap(color.b));
  let amount = clamp(sampleWrapped(mask, uv).r, 0.0, 1.0);
  textureStore(destination, id.xy, vec4f(mix(color.rgb, remapped, amount), color.a));
}
