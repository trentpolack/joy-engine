// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Scratches: thin, tapered line segments scattered over a `grid` × `grid` lattice of cells, about `perCell` to a cell.
// Each texel checks every cell within `reach`, which the CPU picks so the longest scratch can reach it; cells wrap, so
// scratches cross the tile's edges and it tiles. Lengths are in tile widths.

struct Params {
  grid: i32,
  reach: i32,
  perCell: f32,
  length: f32,
  lengthVariation: f32,
  width: f32,

  // Radians, counter-clockwise on screen; spread 1 allows any direction.
  angle: f32,
  spread: f32,
  depthVariation: f32,
  seed: u32,
  pad0: u32,
  pad1: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var destination: texture_storage_2d<r32float, write>;

// Bounds the work per cell; the CPU grows the grid instead of exceeding it.
const MAX_PER_CELL = 16;

const COUNT_SALT = 0x1b873593u;
const SHAPE_SALT = 0x68bc21ebu;
const SCRATCH_STEP = 0x9e3779b9u;

fn scratchesIn(cell: vec2i) -> i32 {
  let whole = floor(params.perCell);
  let extra = select(0.0, 1.0, randomCell(cell, params.seed ^ COUNT_SALT) < params.perCell - whole);
  return min(i32(whole + extra), MAX_PER_CELL);
}

/**
 * How strongly one scratch covers a texel `offset` from its center (tile
 * widths). Scratches taper to points at both ends; a scratch thinner than
 * a texel is drawn a texel wide and fainter, so it doesn't break up.
 */
fn scratchCoverage(offset: vec2f, direction: vec2f, extent: f32, width: f32, texel: f32) -> f32 {
  let t = dot(offset, direction)/extent + 0.5;
  if(t <= 0.0 || t >= 1.0) {
    return 0.0;
  }
  let across = abs(dot(offset, vec2f(-direction.y, direction.x)));
  let halfWidth = 0.5*width*sqrt(sin(PI*t));
  let drawn = max(halfWidth, 0.5*texel);
  let edge = 1.0 - smoothstep(drawn - 0.5*texel, drawn + 0.5*texel, across);
  return edge*halfWidth/drawn;
}

@compute @workgroup_size(8, 8)
fn scratches(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let grid = f32(params.grid);
  let cell = vec2i(floor(uv*grid));
  let texel = 1.0/f32(size.x);

  // No scratch reaches further than this from its center, so most are skipped early.
  let halfReach = 0.5*params.length + params.width + texel;

  var value = 0.0;
  for(var y = -params.reach; y <= params.reach; y++) {
    for(var x = -params.reach; x <= params.reach; x++) {
      let neighbor = cell + vec2i(x, y);
      let wrapped = wrapCell(neighbor, vec2i(params.grid));
      let count = scratchesIn(wrapped);
      for(var k = 0; k < count; k++) {
        let salt = u32(k)*SCRATCH_STEP;
        let placement = randomCell4(wrapped, params.seed + salt);
        let center = (vec2f(neighbor) + placement.xy)/grid;
        if(length(uv - center) > halfReach) {
          continue;
        }
        let traits = randomCell2(wrapped, (params.seed ^ SHAPE_SALT) + salt);
        let angle = params.angle + (placement.z - 0.5)*params.spread*PI;
        let direction = vec2f(cos(angle), -sin(angle));
        let extent = max(params.length*(1.0 - params.lengthVariation*placement.w), texel);

        // Fainter scratches are narrower too.
        let depth = 1.0 - params.depthVariation*traits.x;
        let width = params.width*(0.5 + 0.5*depth);
        value = max(value, depth*scratchCoverage(uv - center, direction, extent, width, texel));
      }
    }
  }
  textureStore(destination, id.xy, vec4f(value, 0.0, 0.0, 0.0));
}
