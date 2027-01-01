// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Wooden planks: boards running across the tile with staggered joints, a different stretch of grain in every board
// (growth rings bent by noise, fine pores, the odd knot), small gaps, and a varnish whose roughness varies with wear.

struct Params {
  lightColor: vec4f,
  darkColor: vec4f,
  planks: i32,
  segments: i32,
  gap: f32,
  grain: f32,
  rings: f32,
  knots: f32,
  variation: f32,
  finish: f32,
  wear: f32,
  bevel: f32,
  seed: u32,
  pad0: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var albedoOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(3) var surfaceOut: texture_storage_2d<rgba32float, write>;

@compute @workgroup_size(8, 8)
fn planks(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(albedoOut);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let plankCount = f32(params.planks);
  let segmentCount = f32(params.segments);

  // Boards run along x. Each row of boards has its joints shifted by a random whole fraction, so the pattern still
  // tiles.
  let rowCoordinate = uv.y*plankCount;
  let row = floor(rowCoordinate);
  let rowRandom = randomCell4(vec2i(0, i32(row)), params.seed);
  let shift = floor(rowRandom.x*segmentCount*4.0)/(segmentCount*4.0);
  let alongCoordinate = (uv.x + shift)*segmentCount;
  let segment = floor(alongCoordinate);
  let board = vec2i(i32(segment) % params.segments, i32(row));
  let random = randomCell4(board, params.seed ^ 0xabcdu);
  let boardSize = vec2f(1.0/segmentCount, 1.0/plankCount);
  let local = (vec2f(fract(alongCoordinate), fract(rowCoordinate)) - 0.5)*boardSize;

  let distance = roundedBox(local, boardSize*0.5 - params.gap*0.5, params.bevel*0.5);
  let inside = smoothstep(0.0, max(params.bevel, 0.0004), -distance);
  let solid = step(distance, 0.0);

  // Grain: rings across the board, bent by stretched noise; each board samples a different place in the log (whole-cell
  // offsets keep tiling).
  let offsetCells = vec2f(floor(random.xy*64.0));
  let across = (local.y/boardSize.y + 0.5);
  let bend = fbmStretched(uv + offsetCells/vec2f(f32(params.segments), f32(params.planks*16)), vec2i(params.segments, params.planks*16), 4, 0.5, params.seed ^ 0x77u);
  let ringPhase = (across*params.rings*(0.6 + random.z*0.8) + bend*2.2*params.grain + random.w*7.0);
  let ring = pow(abs(sin(ringPhase*PI)), 2.5);

  // Knots: a few dark ellipses that pull the rings around them.
  let knotCell = cellular(uv*vec2f(f32(params.segments*2), f32(params.planks)), vec2i(params.segments*2, params.planks), 1.0, params.seed ^ 0x5eedu);
  let knot = (1.0 - smoothstep(0.0, 0.22, knotCell.x))*step(1.0 - params.knots, knotCell.z);
  let pores = fbmStretched(uv, vec2i(params.segments*2, params.planks*96), 3, 0.6, params.seed ^ 0x1f1fu);
  let figure = clamp(ring*0.75 + (pores - 0.5)*0.5 + knot*0.9, 0.0, 1.0);

  var woodColor = mix(params.lightColor.rgb, params.darkColor.rgb, figure);
  woodColor = varyColor(woodColor, params.variation, random.xyz);

  // Varnish wears through along the middle of boards and in streaks.
  let wearMask = smoothstep(0.55, 0.85, fbmStretched(uv, vec2i(params.segments*2, params.planks*4), 4, 0.5, params.seed ^ 0x3c3cu))*params.wear;
  let gapColor = params.darkColor.rgb*0.25;
  let blend = inside*solid;
  let color = mix(gapColor, mix(woodColor, woodColor*1.08, wearMask), blend);

  let boardHeight = 0.8 + (random.x - 0.5)*0.05 + (pores - 0.5)*0.025 - ring*0.015 - knot*0.03;
  let height = mix(0.2, boardHeight, blend);
  let roughness = mix(0.9, clamp(params.finish + wearMask*0.35 + (pores - 0.5)*0.1 + knot*0.1, 0.0, 1.0), blend);
  textureStore(albedoOut, id.xy, vec4f(clamp(color, vec3f(0.0), vec3f(1.0)), 1.0));
  textureStore(surfaceOut, id.xy, clamp(vec4f(height, roughness, 0.0, 1.0), vec4f(0.0), vec4f(1.0)));
}
