// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Splatter: one stamp per cell of a `count` × `count` grid, jittered off the cell center, with its own size, rotation
// and value. Each texel checks every cell within `reach` (picked on the CPU so the largest stamp can reach it); cells
// wrap, so stamps cross the tile's edges and it tiles. Sizes are in cells. The stamp is the `pattern` input when wired
// (read in the stamp's own 0…1 square) or a built-in round, square or star.

struct Params {
  count: i32,
  reach: i32,
  shape: u32,
  blend: u32,
  size: f32,
  sizeVariation: f32,
  rotationVariation: f32,
  valueVariation: f32,
  jitter: f32,
  softness: f32,
  usePattern: u32,
  seed: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var pattern: texture_2d<f32>;
@group(0) @binding(3) var destination: texture_storage_2d<r32float, write>;

const SHAPE_ROUND = 0u;
const SHAPE_SQUARE = 1u;
const SHAPE_STAR = 2u;

const BLEND_ADD = 1u;

const STAMP_SALT = 0x5bd1e995u;

// Built-in star: five points, valleys at 0.55 of the matching pentagon's.
const STAR_POINTS = 5.0;
const STAR_INNER = 0.55;

fn segmentDistance(p: vec2f, a: vec2f, b: vec2f) -> f32 {
  let edge = b - a;
  let along = clamp(dot(p - a, edge)/dot(edge, edge), 0.0, 1.0);
  return length(p - a - edge*along);
}

// Signed distance to a star of radius `radius`, one point facing up.
fn starDistance(p: vec2f, radius: f32) -> f32 {
  let half = PI/STAR_POINTS;
  let angle = atan2(p.x, -p.y);
  let folded = abs(angle - 2.0*half*round(angle/(2.0*half)));
  let q = length(p)*vec2f(cos(folded), sin(folded));
  let tip = vec2f(radius, 0.0);
  let valley = radius*cos(half)*STAR_INNER*vec2f(cos(half), sin(half));
  let nextTip = radius*vec2f(cos(2.0*half), sin(2.0*half));
  let distance = min(segmentDistance(q, tip, valley), segmentDistance(q, valley, nextTip));
  let edge = valley - tip;
  let inside = edge.x*(q.y - tip.y) - edge.y*(q.x - tip.x) > 0.0;
  return select(distance, -distance, inside);
}

/**
 * The built-in stamp at `local` (-0.5…0.5 across the stamp). Softness
 * fades from the outline inward, up to the whole radius, so a stamp never
 * spills past its square.
 */
fn builtInStamp(local: vec2f, halfTexel: f32) -> f32 {
  var distance = 0.0;
  switch(params.shape) {
    case SHAPE_SQUARE: {
      let a = abs(local);
      distance = max(a.x, a.y) - 0.5;
    }
    case SHAPE_STAR: {
      distance = starDistance(local, 0.5);
    }
    default: {
      distance = length(local) - 0.5;
    }
  }
  return 1.0 - smoothstep(-0.5*params.softness - halfTexel, halfTexel, distance);
}

/**
 * The wired pattern at `local`; when the stamp is much smaller than the
 * pattern, four taps over its footprint keep it from sparkling.
 */
fn patternStamp(local: vec2f, footprint: f32) -> f32 {
  if(any(abs(local) > vec2f(0.5))) {
    return 0.0;
  }
  let uv = local + 0.5;
  if(footprint*f32(textureDimensions(pattern).x) < 1.5) {
    return sampleWrapped(pattern, uv).r;
  }
  let o = 0.25*footprint;
  return 0.25*(sampleWrapped(pattern, uv + vec2f(-o, -o)).r + sampleWrapped(pattern, uv + vec2f(o, -o)).r
    + sampleWrapped(pattern, uv + vec2f(-o, o)).r + sampleWrapped(pattern, uv + vec2f(o, o)).r);
}

@compute @workgroup_size(8, 8)
fn splatter(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let p = texelUv(id.xy, size)*f32(params.count);
  let cell = vec2i(floor(p));
  let f = p - floor(p);

  // One output texel, in cells.
  let texel = f32(params.count)/f32(size.x);

  var value = 0.0;
  for(var y = -params.reach; y <= params.reach; y++) {
    for(var x = -params.reach; x <= params.reach; x++) {
      let neighbor = vec2i(x, y);
      let wrapped = wrapCell(cell + neighbor, vec2i(params.count));
      let placement = randomCell4(wrapped, params.seed);
      let traits = randomCell2(wrapped, params.seed ^ STAMP_SALT);

      let center = vec2f(neighbor) + 0.5 + (placement.xy - 0.5)*params.jitter;
      let scale = max(params.size*(1.0 - params.sizeVariation*placement.z), 1e-4);
      let rotation = params.rotationVariation*placement.w*TAU;
      let local = rotate2(f - center, -rotation)/scale;
      if(any(abs(local) > vec2f(0.75))) {
        continue;
      }

      var stamp = 0.0;
      if(params.usePattern == 1u) {
        stamp = patternStamp(local, texel/scale);
      }
      else {
        stamp = builtInStamp(local, 0.5*texel/scale);
      }
      let contribution = stamp*(1.0 - params.valueVariation*traits.x);
      if(params.blend == BLEND_ADD) {
        value += contribution;
      }
      else {
        value = max(value, contribution);
      }
    }
  }
  textureStore(destination, id.xy, vec4f(clamp(value, 0.0, 1.0), 0.0, 0.0, 0.0));
}
