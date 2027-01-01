// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Wear on exposed edges: where the height is convex (corners, ridges, raised details) the top material chips away to
// reveal the one under it, with noise breaking the chipped outline up. Painted metal, worn varnish, scuffed plastic.

struct Params {
  amount: f32,
  radius: f32,
  sharpness: f32,
  breakup: f32,
  depth: f32,
  scale: i32,
  seed: u32,
  pad0: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var albedoTop: texture_2d<f32>;
@group(0) @binding(3) var surfaceTop: texture_2d<f32>;
@group(0) @binding(4) var emissiveTop: texture_2d<f32>;
@group(0) @binding(5) var albedoUnder: texture_2d<f32>;
@group(0) @binding(6) var surfaceUnder: texture_2d<f32>;
@group(0) @binding(7) var emissiveUnder: texture_2d<f32>;
@group(0) @binding(8) var mask: texture_2d<f32>;
@group(0) @binding(9) var albedoOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(10) var surfaceOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(11) var emissiveOut: texture_storage_2d<rgba32float, write>;

@compute @workgroup_size(8, 8)
fn edgeWear(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(albedoOut);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let top = readMaterial(albedoTop, surfaceTop, emissiveTop, uv);
  let under = readMaterial(albedoUnder, surfaceUnder, emissiveUnder, uv);

  // Edges: convexity at two radii, so both fine and broad edges wear.
  let edge = max(convexity(surfaceTop, uv, params.radius), convexity(surfaceTop, uv, params.radius*0.4)*0.8);
  let noise = fbm01(uv, params.scale, 5, 0.6, params.seed);
  let score = edge*4.0 + (noise - 0.5)*params.breakup*2.0;
  let threshold = mix(1.6, -0.2, params.amount);
  let width = mix(0.6, 0.02, params.sharpness);
  let worn = smoothstep(threshold - width, threshold + width, score)*sampleWrapped(mask, uv).r*step(0.0001, params.amount);

  var exposed = under;
  exposed.height = top.height - params.depth;
  let result = mixTexel(top, exposed, worn);
  textureStore(albedoOut, id.xy, albedoOf(result));
  textureStore(surfaceOut, id.xy, surfaceOf(result));
  textureStore(emissiveOut, id.xy, emissiveOf(result));
}
