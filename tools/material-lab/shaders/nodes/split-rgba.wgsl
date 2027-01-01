// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Split RGBA: a color's four channels as four gray fields.

@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var red: texture_storage_2d<r32float, write>;
@group(0) @binding(4) var green: texture_storage_2d<r32float, write>;
@group(0) @binding(5) var blue: texture_storage_2d<r32float, write>;
@group(0) @binding(6) var alpha: texture_storage_2d<r32float, write>;

@compute @workgroup_size(8, 8)
fn splitRgba(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(red);
  if(any(id.xy >= size)) {
    return;
  }
  let color = sampleWrapped(source, texelUv(id.xy, size));
  textureStore(red, id.xy, vec4f(color.r, 0.0, 0.0, 0.0));
  textureStore(green, id.xy, vec4f(color.g, 0.0, 0.0, 0.0));
  textureStore(blue, id.xy, vec4f(color.b, 0.0, 0.0, 0.0));
  textureStore(alpha, id.xy, vec4f(color.a, 0.0, 0.0, 0.0));
}
