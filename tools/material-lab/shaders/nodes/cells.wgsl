// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Cells: tileable Voronoi (Worley) patterns. One point sits in each of the `scale` × `scale` lattice cells and the
// lattice wraps, so the cells repeat seamlessly. Distances are in cells. With the euclidean metric the edge distance is
// exact (to the bisector between the two nearest points), so stones and cracks keep an even width along every border.

struct Params {
  scale: i32,
  mode: u32,
  metric: u32,
  seed: u32,
  jitter: f32,
  edgeWidth: f32,
  softness: f32,
  pad0: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var destination: texture_storage_2d<r32float, write>;
@group(0) @binding(3) var cellIds: texture_storage_2d<r32float, write>;

const MODE_DISTANCE = 0u;
const MODE_SECOND = 1u;
const MODE_EDGES = 2u;
const MODE_STONES = 3u;
const MODE_CRACKS = 4u;
const MODE_FLAT = 5u;

const METRIC_EUCLIDEAN = 0u;
const METRIC_MANHATTAN = 1u;
const METRIC_CHEBYSHEV = 2u;

// Points can sit anywhere in their cell, so the nearest two may be two cells away; a 5 × 5 search never misses them.
const REACH = 2;

const ID_SALT = 0x2545f491u;

/**
 * What the search finds around one position.
 */
struct CellSearch {
  nearest: f32,
  second: f32,
  nearestOffset: vec2f,
  nearestCell: vec2i,
}

fn metricDistance(offset: vec2f) -> f32 {
  let a = abs(offset);
  switch(params.metric) {
    case METRIC_MANHATTAN: {
      // Scaled so the cells read about the same size as euclidean ones.
      return (a.x + a.y)*0.7;
    }
    case METRIC_CHEBYSHEV: {
      return max(a.x, a.y);
    }
    default: {
      return length(offset);
    }
  }
}

fn cellPoint(neighbor: vec2i, wrapped: vec2i) -> vec2f {
  return vec2f(neighbor) + 0.5 + (randomCell2(wrapped, params.seed) - 0.5)*params.jitter;
}

fn searchCells(cell: vec2i, f: vec2f, period: vec2i) -> CellSearch {
  var result = CellSearch(1e9, 1e9, vec2f(0.0), vec2i(0));
  for(var y = -REACH; y <= REACH; y++) {
    for(var x = -REACH; x <= REACH; x++) {
      let neighbor = vec2i(x, y);
      let wrapped = wrapCell(cell + neighbor, period);
      let offset = cellPoint(neighbor, wrapped) - f;
      let distance = metricDistance(offset);
      if(distance < result.nearest) {
        result.second = result.nearest;
        result.nearest = distance;
        result.nearestOffset = offset;
        result.nearestCell = wrapped;
      }
      else if(distance < result.second) {
        result.second = distance;
      }
    }
  }
  return result;
}

/**
 * Exact distance to the nearest border (euclidean), the cell across it,
 * and the stone height: every border's rounded shoulder multiplied
 * together, so corners round over instead of meeting in mitred ridges.
 */
struct Border {
  distance: f32,
  across: vec2i,
  stone: f32,
}

// A rounded shoulder from a border (0) up to a flat top (1).
fn shoulder(distance: f32, width: f32) -> f32 {
  return sin(clamp(distance/width, 0.0, 1.0)*PI*0.5);
}

fn nearestBorder(cell: vec2i, f: vec2f, period: vec2i, found: CellSearch, stoneWidth: f32) -> Border {
  var border = Border(1e9, found.nearestCell, 1.0);
  for(var y = -REACH; y <= REACH; y++) {
    for(var x = -REACH; x <= REACH; x++) {
      let neighbor = vec2i(x, y);
      let wrapped = wrapCell(cell + neighbor, period);
      let offset = cellPoint(neighbor, wrapped) - f;
      let between = offset - found.nearestOffset;
      if(dot(between, between) > 1e-6) {
        let distance = dot(0.5*(found.nearestOffset + offset), normalize(between));
        border.stone *= shoulder(distance, stoneWidth);
        if(distance < border.distance) {
          border.distance = distance;
          border.across = wrapped;
        }
      }
    }
  }
  return border;
}

fn cellValue(cell: vec2i) -> f32 {
  return randomCell(cell, params.seed ^ ID_SALT);
}

@compute @workgroup_size(8, 8)
fn cells(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let period = vec2i(params.scale);
  let p = texelUv(id.xy, size)*vec2f(period);
  let cell = vec2i(floor(p));
  let f = p - floor(p);
  let found = searchCells(cell, f, period);
  let ownValue = cellValue(found.nearestCell);

  // Half a texel, in cells: the narrowest a soft edge may get before it aliases.
  let halfTexel = 0.5*f32(params.scale)/f32(size.x);

  // Other metrics have no simple bisector; half the F2 - F1 gap stands in.
  let stoneWidth = max(params.edgeWidth, halfTexel);
  let gap = (found.second - found.nearest)*0.5;
  var border = Border(gap, found.nearestCell, shoulder(gap, stoneWidth));
  if(params.mode >= MODE_STONES && params.metric == METRIC_EUCLIDEAN) {
    border = nearestBorder(cell, f, period, found, stoneWidth);
  }

  var value = 0.0;
  switch(params.mode) {
    case MODE_SECOND: {
      value = found.second/1.2;
    }
    case MODE_EDGES: {
      value = (found.second - found.nearest)/max(params.edgeWidth, 1e-4);
    }
    case MODE_STONES: {
      value = border.stone;
    }
    case MODE_CRACKS: {
      let halfWidth = max(params.edgeWidth*0.5, halfTexel);
      let inner = halfWidth*(1.0 - params.softness);
      value = 1.0 - smoothstep(inner - halfTexel, halfWidth + halfTexel, border.distance);
    }
    case MODE_FLAT: {
      // Blend with the neighbor over a texel at the border so it doesn't stair-step.
      let across = select(cellValue(border.across), ownValue, all(border.across == found.nearestCell));
      value = mix(across, ownValue, 0.5 + 0.5*clamp(border.distance/halfTexel, 0.0, 1.0));
    }
    default: {
      value = found.nearest;
    }
  }
  textureStore(destination, id.xy, vec4f(clamp(value, 0.0, 1.0), 0.0, 0.0, 0.0));
  textureStore(cellIds, id.xy, vec4f(ownValue, 0.0, 0.0, 0.0));
}
