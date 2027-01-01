// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Repeat, shift, rotate (in quarter turns) or mirror a whole material. Only seamless moves are offered, so the result
// still tiles.

struct Params {
  tiles: f32,
  offsetX: f32,
  offsetY: f32,
  quarterTurns: u32,
  mirrorX: u32,
  mirrorY: u32,
  pad0: u32,
  pad1: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var albedoIn: texture_2d<f32>;
@group(0) @binding(3) var surfaceIn: texture_2d<f32>;
@group(0) @binding(4) var emissiveIn: texture_2d<f32>;
@group(0) @binding(5) var albedoOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(6) var surfaceOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(7) var emissiveOut: texture_storage_2d<rgba32float, write>;

@compute @workgroup_size(8, 8)
fn transformMaterial(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(albedoOut);
  if(any(id.xy >= size)) {
    return;
  }
  var uv = texelUv(id.xy, size) - 0.5;
  for(var turn = 0u; turn < params.quarterTurns % 4u; turn++) {
    uv = vec2f(uv.y, -uv.x);
  }
  if(params.mirrorX == 1u) {
    uv.x = -uv.x;
  }
  if(params.mirrorY == 1u) {
    uv.y = -uv.y;
  }
  uv = (uv + 0.5)*params.tiles - vec2f(params.offsetX, params.offsetY);
  let result = readMaterial(albedoIn, surfaceIn, emissiveIn, uv);
  textureStore(albedoOut, id.xy, albedoOf(result));
  textureStore(surfaceOut, id.xy, surfaceOf(result));
  textureStore(emissiveOut, id.xy, emissiveOf(result));
}
