// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Glazed ceramic tiles: a square or offset grid with bevelled edges, each tile slightly tilted (so reflections break up
// tile to tile) and varied, with crazing in the glaze and gritty grout.

struct Params {
  tileColor: vec4f,
  groutColor: vec4f,
  columns: i32,
  rows: i32,
  grout: f32,
  bevel: f32,
  offset: f32,
  variation: f32,
  glaze: f32,
  groutRoughness: f32,
  tilt: f32,
  crazing: f32,
  seed: u32,
  pad0: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var albedoOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(3) var surfaceOut: texture_storage_2d<rgba32float, write>;

@compute @workgroup_size(8, 8)
fn tiles(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(albedoOut);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let counts = vec2f(f32(params.columns), f32(params.rows));
  let rowCoordinate = uv.y*counts.y;
  let row = floor(rowCoordinate);
  let columnCoordinate = uv.x*counts.x + params.offset*f32(i32(row) % 2);
  let column = floor(columnCoordinate);
  let tileSize = 1.0/counts;
  let cellPosition = vec2f(fract(columnCoordinate), fract(rowCoordinate)) - 0.5;
  let local = cellPosition*tileSize;
  let tile = vec2i(i32(column) % params.columns, i32(row));
  let random = randomCell4(tile, params.seed);

  let extent = tileSize*0.5 - params.grout*0.5;
  let distance = roundedBox(local, extent, params.bevel);
  let inside = smoothstep(0.0, max(params.bevel, 0.0005), -distance);
  let solid = step(distance, 0.0);

  // A pillowed bevel and a small random tilt per tile.
  let tilt = dot(cellPosition, random.yz - 0.5)*0.3*params.tilt;
  let tileHeight = 0.8 + tilt + (random.x - 0.5)*0.04*params.tilt;
  let groutHeight = 0.25 + (fbm01(uv, params.columns*16, 4, 0.6, params.seed ^ 0x3131u) - 0.5)*0.06;
  let blend = inside*solid;
  let height = mix(groutHeight, tileHeight, blend);

  // Glaze: varied color, slight cloudiness, crazing lines that catch dirt.
  let cloud = fbm01(uv, params.columns*3, 4, 0.5, params.seed ^ 0x4545u);
  var tileColor = varyColor(params.tileColor.rgb, params.variation, random.xyz)*(0.94 + 0.12*cloud);
  let craze = cellular(uv*vec2f(f32(params.columns*5)), vec2i(params.columns*5), 0.9, params.seed ^ 0x6767u).w;
  let crazeLine = (1.0 - smoothstep(0.0, 0.04, craze))*params.crazing;
  tileColor = mix(tileColor, tileColor*0.55, crazeLine*0.5);
  let grit = fbm01(uv, params.columns*24, 3, 0.7, params.seed ^ 0x8989u);
  let groutColor = params.groutColor.rgb*(0.85 + 0.3*grit);
  let color = mix(groutColor, tileColor, blend);

  let tileRoughness = clamp(params.glaze + (cloud - 0.5)*0.06 + crazeLine*0.2, 0.0, 1.0);
  let roughness = mix(params.groutRoughness, tileRoughness, blend);
  textureStore(albedoOut, id.xy, vec4f(clamp(color, vec3f(0.0), vec3f(1.0)), 1.0));
  textureStore(surfaceOut, id.xy, clamp(vec4f(height, roughness, 0.0, 1.0), vec4f(0.0), vec4f(1.0)));
}
