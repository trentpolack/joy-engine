// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Six channels in, one material out. Unconnected channels arrive as 1×1 constants holding the node's settings. Opacity
// scales alpha and emission strength scales the emitted color.

struct Params {
  tint: vec4f,
  emissiveTint: vec4f,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var baseColor: texture_2d<f32>;
@group(0) @binding(3) var height: texture_2d<f32>;
@group(0) @binding(4) var roughness: texture_2d<f32>;
@group(0) @binding(5) var metallic: texture_2d<f32>;
@group(0) @binding(6) var occlusion: texture_2d<f32>;
@group(0) @binding(7) var emissive: texture_2d<f32>;
@group(0) @binding(8) var albedoOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(9) var surfaceOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(10) var emissiveOut: texture_storage_2d<rgba32float, write>;

@compute @workgroup_size(8, 8)
fn compose(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(albedoOut);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let color = sampleWrapped(baseColor, uv)*params.tint;
  let channels = vec4f(
    sampleWrapped(height, uv).r,
    sampleWrapped(roughness, uv).r,
    sampleWrapped(metallic, uv).r,
    sampleWrapped(occlusion, uv).r
  );
  textureStore(albedoOut, id.xy, clamp(color, vec4f(0.0), vec4f(1.0)));
  textureStore(surfaceOut, id.xy, clamp(channels, vec4f(0.0), vec4f(1.0)));
  textureStore(emissiveOut, id.xy, vec4f(clamp(sampleWrapped(emissive, uv).rgb*params.emissiveTint.rgb, vec3f(0.0), vec3f(1.0)), 1.0));
}
