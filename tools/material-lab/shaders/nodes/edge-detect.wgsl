// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Edge Detect, in two stages around a Gaussian blur. First the input is thresholded into a mask, anti-aliased by its
// own slope so edges keep sub-texel positions. After the blur, the mask's gradient peaks on the boundaries; normalized
// by the blur width it reads 1 on a straight edge and falls off as a Gaussian, so thresholding it at 0.5 draws a line
// of the requested width.

struct Params {
  threshold: f32,

  // Blur standard deviation, in tile widths.
  sigma: f32,

  // Width of the soft step on the normalized gradient (0…1).
  softness: f32,
  pad0: f32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var destination: texture_storage_2d<r32float, write>;

fn valueAt(uv: vec2f) -> f32 {
  return sampleWrapped(source, uv).r;
}

fn centralSlope(uv: vec2f, texel: vec2f) -> vec2f {
  let dx = valueAt(uv + vec2f(texel.x, 0.0)) - valueAt(uv - vec2f(texel.x, 0.0));
  let dy = valueAt(uv + vec2f(0.0, texel.y)) - valueAt(uv - vec2f(0.0, texel.y));
  return vec2f(dx, dy)*0.5;
}

/**
 * The thresholded input: 0 below, 1 above, with a one-texel ramp across
 * the threshold.
 */
@compute @workgroup_size(8, 8)
fn edgeMask(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let change = max(length(centralSlope(uv, 1.0/vec2f(size))), 1e-6);
  let inside = clamp((valueAt(uv) - params.threshold)/change + 0.5, 0.0, 1.0);
  textureStore(destination, id.xy, vec4f(inside, 0.0, 0.0, 0.0));
}

/**
 * Lines along the blurred mask's boundaries.
 */
@compute @workgroup_size(8, 8)
fn edgeDetect(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let texel = 1.0/vec2f(size);
  let uv = texelUv(id.xy, size);
  let gradient = length(centralSlope(uv, texel)/texel);
  let response = gradient*params.sigma*sqrt(TAU);
  textureStore(destination, id.xy, vec4f(softStep(0.5, params.softness, response), 0.0, 0.0, 0.0));
}
