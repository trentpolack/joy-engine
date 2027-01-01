// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Rain on a surface: porous materials darken as they soak, everything gets shinier, and water pools below the water
// level into flat, mirror-smooth puddles (the height is levelled off, so the normal map goes flat there too).

struct Params {
  wetness: f32,
  level: f32,
  edge: f32,
  darkening: f32,
  puddleRoughness: f32,
  ripples: f32,
  scale: i32,
  seed: u32,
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
fn wetness(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(albedoOut);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  var result = readMaterial(albedoIn, surfaceIn, emissiveIn, uv);
  let weight = sampleWrapped(mask, uv).r;

  // The water level wanders a little so puddle edges aren't contour lines.
  let wander = (fbm01(uv, params.scale, 4, 0.5, params.seed) - 0.5)*0.06;
  let level = params.level + wander;
  let puddle = smoothstep(level + params.edge, level - params.edge, result.height)*weight*step(0.0001, params.level);
  let damp = params.wetness*weight;

  // Soaking darkens rough, non-metal surfaces the most.
  let porosity = result.roughness*(1.0 - result.metallic);
  let soak = max(damp*0.6, puddle)*params.darkening*porosity;
  result.color = result.color*(1.0 - soak*0.55);
  result.roughness = mix(result.roughness, result.roughness*0.45, damp);
  result.roughness = mix(result.roughness, params.puddleRoughness, puddle);
  let ripple = (fbm01(uv, params.scale*6, 3, 0.5, params.seed ^ 0x1u) - 0.5)*0.004*params.ripples;
  result.height = mix(result.height, max(result.height, level) + ripple, puddle);
  textureStore(albedoOut, id.xy, albedoOf(result));
  textureStore(surfaceOut, id.xy, surfaceOf(result));
  textureStore(emissiveOut, id.xy, emissiveOf(result));
}
