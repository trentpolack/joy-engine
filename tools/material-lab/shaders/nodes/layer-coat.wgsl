// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// A single-color layer over a material: paint, varnish, a glaze, dust. Coverage decides how much is covered; Fill
// decides where it goes first (negative: into crevices, positive: onto high points) and Breakup lets noise decide the
// rest, so a half-covered surface reads as patchy paint rather than a uniform tint.

struct Params {
  color: vec4f,
  roughness: f32,
  metallic: f32,
  coverage: f32,
  fill: f32,
  breakup: f32,
  softness: f32,
  thickness: f32,
  levelling: f32,
  scale: i32,
  seed: u32,
  pad0: u32,
  pad1: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var albedoIn: texture_2d<f32>;
@group(0) @binding(3) var surfaceIn: texture_2d<f32>;
@group(0) @binding(4) var emissiveIn: texture_2d<f32>;
@group(0) @binding(5) var mask: texture_2d<f32>;
@group(0) @binding(6) var albedoOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(7) var surfaceOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(8) var emissiveOut: texture_storage_2d<rgba32float, write>;

@compute @workgroup_size(8, 8)
fn coat(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(albedoOut);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let base = readMaterial(albedoIn, surfaceIn, emissiveIn, uv);

  // Where the coat lands: height preference, broken up by noise.
  let preferHigh = select(1.0 - base.height, base.height, params.fill >= 0.0);
  let byHeight = mix(0.5, preferHigh, abs(params.fill));
  let noise = fbm01(uv, params.scale, 5, 0.55, params.seed);
  let score = mix(byHeight, noise, params.breakup);
  let threshold = 1.0 - params.coverage;
  let covered = smoothstep(threshold - params.softness, threshold + params.softness, score)*sampleWrapped(mask, uv).r*step(0.0001, params.coverage);

  var coat = base;
  coat.color = params.color.rgb;
  coat.opacity = max(base.opacity, params.color.a);
  coat.roughness = params.roughness;
  coat.metallic = params.metallic;
  coat.emissive = vec3f(0.0);

  // A thick coat sits on top and fills fine detail (levelling).
  let smoothed = mix(base.height, 0.5 + (base.height - 0.5)*0.5, params.levelling);
  coat.height = smoothed + params.thickness;
  let result = mixTexel(base, coat, covered);
  textureStore(albedoOut, id.xy, albedoOf(result));
  textureStore(surfaceOut, id.xy, surfaceOf(result));
  textureStore(emissiveOut, id.xy, emissiveOf(result));
}
