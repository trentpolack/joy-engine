// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Transform: offset, rotate and repeat the input while keeping it seamless. The texture-space matrix has whole-number
// columns (a rotation scaled so the tile's corners land on corners of the repeated tile), so moving one tile across the
// output moves a whole number of tiles across the input.
//
// Repeating shrinks the input; to keep it from aliasing the caller passes two pre-halved copies (mip levels) bracketing
// the shrink, and the kernel blends between them.

struct Params {
  // Output → input matrix, column by column.
  m00: f32,
  m10: f32,
  m01: f32,
  m11: f32,

  // Output-space offset, in tile widths.
  offsetX: f32,
  offsetY: f32,

  // How far between the two levels the shrink falls (0 = the finer one).
  levelBlend: f32,
  pad0: f32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var finer: texture_2d<f32>;
@group(0) @binding(3) var coarser: texture_2d<f32>;
@group(0) @binding(4) var destination: texture_storage_2d<rgba32float, write>;

@compute @workgroup_size(8, 8)
fn transform(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let p = texelUv(id.xy, size) - vec2f(params.offsetX, params.offsetY) - 0.5;
  let uv = vec2f(params.m00*p.x + params.m01*p.y, params.m10*p.x + params.m11*p.y) + 0.5;
  let color = mix(sampleWrapped(finer, uv), sampleWrapped(coarser, uv), params.levelBlend);
  textureStore(destination, id.xy, color);
}
