// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Levels: remap RGB from an input black/white range to an output range, with a gamma bend in between. An input white
// below the input black inverts. Alpha passes through; the mask blends the result over the input.

struct Params {
  inLow: f32,
  inHigh: f32,
  gamma: f32,
  outLow: f32,
  outHigh: f32,
  pad0: f32,
  pad1: f32,
  pad2: f32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var mask: texture_2d<f32>;
@group(0) @binding(4) var destination: texture_storage_2d<rgba32float, write>;

@compute @workgroup_size(8, 8)
fn levels(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let color = sampleWrapped(source, uv);
  let span = params.inHigh - params.inLow;
  let safeSpan = select(span, 1e-5, abs(span) < 1e-5);
  let t = clamp((color.rgb - params.inLow)/safeSpan, vec3f(0.0), vec3f(1.0));
  let curved = pow(t, vec3f(1.0/params.gamma));
  let remapped = mix(vec3f(params.outLow), vec3f(params.outHigh), curved);
  let amount = clamp(sampleWrapped(mask, uv).r, 0.0, 1.0);
  textureStore(destination, id.xy, vec4f(mix(color.rgb, remapped, amount), color.a));
}
