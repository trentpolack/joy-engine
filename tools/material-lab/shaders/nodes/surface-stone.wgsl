// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Stones set in a bed: cobbles (domed), flagstones (flat with chipped bevels) or a rubble wall (irregular, rough).
// Built on tileable Voronoi cells, each stone with its own color, height and grain.

struct Params {
  stoneColor: vec4f,
  gapColor: vec4f,
  scale: i32,
  style: u32,
  gap: f32,
  roundness: f32,
  variation: f32,
  roughness: f32,
  cracks: f32,
  irregularity: f32,
  seed: u32,
  pad0: u32,
  pad1: u32,
  pad2: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var albedoOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(3) var surfaceOut: texture_storage_2d<rgba32float, write>;

const STYLE_COBBLES = 0u;
const STYLE_FLAGSTONES = 1u;
const STYLE_RUBBLE = 2u;

@compute @workgroup_size(8, 8)
fn stone(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(albedoOut);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let cells = params.scale;

  // Wobble the lookup so stone outlines aren't straight Voronoi edges.
  let wobble = vec2f(fbm01(uv, cells*2, 3, 0.5, params.seed ^ 0x10u), fbm01(uv, cells*2, 3, 0.5, params.seed ^ 0x20u)) - 0.5;
  let p = uv*f32(cells) + wobble*0.5*params.irregularity;
  let jitter = select(0.85, 0.65, params.style == STYLE_FLAGSTONES);
  let cell = cellular(p, vec2i(cells), jitter, params.seed);
  let edge = cell.w;
  let stoneId = cell.z;

  // Distance into the stone from its edge, in cells, past the gap.
  let gapHalf = params.gap*f32(cells)*0.5;
  let depth = edge - gapHalf;
  let solid = step(0.0, depth);
  var profile = 0.0;
  switch params.style {
    case STYLE_FLAGSTONES: {
      profile = smoothstep(0.0, 0.08 + 0.2*params.roundness, depth);
    }
    case STYLE_RUBBLE: {
      profile = smoothstep(0.0, 0.25, depth)*(0.75 + 0.5*fbm01(uv, cells*6, 4, 0.6, params.seed ^ 0x30u));
    }
    default: {
      profile = pow(smoothstep(0.0, 0.2 + 0.5*params.roundness, depth), 0.6);
    }
  }

  let grain = fbm01(uv, cells*10, 5, 0.55, params.seed ^ 0x40u);
  let crackCell = cellular(uv*f32(cells*3), vec2i(cells*3), 1.0, params.seed ^ 0x50u);
  let crack = (1.0 - smoothstep(0.0, 0.035, crackCell.w))*step(0.55, fbm01(uv, cells*2, 2, 0.5, params.seed ^ 0x60u))*params.cracks;

  let random = vec3f(stoneId, fract(stoneId*13.17), fract(stoneId*71.3));
  let stoneTop = 0.55 + (random.x - 0.5)*0.12;
  let stoneHeight = 0.2 + profile*(stoneTop - 0.2) + (grain - 0.5)*0.05 - crack*0.08;
  let bedHeight = 0.12 + (fbm01(uv, cells*12, 4, 0.6, params.seed ^ 0x70u) - 0.5)*0.06;
  let height = mix(bedHeight, stoneHeight, solid);

  var stoneColor = varyColor(params.stoneColor.rgb, params.variation, random)*(0.8 + 0.4*grain);
  stoneColor = mix(stoneColor, stoneColor*0.5, crack);
  let bedColor = params.gapColor.rgb*(0.8 + 0.4*fbm01(uv, cells*16, 3, 0.7, params.seed ^ 0x80u));
  let color = mix(bedColor, stoneColor, solid*smoothstep(0.0, 0.03, depth));

  let roughness = mix(0.95, clamp(params.roughness + (grain - 0.5)*0.15 + crack*0.1 - profile*0.05, 0.0, 1.0), solid);
  textureStore(albedoOut, id.xy, vec4f(clamp(color, vec3f(0.0), vec3f(1.0)), 1.0));
  textureStore(surfaceOut, id.xy, clamp(vec4f(height, roughness, 0.0, 1.0), vec4f(0.0), vec4f(1.0)));
}
