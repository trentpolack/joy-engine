// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Where a gray wire feeds a color port: an opaque gray. Keeps the source's size, so a 1×1 constant stays a constant.

@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var destination: texture_storage_2d<rgba32float, write>;

@compute @workgroup_size(8, 8)
fn grayToColor(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let value = sampleWrapped(source, texelUv(id.xy, size)).r;
  textureStore(destination, id.xy, vec4f(vec3f(value), 1.0));
}
