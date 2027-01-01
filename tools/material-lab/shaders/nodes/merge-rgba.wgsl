// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Merge RGBA: four gray fields packed into a color's channels. Unwired channels arrive as 1×1 constants holding the
// node's settings.

@group(0) @binding(2) var red: texture_2d<f32>;
@group(0) @binding(3) var green: texture_2d<f32>;
@group(0) @binding(4) var blue: texture_2d<f32>;
@group(0) @binding(5) var alpha: texture_2d<f32>;
@group(0) @binding(6) var destination: texture_storage_2d<rgba32float, write>;

@compute @workgroup_size(8, 8)
fn mergeRgba(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let color = vec4f(sampleWrapped(red, uv).r, sampleWrapped(green, uv).r, sampleWrapped(blue, uv).r, sampleWrapped(alpha, uv).r);
  textureStore(destination, id.xy, color);
}
