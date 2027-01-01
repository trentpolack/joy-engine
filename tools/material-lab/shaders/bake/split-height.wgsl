// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// The material's height at the bake size, full precision, for the 16-bit height map and the preview's displacement.

@group(0) @binding(2) var surface: texture_2d<f32>;
@group(0) @binding(3) var heightOut: texture_storage_2d<r32float, write>;

@compute @workgroup_size(8, 8)
fn splitHeight(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(heightOut);
  if(any(id.xy >= size)) {
    return;
  }
  textureStore(heightOut, id.xy, vec4f(sampleWrapped(surface, texelUv(id.xy, size)).r, 0.0, 0.0, 0.0));
}
