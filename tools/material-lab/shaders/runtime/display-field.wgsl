// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// A gray or color field as a display-ready 8-bit texture for the 2D view. Gray shows as gray (values are clamped to
// 0…1); color keeps its alpha.

struct Params {
  isColor: u32,
  pad0: u32,
  pad1: u32,
  pad2: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var destination: texture_storage_2d<rgba8unorm, write>;

@compute @workgroup_size(8, 8)
fn displayField(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let value = sampleWrapped(source, texelUv(id.xy, size));
  var color = vec4f(vec3f(value.r), 1.0);
  if(params.isColor == 1u) {
    color = value;
  }
  textureStore(destination, id.xy, clamp(color, vec4f(0.0), vec4f(1.0)));
}
