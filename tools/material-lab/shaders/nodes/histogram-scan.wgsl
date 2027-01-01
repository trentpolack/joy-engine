// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Histogram Scan: a soft threshold. Values below `position` go black and above it white, across a band whose width
// shrinks as contrast rises.

struct Params {
  position: f32,
  halfWidth: f32,
  pad0: f32,
  pad1: f32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var destination: texture_storage_2d<r32float, write>;

@compute @workgroup_size(8, 8)
fn histogramScan(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let value = sampleWrapped(source, texelUv(id.xy, size)).r;
  let scanned = smoothstep(params.position - params.halfWidth, params.position + params.halfWidth, value);
  textureStore(destination, id.xy, vec4f(scanned, 0.0, 0.0, 0.0));
}
