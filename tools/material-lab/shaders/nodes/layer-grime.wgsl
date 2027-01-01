// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Things that gather on a surface: dirt in crevices, rust on edges and in pits, moss in damp hollows. Each texel scores
// how much it attracts the grime (cavities, edges and noise patches, weighted by the node), and Amount lowers the bar
// until everything is covered. The grime brings its own two-tone color, roughness, metalness and a little build-up.

struct Params {
  colorA: vec4f,
  colorB: vec4f,
  amount: f32,
  softness: f32,
  cavities: f32,
  edges: f32,
  patches: f32,
  radius: f32,
  roughness: f32,
  metallic: f32,
  buildUp: f32,
  occlusion: f32,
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
fn grime(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(albedoOut);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let base = readMaterial(albedoIn, surfaceIn, emissiveIn, uv);

  // What attracts it here: crevices (concave or simply low), exposed edges, and noise patches. Patches combine like a
  // screen, so they add grime on flat ground as well as breaking up what gathers in crevices.
  let shape = convexity(surfaceIn, uv, params.radius);
  let cavity = max(clamp(-shape*2.0, 0.0, 1.0), clamp((0.45 - base.height)*2.5, 0.0, 1.0));
  let edge = clamp(shape*2.5, 0.0, 1.0);
  let patchiness = smoothstep(0.28, 0.72, fbm01(uv, params.scale, 6, 0.55, params.seed));
  let attraction = clamp(cavity*params.cavities + edge*params.edges, 0.0, 1.0)*(0.6 + 0.4*patchiness);
  let score = 1.0 - (1.0 - attraction)*(1.0 - patchiness*params.patches);

  let threshold = 1.0 - params.amount;
  let covered = smoothstep(threshold - params.softness, threshold + params.softness, score)*sampleWrapped(mask, uv).r*step(0.0001, params.amount);

  // Its own look: two tones by a second noise, finer grain for build-up.
  let tone = fbm01(uv, params.scale*3, 4, 0.6, params.seed ^ 0x5a5au);
  let grain = fbm01(uv, params.scale*8, 3, 0.6, params.seed ^ 0xa5a5u);
  var layer = base;
  layer.color = mix(params.colorA.rgb, params.colorB.rgb, smoothstep(0.3, 0.7, tone))*(0.85 + 0.3*grain);
  layer.roughness = clamp(params.roughness + (grain - 0.5)*0.1, 0.0, 1.0);
  layer.metallic = params.metallic;
  layer.height = base.height + params.buildUp*(0.5 + grain)*covered;
  layer.occlusion = base.occlusion*(1.0 - params.occlusion*cavity);
  layer.emissive = base.emissive*0.2;
  let result = mixTexel(base, layer, covered);
  textureStore(albedoOut, id.xy, albedoOf(result));
  textureStore(surfaceOut, id.xy, surfaceOf(result));
  textureStore(emissiveOut, id.xy, emissiveOf(result));
}
