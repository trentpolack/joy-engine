// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Woven cloth: warp and weft threads in plain, twill or basket weave, each thread rounded and slightly irregular, with
// fuzz between them. Warp and weft can differ in color (denim, tartan-like two-tones).

struct Params {
  warpColor: vec4f,
  weftColor: vec4f,
  threads: i32,
  weave: u32,
  thickness: f32,
  fuzz: f32,
  irregularity: f32,
  roughness: f32,
  seed: u32,
  pad0: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var albedoOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(3) var surfaceOut: texture_storage_2d<rgba32float, write>;

const WEAVE_PLAIN = 0u;
const WEAVE_TWILL = 1u;
const WEAVE_BASKET = 2u;

/**
 * Whether the warp (vertical) thread is on top at this crossing.
 */
fn warpOnTop(cell: vec2i) -> bool {
  switch params.weave {
    case WEAVE_TWILL: {
      return wrapInteger(cell.x + cell.y, 4) < 2;
    }
    case WEAVE_BASKET: {
      return ((cell.x/2 + cell.y/2) % 2) == 0;
    }
    default: {
      return ((cell.x + cell.y) % 2) == 0;
    }
  }
}

@compute @workgroup_size(8, 8)
fn fabric(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(albedoOut);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let threads = f32(params.threads);

  // Irregular threads: each one wanders a little sideways.
  let wander = (vec2f(fbmStretched(uv, vec2i(params.threads, 4), 2, 0.5, params.seed ^ 0x1u), fbmStretched(uv, vec2i(4, params.threads), 2, 0.5, params.seed ^ 0x2u)) - 0.5)*0.35*params.irregularity;
  let p = uv*threads + wander.yx;
  let cell = wrapCell(vec2i(floor(p)), vec2i(params.threads));
  let local = fract(p) - 0.5;

  // Thread cross-sections: rounded across, and dipping where they pass under the other thread.
  let width = 0.5*params.thickness;
  let warpProfile = sqrt(max(0.0, 1.0 - pow(local.x/width, 2.0)));
  let weftProfile = sqrt(max(0.0, 1.0 - pow(local.y/width, 2.0)));
  let warpTop = warpOnTop(cell);
  let warpDip = 0.75 + 0.25*cos(local.y*PI*2.0)*select(-1.0, 1.0, warpTop);
  let weftDip = 0.75 + 0.25*cos(local.x*PI*2.0)*select(1.0, -1.0, warpTop);
  let warpHeight = warpProfile*warpDip;
  let weftHeight = weftProfile*weftDip;
  let isWarp = warpHeight >= weftHeight;
  let threadHeight = max(warpHeight, weftHeight);

  // Fibers along each thread, and fuzz in the gaps.
  let fiber = select(fbmStretched(uv, vec2i(params.threads*16, params.threads*2), 2, 0.5, params.seed ^ 0x3u), fbmStretched(uv, vec2i(params.threads*2, params.threads*16), 2, 0.5, params.seed ^ 0x4u), isWarp);
  let fuzz = fbm01(uv, params.threads*4, 4, 0.6, params.seed ^ 0x5u)*params.fuzz;
  let height = clamp(0.15 + threadHeight*0.7 + (fiber - 0.5)*0.08 + fuzz*0.1*(1.0 - threadHeight), 0.0, 1.0);

  let threadColor = select(params.weftColor.rgb, params.warpColor.rgb, isWarp);
  let shade = 0.55 + 0.45*threadHeight;
  let color = threadColor*shade*(0.9 + 0.2*fiber);
  let roughness = clamp(params.roughness + (fiber - 0.5)*0.1 + fuzz*0.1, 0.0, 1.0);
  textureStore(albedoOut, id.xy, vec4f(clamp(color, vec3f(0.0), vec3f(1.0)), 1.0));
  textureStore(surfaceOut, id.xy, vec4f(height, roughness, 0.0, 1.0));
}
