// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Tiles: square tiles in a grid, 2 × 1 planks in a herringbone, or hexagons, with grout between them. Lengths are in
// tile widths (the plank width for herringbone, flat-to-flat for hexagons).
//
// Tiling: the grid has `countX` tiles across. Herringbone works on a grid of `countX` plank widths whose pattern
// repeats every four, so the count is a multiple of four. Hexagons can't fill a square exactly: `countX` across and an
// even `countY` rows, stretched a little to fit.

struct Params {
  arrangement: u32,
  countX: i32,
  countY: i32,
  profile: u32,

  // Half the grout gap and the edge slope's width, in tile widths.
  grout: f32,
  bevel: f32,
  variation: f32,
  seed: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var height: texture_storage_2d<r32float, write>;
@group(0) @binding(3) var tileIds: texture_storage_2d<r32float, write>;
@group(0) @binding(4) var mask: texture_storage_2d<r32float, write>;

const LAYOUT_GRID = 0u;
const LAYOUT_HERRINGBONE = 1u;
const LAYOUT_HEXAGON = 2u;

const PROFILE_ROUNDED = 0u;
const PROFILE_BEVEL = 1u;
const PROFILE_PILLOW = 2u;

const SQRT3 = 1.73205080757;

/**
 * Which tile a texel is on: how far it is in from each pair of opposite
 * sides of the tile's face (grout already taken off; boxes use two pairs,
 * hexagons three) and a key that names the tile the same in every repeat.
 */
struct TileHit {
  inset: vec3f,
  key: vec2i,
}

// Stands in for the missing third pair of sides on boxes.
const NO_SIDE = 1e6;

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
 * Height over a face. The chamfer follows the nearest side (crisp mitres
 * at the corners); the rounded profiles multiply the sides' profiles, so
 * corners round over smoothly while the footprint keeps its shape.
 */
fn faceHeight(inset: vec3f, bevel: f32) -> f32 {
  if(params.profile == PROFILE_BEVEL) {
    return edgeProfile(min(inset.x, min(inset.y, inset.z))/bevel);
  }
  return edgeProfile(inset.x/bevel)*edgeProfile(inset.y/bevel)*edgeProfile(inset.z/bevel);
}

fn boxInset(p: vec2f, halfSize: vec2f) -> vec3f {
  return vec3f(halfSize - params.grout - abs(p), NO_SIDE);
}

fn gridTile(uv: vec2f) -> TileHit {
  let p = uv*f32(params.countX);
  let cell = vec2i(floor(p));
  return TileHit(boxInset(p - floor(p) - 0.5, vec2f(0.5)), wrapCell(cell, vec2i(params.countX)));
}

/**
 * Herringbone of 2 × 1 planks. Every unit square belongs to one plank:
 * planks run in diagonal staircases (horizontal, vertical, horizontal…),
 * and each staircase is the last shifted by (1, -1). Along a staircase
 * x + y advances by 4 per pair of planks, which picks the plank; x - y
 * picks the staircase.
 */
fn herringboneTile(uv: vec2f) -> TileHit {
  let p = uv*f32(params.countX);
  let cell = vec2i(floor(p));
  let s = cell.x + cell.y;
  let phase = wrapInteger(s, 4);

  // Along the first staircase, x - y runs 0, 1, 0, -1 over the four phases.
  let firstStaircase = select(0, 2 - phase, (phase & 1) == 1);
  let staircase = (cell.x - cell.y - firstStaircase)/2;
  let pair = (s - phase)/4;

  var origin = vec2i(2*pair + staircase, 2*pair - staircase);
  var halfSize = vec2f(1.0, 0.5);
  if(phase >= 2) {
    origin += vec2i(1);
    halfSize = vec2f(0.5, 1.0);
  }
  let center = vec2f(origin) + halfSize;
  return TileHit(boxInset(p - center, halfSize), wrapCell(origin, vec2i(params.countX)));
}

/**
 * Hexagons in offset rows, with flat sides left and right. Centers form
 * two rectangular lattices (even and odd rows); the nearer center wins.
 */
fn hexagonTile(uv: vec2f) -> TileHit {
  let p = vec2f(uv.x*f32(params.countX), uv.y*f32(params.countY)*SQRT3*0.5);
  let even = vec2f(round(p.x), round(p.y/SQRT3)*SQRT3);
  let odd = vec2f(floor(p.x) + 0.5, (floor(p.y/SQRT3) + 0.5)*SQRT3);
  let useOdd = length(p - odd) < length(p - even);
  let center = select(even, odd, useOdd);
  let row = select(2*i32(round(p.y/SQRT3)), 2*i32(floor(p.y/SQRT3)) + 1, useOdd);
  let column = i32(floor(center.x));

  // In from the three pairs of sides, whose normals are 60° apart.
  let q = p - center;
  let across = vec3f(abs(q.x), abs(0.5*q.x + 0.5*SQRT3*q.y), abs(0.5*q.x - 0.5*SQRT3*q.y));
  let inset = vec3f(0.5 - params.grout) - across;
  return TileHit(inset, wrapCell(vec2i(column, row), vec2i(params.countX, params.countY)));
}

@compute @workgroup_size(8, 8)
fn tiles(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(height);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);

  // Half a texel in tile widths: the softest an edge gets before aliasing.
  let halfTexel = 0.5*f32(params.countX)/f32(size.x);
  let bevel = max(params.bevel, halfTexel);

  var hit: TileHit;
  switch(params.arrangement) {
    case LAYOUT_HERRINGBONE: {
      hit = herringboneTile(uv);
    }
    case LAYOUT_HEXAGON: {
      hit = hexagonTile(uv);
    }
    default: {
      hit = gridTile(uv);
    }
  }

  let random = randomCell2(hit.key, params.seed);
  let top = 1.0 - params.variation*random.y;
  let value = faceHeight(hit.inset, bevel)*top;
  let face = smoothstep(-halfTexel, halfTexel, min(hit.inset.x, min(hit.inset.y, hit.inset.z)));

  textureStore(height, id.xy, vec4f(value, 0.0, 0.0, 0.0));
  textureStore(tileIds, id.xy, vec4f(random.x, 0.0, 0.0, 0.0));
  textureStore(mask, id.xy, vec4f(face, 0.0, 0.0, 0.0));
}
