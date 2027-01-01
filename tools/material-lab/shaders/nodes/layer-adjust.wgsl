// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Material-wide touch-ups: color (hue, saturation, brightness, contrast), roughness and metalness, height range,
// occlusion and glow, optionally limited by a mask.

struct Params {
  hue: f32,
  saturation: f32,
  brightness: f32,
  contrast: f32,
  roughnessScale: f32,
  roughnessOffset: f32,
  metallicOffset: f32,
  heightScale: f32,
  heightOffset: f32,
  occlusion: f32,
  emission: f32,
  pad0: f32,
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
fn adjust(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(albedoOut);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let base = readMaterial(albedoIn, surfaceIn, emissiveIn, uv);
  var result = base;

  var hsv = toHsv(base.color);
  hsv.x = fract(hsv.x + params.hue);
  hsv.y = clamp(hsv.y*params.saturation, 0.0, 1.0);
  var color = fromHsv(hsv)*params.brightness;
  color = (color - 0.5)*params.contrast + 0.5;
  result.color = color;
  result.roughness = base.roughness*params.roughnessScale + params.roughnessOffset;
  result.metallic = base.metallic + params.metallicOffset;
  result.height = (base.height - 0.5)*params.heightScale + 0.5 + params.heightOffset;
  result.occlusion = mix(1.0, base.occlusion, params.occlusion);
  result.emissive = base.emissive*params.emission;

  let adjusted = mixTexel(base, result, sampleWrapped(mask, uv).r);
  textureStore(albedoOut, id.xy, albedoOf(adjusted));
  textureStore(surfaceOut, id.xy, surfaceOf(adjusted));
  textureStore(emissiveOut, id.xy, emissiveOf(adjusted));
}
