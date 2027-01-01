// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Wall finishes: smooth plaster, cast concrete (pores, form-tie marks aside, blotchy curing) or stucco (bold trowelled
// lumps). Stains and hairline cracks are shared by all three.

struct Params {
  color: vec4f,
  stainColor: vec4f,
  style: u32,
  bumps: f32,
  pores: f32,
  stains: f32,
  cracks: f32,
  roughness: f32,
  variation: f32,
  seed: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var albedoOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(3) var surfaceOut: texture_storage_2d<rgba32float, write>;

const STYLE_PLASTER = 0u;
const STYLE_CONCRETE = 1u;
const STYLE_STUCCO = 2u;

@compute @workgroup_size(8, 8)
fn plaster(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(albedoOut);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);

  // Base relief per style.
  var relief = 0.0;
  switch params.style {
    case STYLE_CONCRETE: {
      relief = (fbm01(uv, 6, 6, 0.5, params.seed) - 0.5)*0.4;
    }
    case STYLE_STUCCO: {
      let lumps = billow(uv*vec2f(10.0), vec2i(10), Fractal(5, 0.55, params.seed, 0u));
      relief = (1.0 - lumps - 0.5)*1.2;
    }
    default: {
      relief = (fbm01(uv, 4, 6, 0.45, params.seed) - 0.5)*0.5;
    }
  }

  // Pores: small pits from trapped air.
  let pore = cellular(uv*48.0, vec2i(48), 1.0, params.seed ^ 0x11u);
  let poreMask = (1.0 - smoothstep(0.05, 0.16 + 0.1*pore.z, pore.x))*step(0.55, pore.z)*params.pores;

  // Hairline cracks wandering along cell edges, only in some places.
  let crackCell = cellular(uv*5.0 + (vec2f(fbm01(uv, 8, 3, 0.5, params.seed ^ 0x21u), fbm01(uv, 8, 3, 0.5, params.seed ^ 0x22u)) - 0.5)*0.6, vec2i(5), 1.0, params.seed ^ 0x23u);
  let crackLine = 1.0 - smoothstep(0.0, 0.012, crackCell.w);
  let crack = crackLine*smoothstep(0.5, 0.7, fbm01(uv, 3, 3, 0.5, params.seed ^ 0x24u))*params.cracks;

  let height = 0.5 + relief*params.bumps*0.5 - poreMask*0.12 - crack*0.1;

  // Color: blotchy curing, rain stains streaking down, darker cracks.
  let blotch = fbm01(uv, 3, 5, 0.6, params.seed ^ 0x31u);
  let streaks = fbmStretched(uv, vec2i(24, 2), 4, 0.5, params.seed ^ 0x32u);
  let stain = smoothstep(0.45, 0.8, blotch*0.6 + streaks*0.6 - 0.1)*params.stains;
  var color = params.color.rgb*(1.0 + (blotch - 0.5)*0.25*params.variation);
  color = mix(color, params.stainColor.rgb, stain*0.7);
  color = mix(color, color*0.55, max(poreMask*0.5, crack));

  let roughness = clamp(params.roughness + (blotch - 0.5)*0.1 + poreMask*0.1 - stain*0.05, 0.0, 1.0);
  textureStore(albedoOut, id.xy, vec4f(clamp(color, vec3f(0.0), vec3f(1.0)), 1.0));
  textureStore(surfaceOut, id.xy, clamp(vec4f(height, roughness, 0.0, 1.0), vec4f(0.0), vec4f(1.0)));
}
