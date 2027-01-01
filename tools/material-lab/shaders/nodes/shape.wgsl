// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Shape: one primitive centered in each of `tiling` × `tiling` cells. Sizes are in cell units (a size of 1 spans the
// cell). Each texel also checks the eight neighboring cells, so shapes that reach past their cell (large, soft or
// turned) merge with their neighbors instead of being cut off at the cell border, and the result tiles.

struct Params {
  shape: u32,
  profile: u32,
  tiling: f32,

  // Half the shape's width (its radius), in cells.
  radius: f32,
  softness: f32,

  // Square: corner radius as a share of the radius (0…1).
  corner: f32,

  // Ring: half the band's width, in cells.
  halfThickness: f32,
  sides: f32,

  // Star: the valleys' radius as a share of the matching polygon's.
  inner: f32,

  // Radians, clockwise on screen.
  rotation: f32,
  pad0: u32,
  pad1: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var destination: texture_storage_2d<r32float, write>;

const SHAPE_CIRCLE = 0u;
const SHAPE_SQUARE = 1u;
const SHAPE_RING = 2u;
const SHAPE_POLYGON = 3u;
const SHAPE_STAR = 4u;
const SHAPE_CONE = 5u;
const SHAPE_PYRAMID = 6u;
const SHAPE_GAUSSIAN = 7u;

const PROFILE_FLAT = 0u;
const PROFILE_BEVEL = 1u;
const PROFILE_DOME = 2u;

fn roundedSquareDistance(p: vec2f, halfSize: f32, cornerRadius: f32) -> f32 {
  let q = abs(p) - halfSize + cornerRadius;
  return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - cornerRadius;
}

fn segmentDistance(p: vec2f, a: vec2f, b: vec2f) -> f32 {
  let edge = b - a;
  let along = clamp(dot(p - a, edge)/dot(edge, edge), 0.0, 1.0);
  return length(p - a - edge*along);
}

/**
 * Signed distance to a regular star with `points` points of radius
 * `radius`; valleys at `inner` times the radius of the matching polygon's
 * edge midpoints, so 1 gives the polygon itself. A point faces up.
 */
fn starDistance(p: vec2f, points: f32, radius: f32, inner: f32) -> f32 {
  let half = PI/points;

  // Fold into the half-sector between a point (at angle 0) and a valley.
  let angle = atan2(p.x, -p.y);
  let folded = abs(angle - 2.0*half*round(angle/(2.0*half)));
  let q = length(p)*vec2f(cos(folded), sin(folded));

  let tip = vec2f(radius, 0.0);
  let valley = radius*cos(half)*inner*vec2f(cos(half), sin(half));
  let nextTip = radius*vec2f(cos(2.0*half), sin(2.0*half));

  // The valley may be concave, so the next point's edge can be the nearer one.
  let distance = min(segmentDistance(q, tip, valley), segmentDistance(q, valley, nextTip));
  let edge = valley - tip;
  let inside = edge.x*(q.y - tip.y) - edge.y*(q.x - tip.x) > 0.0;
  return select(distance, -distance, inside);
}

/**
 * Signed distance (negative inside) for the outline shapes, and the
 * deepest a point can be inside, which scales bevels and domes.
 */
struct Outline {
  distance: f32,
  depth: f32,
}

fn outline(p: vec2f) -> Outline {
  let radius = params.radius;
  switch(params.shape) {
    case SHAPE_SQUARE: {
      return Outline(roundedSquareDistance(p, radius, params.corner*radius), radius);
    }
    case SHAPE_RING: {
      let t = params.halfThickness;
      return Outline(abs(length(p) - radius + t) - t, t);
    }
    case SHAPE_POLYGON: {
      return Outline(starDistance(p, params.sides, radius, 1.0), radius*cos(PI/params.sides));
    }
    case SHAPE_STAR: {
      let half = PI/params.sides;
      return Outline(starDistance(p, params.sides, radius, params.inner), radius*cos(half)*params.inner*cos(half));
    }
    default: {
      return Outline(length(p) - radius, radius);
    }
  }
}

fn outlineValue(p: vec2f, halfTexel: f32) -> f32 {
  let form = outline(p);
  if(params.profile == PROFILE_FLAT) {
    let soft = max(params.softness*0.5, halfTexel);
    return 1.0 - smoothstep(-soft, soft, form.distance);
  }

  // Bevel and dome: a slope from the outline in to `softness` of the depth.
  let width = max(params.softness*form.depth, halfTexel);
  let rise = clamp(-form.distance/width, 0.0, 1.0);
  if(params.profile == PROFILE_DOME) {
    return sqrt(rise*(2.0 - rise));
  }
  return rise;
}

fn shapeValue(p: vec2f, halfTexel: f32) -> f32 {
  let radius = max(params.radius, 1e-4);
  switch(params.shape) {
    case SHAPE_CONE: {
      return clamp(1.0 - length(p)/radius, 0.0, 1.0);
    }
    case SHAPE_PYRAMID: {
      let a = abs(p);
      return clamp(1.0 - max(a.x, a.y)/radius, 0.0, 1.0);
    }
    case SHAPE_GAUSSIAN: {
      let spread = radius*0.5;
      return exp(-dot(p, p)/(2.0*spread*spread));
    }
    default: {
      return outlineValue(p, halfTexel);
    }
  }
}

@compute @workgroup_size(8, 8)
fn shape(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let p = texelUv(id.xy, size)*params.tiling;
  let local = p - floor(p) - 0.5;
  let halfTexel = 0.5*params.tiling/f32(size.x);

  // Gaussians add up smoothly; the others merge where they overlap.
  var value = 0.0;
  for(var y = -1; y <= 1; y++) {
    for(var x = -1; x <= 1; x++) {
      let offset = local - vec2f(f32(x), f32(y));
      let contribution = shapeValue(rotate2(offset, -params.rotation), halfTexel);
      if(params.shape == SHAPE_GAUSSIAN) {
        value += contribution;
      }
      else {
        value = max(value, contribution);
      }
    }
  }
  textureStore(destination, id.xy, vec4f(clamp(value, 0.0, 1.0), 0.0, 0.0, 0.0));
}
