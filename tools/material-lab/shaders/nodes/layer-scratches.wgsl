// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Fine scratches across a material: shallow grooves that change its roughness (polished or scuffed) and brighten or
// darken the color.

struct Params {
  cells: i32,
  density: f32,
  length: f32,
  width: f32,
  angle: f32,
  spread: f32,
  depth: f32,
  roughness: f32,
  brightness: f32,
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
fn scratches(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(albedoOut);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  var result = readMaterial(albedoIn, surfaceIn, emissiveIn, uv);

  // Two passes at different scales: a few long scratches, many small ones.
  let large = scratchField(uv, params.cells, params.density, params.length, params.width, params.angle, params.spread, params.seed);
  let small = scratchField(uv, params.cells*3, params.density, params.length*0.5, params.width*0.7, params.angle, params.spread, params.seed ^ 0x77u)*0.7;
  let scratch = max(large, small)*sampleWrapped(mask, uv).r;

  result.height = result.height - scratch*params.depth;
  result.roughness = mix(result.roughness, params.roughness, scratch);
  result.color = result.color*(1.0 + scratch*params.brightness);
  textureStore(albedoOut, id.xy, albedoOf(result));
  textureStore(surfaceOut, id.xy, surfaceOf(result));
  textureStore(emissiveOut, id.xy, emissiveOf(result));
}
