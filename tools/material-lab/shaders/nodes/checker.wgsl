// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Checker: `squares` × `squares` alternating squares (always an even count, so opposite edges of the tile disagree in
// color and the board tiles). Each axis is a square wave softened across the borders; their product gives the board,
// with corners meeting at mid-gray when soft.

struct Params {
  squares: f32,

  // Half the width of the soft border, in squares.
  softness: f32,
  pad0: u32,
  pad1: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var destination: texture_storage_2d<r32float, write>;

// -1 or 1 by square, easing through 0 within `width` of each border.
fn softSquareWave(x: f32, width: f32) -> f32 {
  let inside = fract(x);
  let border = min(inside, 1.0 - inside);
  let parity = select(-1.0, 1.0, (i32(floor(x)) & 1) == 0);
  return parity*smoothstep(0.0, 1.0, clamp(border/width, 0.0, 1.0)*0.5 + 0.5)*2.0 - parity;
}

@compute @workgroup_size(8, 8)
fn checker(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let p = texelUv(id.xy, size)*params.squares;

  // Never sharper than half a texel either side of a border.
  let width = max(params.softness, 0.5*params.squares/f32(size.x));
  let value = 0.5 + 0.5*softSquareWave(p.x, width)*softSquareWave(p.y, width);
  textureStore(destination, id.xy, vec4f(value, 0.0, 0.0, 0.0));
}
