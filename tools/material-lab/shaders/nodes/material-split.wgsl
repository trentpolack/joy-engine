// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// A material's surface channels as four gray fields, for detailed work on one channel before composing a material
// again.

@group(0) @binding(2) var surfaceIn: texture_2d<f32>;
@group(0) @binding(3) var heightOut: texture_storage_2d<r32float, write>;
@group(0) @binding(4) var roughnessOut: texture_storage_2d<r32float, write>;
@group(0) @binding(5) var metallicOut: texture_storage_2d<r32float, write>;
@group(0) @binding(6) var occlusionOut: texture_storage_2d<r32float, write>;

@compute @workgroup_size(8, 8)
fn splitSurface(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(heightOut);
  if(any(id.xy >= size)) {
    return;
  }
  let channels = sampleWrapped(surfaceIn, texelUv(id.xy, size));
  textureStore(heightOut, id.xy, vec4f(channels.r, 0.0, 0.0, 0.0));
  textureStore(roughnessOut, id.xy, vec4f(channels.g, 0.0, 0.0, 0.0));
  textureStore(metallicOut, id.xy, vec4f(channels.b, 0.0, 0.0, 0.0));
  textureStore(occlusionOut, id.xy, vec4f(channels.a, 0.0, 0.0, 0.0));
}
