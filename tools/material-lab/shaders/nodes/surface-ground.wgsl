// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Ground cover: soil or sand with pebbles of several sizes, small clods, dry cracks and damp patches that darken and
// smooth the surface.

struct Params {
  soilColor: vec4f,
  pebbleColor: vec4f,
  pebbles: f32,
  pebbleSize: f32,
  clods: f32,
  cracks: f32,
  moisture: f32,
  variation: f32,
  roughness: f32,
  seed: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var albedoOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(3) var surfaceOut: texture_storage_2d<rgba32float, write>;

/**
 * One layer of pebbles: domes at jittered cell points, present where the
 * cell's random value is under `density`. Returns (height, pebble id) with
 * height 0 where there's no pebble.
 */
fn pebbleLayer(uv: vec2f, cells: i32, density: f32, seed: u32) -> vec2f {
  let cell = cellular(uv*f32(cells), vec2i(cells), 0.9, seed);
  let radius = 0.28 + 0.2*fract(cell.z*17.3);
  let dome = sqrt(max(0.0, 1.0 - pow(cell.x/radius, 2.0)));
  let present = step(cell.z, density);
  return vec2f(dome*present, cell.z);
}

@compute @workgroup_size(8, 8)
fn ground(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(albedoOut);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let baseCells = max(2, i32(round(6.0/max(params.pebbleSize, 0.05))));

  let soil = fbm01(uv, 8, 6, 0.55, params.seed);
  let clod = billow(uv*vec2f(24.0), vec2i(24), Fractal(3, 0.5, params.seed ^ 0x9u, 0u))*params.clods;
  let crackCell = cellular(uv*6.0, vec2i(6), 1.0, params.seed ^ 0x12u);
  let crack = (1.0 - smoothstep(0.0, 0.03, crackCell.w))*params.cracks*(1.0 - params.moisture);

  // Pebbles in two sizes plus fine grit; they sit partly sunk in the soil.
  let large = pebbleLayer(uv, baseCells, params.pebbles*0.6, params.seed ^ 0x100u);
  let small = pebbleLayer(uv, baseCells*3, params.pebbles, params.seed ^ 0x200u);
  let grit = pebbleLayer(uv, baseCells*9, params.pebbles*0.8, params.seed ^ 0x300u);
  let largeHeight = large.x*0.36;
  let smallHeight = small.x*0.2;
  let gritHeight = grit.x*0.08;
  let pebble = max(max(largeHeight, smallHeight), gritHeight);
  var pebbleId = grit.y;
  if(smallHeight >= gritHeight && smallHeight >= largeHeight) {
    pebbleId = small.y;
  }
  if(largeHeight >= smallHeight && largeHeight >= gritHeight) {
    pebbleId = large.y;
  }

  let soilHeight = 0.32 + (soil - 0.5)*0.22 + (1.0 - clod)*0.07 - crack*0.15;
  let pebbleTop = 0.34 + pebble;
  let height = max(soilHeight, pebbleTop);
  let onPebble = smoothstep(-0.01, 0.01, pebbleTop - soilHeight)*step(0.005, pebble);

  // Damp patches gather in the low spots.
  let damp = clamp(params.moisture*1.4 - soil*0.6 + (0.4 - height)*0.8, 0.0, 1.0);
  let speckle = fbm01(uv, baseCells*24, 3, 0.6, params.seed ^ 0x400u);
  let soilColor = params.soilColor.rgb*(0.72 + 0.5*soil)*(0.9 + 0.2*speckle)*(1.0 - crack*0.5);
  let pebbleRandom = vec3f(pebbleId, fract(pebbleId*31.7), fract(pebbleId*7.13));
  let pebbleShade = 0.7 + 0.3*clamp(pebble*4.0, 0.0, 1.0);
  let pebbleColor = varyColor(params.pebbleColor.rgb, params.variation, pebbleRandom)*pebbleShade*(0.85 + 0.3*speckle);
  var color = mix(soilColor, pebbleColor, onPebble);
  color *= 1.0 - damp*0.45;

  var roughness = mix(clamp(params.roughness + (soil - 0.5)*0.1, 0.0, 1.0), 0.6, onPebble);
  roughness = mix(roughness, 0.25, damp*0.8);
  textureStore(albedoOut, id.xy, vec4f(clamp(color, vec3f(0.0), vec3f(1.0)), 1.0));
  textureStore(surfaceOut, id.xy, clamp(vec4f(height, roughness, 0.0, 1.0), vec4f(0.0), vec4f(1.0)));
}
