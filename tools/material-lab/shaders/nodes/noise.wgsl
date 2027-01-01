// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Tileable fractal noise, 0…1. `period` is how many lattice cells fit across the tile on each axis; the octaves keep it
// seamless.

struct Params {
  periodX: i32,
  periodY: i32,
  octaves: i32,
  style: u32,
  gain: f32,
  seed: u32,
  contrast: f32,
  balance: f32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var destination: texture_storage_2d<r32float, write>;

const STYLE_FBM = 0u;
const STYLE_RIDGED = 1u;
const STYLE_BILLOW = 2u;
const STYLE_VALUE = 3u;

@compute @workgroup_size(8, 8)
fn noise(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let period = vec2i(params.periodX, params.periodY);
  let p = texelUv(id.xy, size)*vec2f(period);
  let fractal = Fractal(params.octaves, params.gain, params.seed, 0u);

  var value = 0.0;
  switch params.style {
    case STYLE_RIDGED: {
      value = ridged(p, period, fractal);
    }
    case STYLE_BILLOW: {
      value = billow(p, period, fractal);
    }
    case STYLE_VALUE: {
      value = valueFbm(p, period, fractal);
    }
    default: {
      value = fbm(p, period, fractal)*0.5 + 0.5;
    }
  }

  // Contrast around the midpoint, then shift by balance.
  value = (value - 0.5)*params.contrast + 0.5 + params.balance;
  textureStore(destination, id.xy, vec4f(clamp(value, 0.0, 1.0), 0.0, 0.0, 0.0));
}
