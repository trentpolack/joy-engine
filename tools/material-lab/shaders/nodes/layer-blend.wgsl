// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Two materials into one. Mix blends every channel by the mask; Height lets whichever material stands higher win, with
// a soft margin, so moss fills mortar joints and sand settles between stones instead of fading across them.

struct Params {
  mode: u32,
  amount: f32,
  contrast: f32,
  bias: f32,
  heights: u32,
  pad0: u32,
  pad1: u32,
  pad2: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var albedoA: texture_2d<f32>;
@group(0) @binding(3) var surfaceA: texture_2d<f32>;
@group(0) @binding(4) var emissiveA: texture_2d<f32>;
@group(0) @binding(5) var albedoB: texture_2d<f32>;
@group(0) @binding(6) var surfaceB: texture_2d<f32>;
@group(0) @binding(7) var emissiveB: texture_2d<f32>;
@group(0) @binding(8) var mask: texture_2d<f32>;
@group(0) @binding(9) var albedoOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(10) var surfaceOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(11) var emissiveOut: texture_storage_2d<rgba32float, write>;

const MODE_MIX = 0u;
const HEIGHTS_BLEND = 0u;
const HEIGHTS_A = 1u;
const HEIGHTS_STACK = 2u;

@compute @workgroup_size(8, 8)
fn blendMaterials(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(albedoOut);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let a = readMaterial(albedoA, surfaceA, emissiveA, uv);
  let b = readMaterial(albedoB, surfaceB, emissiveB, uv);
  let weight = sampleWrapped(mask, uv).r*params.amount;

  var t = weight;
  if(params.mode != MODE_MIX) {
    // B wins where it stands above A (shifted by bias), across a margin set by contrast; the mask and amount scale how
    // far it can win.
    let margin = max(0.002, (1.0 - params.contrast)*0.25);
    t = smoothstep(-margin, margin, (b.height + params.bias) - a.height)*weight;
  }

  var result = mixTexel(a, b, t);
  switch params.heights {
    case HEIGHTS_A: {
      result.height = a.height;
    }
    case HEIGHTS_STACK: {
      result.height = a.height + (b.height - 0.5)*t;
    }
    default: {
      result.height = mix(a.height, b.height + params.bias, t);
    }
  }
  textureStore(albedoOut, id.xy, albedoOf(result));
  textureStore(surfaceOut, id.xy, surfaceOf(result));
  textureStore(emissiveOut, id.xy, emissiveOf(result));
}
