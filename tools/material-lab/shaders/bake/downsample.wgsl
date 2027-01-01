// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// One mip level from the one above it: a 2 × 2 box average. Normal maps are renormalized so lower mips stay unit length
// (rough-looking from far away, as they should, but never darkened by short normals).

struct Params {
  isNormal: u32,
  pad0: u32,
  pad1: u32,
  pad2: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var destination: texture_storage_2d<rgba8unorm, write>;

@compute @workgroup_size(8, 8)
fn downsample(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let p = vec2i(id.xy)*2;
  var value = (textureLoad(source, p, 0) + textureLoad(source, p + vec2i(1, 0), 0) + textureLoad(source, p + vec2i(0, 1), 0) + textureLoad(source, p + vec2i(1, 1), 0))*0.25;
  if(params.isNormal == 1u) {
    let normal = normalize(value.xyz*2.0 - 1.0);
    value = vec4f(normal*0.5 + 0.5, 1.0);
  }
  textureStore(destination, id.xy, value);
}
