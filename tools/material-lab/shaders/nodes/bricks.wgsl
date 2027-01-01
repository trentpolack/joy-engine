// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Bricks: `columns` × `rows` bricks with alternate rows shifted by `offset` bricks. Whole counts on both axes make the
// wall tile; an even row count keeps a running bond unbroken across the seam.
//
// Lengths are in brick heights, so mortar and bevels look the same on long and short bricks. Height is 0 in the mortar
// and rises over the bevel to each brick's top (lowered by a random amount for variation).

struct Params {
  columns: i32,
  rows: i32,
  offset: f32,

  // Half the mortar gap, in brick heights.
  mortar: f32,

  // Width of the edge slope, in brick heights.
  bevel: f32,
  variation: f32,
  profile: u32,
  seed: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var height: texture_storage_2d<r32float, write>;
@group(0) @binding(3) var brickIds: texture_storage_2d<r32float, write>;
@group(0) @binding(4) var mask: texture_storage_2d<r32float, write>;

const PROFILE_ROUNDED = 0u;
const PROFILE_BEVEL = 1u;
const PROFILE_PILLOW = 2u;

/**
 * Height across the edge slope, from 0 at the outline to 1 where the top
 * starts: an eased-out round, a straight chamfer, or an S-curve pillow.
 */
fn edgeProfile(rise: f32) -> f32 {
  let x = clamp(rise, 0.0, 1.0);
  switch(params.profile) {
    case PROFILE_BEVEL: {
      return x;
    }
    case PROFILE_PILLOW: {
      return x*x*(3.0 - 2.0*x);
    }
    default: {
      return sin(x*PI*0.5);
    }
  }
}

/**
 * Height over a face, from how far a point is in from each side. The
 * chamfer follows the nearest side (crisp mitres at the corners); the
 * rounded profiles multiply the sides' profiles, so corners round over
 * smoothly while the footprint stays rectangular.
 */
fn faceHeight(inset: vec2f, bevel: f32) -> f32 {
  if(params.profile == PROFILE_BEVEL) {
    return edgeProfile(min(inset.x, inset.y)/bevel);
  }
  return edgeProfile(inset.x/bevel)*edgeProfile(inset.y/bevel);
}

@compute @workgroup_size(8, 8)
fn bricks(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(height);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let rows = f32(params.rows);
  let columns = f32(params.columns);

  let y = uv.y*rows;
  let row = i32(floor(y));
  let x = uv.x*columns + select(0.0, params.offset, (row & 1) == 1);
  let brick = wrapCell(vec2i(i32(floor(x)), row), vec2i(params.columns, params.rows));

  // Centered position in the brick, in brick heights.
  let aspect = rows/columns;
  let local = (vec2f(fract(x), fract(y)) - 0.5)*vec2f(aspect, 1.0);
  let halfFace = max(vec2f(aspect*0.5, 0.5) - params.mortar, vec2f(0.0));

  // Half a texel in brick heights: the softest an edge gets before aliasing.
  let halfTexel = 0.5*rows/f32(size.y);
  let bevel = max(params.bevel, halfTexel);

  let inset = halfFace - abs(local);

  let random = randomCell2(brick, params.seed);
  let top = 1.0 - params.variation*random.y;
  let value = faceHeight(inset, bevel)*top;
  let face = smoothstep(-halfTexel, halfTexel, min(inset.x, inset.y));

  textureStore(height, id.xy, vec4f(value, 0.0, 0.0, 0.0));
  textureStore(brickIds, id.xy, vec4f(random.x, 0.0, 0.0, 0.0));
  textureStore(mask, id.xy, vec4f(face, 0.0, 0.0, 0.0));
}
