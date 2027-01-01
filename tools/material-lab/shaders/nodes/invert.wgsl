// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Invert: one minus RGB. Alpha passes through; the mask blends the result over the input.

@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var mask: texture_2d<f32>;
@group(0) @binding(4) var destination: texture_storage_2d<rgba32float, write>;

@compute @workgroup_size(8, 8)
fn invert(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let color = sampleWrapped(source, uv);
  let amount = clamp(sampleWrapped(mask, uv).r, 0.0, 1.0);
  textureStore(destination, id.xy, vec4f(mix(color.rgb, 1.0 - color.rgb, amount), color.a));
}
