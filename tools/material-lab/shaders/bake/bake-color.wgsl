// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Base color and emission to the 8-bit maps the engine loads. Values stay sRGB-encoded (the engine decodes color maps
// in its shader); opacity rides in base color's alpha as glTF and the engine expect.

@group(0) @binding(2) var albedo: texture_2d<f32>;
@group(0) @binding(3) var emissive: texture_2d<f32>;
@group(0) @binding(4) var baseColorOut: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(5) var emissiveOut: texture_storage_2d<rgba8unorm, write>;

@compute @workgroup_size(8, 8)
fn bakeColor(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(baseColorOut);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  textureStore(baseColorOut, id.xy, clamp(sampleWrapped(albedo, uv), vec4f(0.0), vec4f(1.0)));
  textureStore(emissiveOut, id.xy, vec4f(clamp(sampleWrapped(emissive, uv).rgb, vec3f(0.0), vec3f(1.0)), 1.0));
}
