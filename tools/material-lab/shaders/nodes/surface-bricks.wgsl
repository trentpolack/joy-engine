// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// A brick wall: running bond with chipped, bevelled bricks that vary in color, height and tilt, sandy recessed mortar,
// and fine surface grain.

struct Params {
  brickColor: vec4f,
  mortarColor: vec4f,
  rows: i32,
  columns: i32,
  mortar: f32,
  bevel: f32,
  offset: f32,
  variation: f32,
  roughness: f32,
  mortarRoughness: f32,
  wear: f32,
  unevenness: f32,
  seed: u32,
  pad0: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var albedoOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(3) var surfaceOut: texture_storage_2d<rgba32float, write>;

@compute @workgroup_size(8, 8)
fn bricks(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(albedoOut);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let counts = vec2f(f32(params.columns), f32(params.rows));

  // Which brick, and where inside it (centered, in texture units).
  let rowCoordinate = uv.y*counts.y;
  let row = floor(rowCoordinate);
  let shift = params.offset*f32(i32(row) % 2);
  let columnCoordinate = uv.x*counts.x + shift;
  let column = floor(columnCoordinate);
  let brickSize = 1.0/counts;
  let local = (vec2f(fract(columnCoordinate), fract(rowCoordinate)) - 0.5)*brickSize;
  let brick = vec2i(i32(column) % params.columns, i32(row));
  let random = randomCell4(brick, params.seed);

  // Chipped edges: noise pushes the brick outline in and out.
  let chip = fbm01(uv, params.columns*6, 4, 0.55, params.seed ^ 0x1234u) - 0.5;
  let extent = brickSize*0.5 - params.mortar*0.5;
  let distance = roundedBox(local, extent, params.bevel*0.5) + chip*params.wear*params.mortar*1.6;
  let inside = smoothstep(0.0, max(params.bevel, 0.0005), -distance);
  let solid = step(distance, 0.0);

  // Brick top: varied height and a slight random tilt, plus grain.
  let grain = fbm01(uv, params.columns*24, 5, 0.5, params.seed ^ 0x9e37u);
  let pits = smoothstep(0.62, 0.8, fbm01(uv, params.columns*12, 3, 0.6, params.seed ^ 0x5151u));
  let tilt = dot(local/brickSize, random.yz - 0.5)*0.16*params.unevenness;
  let brickHeight = 0.72 + (random.x - 0.5)*0.12*params.unevenness + tilt + (grain - 0.5)*0.06 - pits*0.05*params.wear;
  let mortarHeight = 0.18 + (fbm01(uv, params.columns*20, 4, 0.6, params.seed ^ 0x7777u) - 0.5)*0.08;
  let height = mix(mortarHeight, brickHeight, inside*solid);

  // Color: each brick varies; some come out of the kiln darker; the face is mottled; mortar is sandy.
  var brickColor = varyColor(params.brickColor.rgb, params.variation, random.xyz);
  if(random.w < 0.12*params.variation) {
    brickColor *= 0.62;
  }
  brickColor *= 0.82 + 0.36*grain;
  brickColor = mix(brickColor, brickColor*0.7, pits*0.6);
  let sand = fbm01(uv, params.columns*32, 3, 0.7, params.seed ^ 0x2222u);
  let mortarColor = params.mortarColor.rgb*(0.85 + 0.3*sand);
  let blend = inside*solid;
  let color = mix(mortarColor, brickColor, blend);

  let brickRoughness = clamp(params.roughness + (grain - 0.5)*0.12 + pits*0.08, 0.0, 1.0);
  let roughness = mix(params.mortarRoughness, brickRoughness, blend);
  textureStore(albedoOut, id.xy, vec4f(clamp(color, vec3f(0.0), vec3f(1.0)), 1.0));
  textureStore(surfaceOut, id.xy, clamp(vec4f(height, roughness, 0.0, 1.0), vec4f(0.0), vec4f(1.0)));
}
