// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Curvature: how far the height stands above (convex) or below (concave) its Gaussian-blurred surroundings, which is
// the Laplacian at the blur's scale. 0.5 is flat; the convex and concave outputs split the two sides into 0…1 masks for
// edge wear and cavity dirt.

struct Params {
  gain: f32,
  pad0: f32,
  pad1: f32,
  pad2: f32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var heights: texture_2d<f32>;
@group(0) @binding(3) var surroundings: texture_2d<f32>;
@group(0) @binding(4) var curvatureOut: texture_storage_2d<r32float, write>;
@group(0) @binding(5) var convexOut: texture_storage_2d<r32float, write>;
@group(0) @binding(6) var concaveOut: texture_storage_2d<r32float, write>;

@compute @workgroup_size(8, 8)
fn curvature(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(curvatureOut);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let difference = (sampleWrapped(heights, uv).r - sampleWrapped(surroundings, uv).r)*params.gain;
  textureStore(curvatureOut, id.xy, vec4f(clamp(0.5 + difference, 0.0, 1.0), 0.0, 0.0, 0.0));
  textureStore(convexOut, id.xy, vec4f(clamp(2.0*difference, 0.0, 1.0), 0.0, 0.0, 0.0));
  textureStore(concaveOut, id.xy, vec4f(clamp(-2.0*difference, 0.0, 1.0), 0.0, 0.0, 0.0));
}
