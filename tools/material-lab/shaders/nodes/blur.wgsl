// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Gaussian blur stages. Every stage writes premultiplied RGBA in f32 so gray heights keep their precision and
// transparent texels don't bleed their color into opaque neighbors.
//
// Narrow blurs are two separable passes at full size. Wide ones halve the source until the blur is narrow again, blur
// there and come back up with a cubic B-spline, which keeps slopes smooth (a bilinear upsample would show its grid in
// normals derived from the result). The caller shrinks the low-resolution sigma to account for the extra spread of
// halving and the B-spline.

struct Params {
  // Standard deviation and taps either side, in destination texels.
  sigma: f32,
  taps: i32,

  // 0 = along x, 1 = along y.
  axis: u32,

  // 1 = the source holds straight (not premultiplied) color.
  premultiply: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var destination: texture_storage_2d<rgba32float, write>;

fn readSource(uv: vec2f) -> vec4f {
  let color = sampleWrapped(source, uv);
  return select(color, vec4f(color.rgb*color.a, color.a), params.premultiply == 1u);
}

/**
 * One axis of a separable Gaussian, one tap per destination texel.
 */
@compute @workgroup_size(8, 8)
fn blurAxis(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let direction = select(vec2f(1.0, 0.0), vec2f(0.0, 1.0), params.axis == 1u)/vec2f(size);
  let sigma = max(params.sigma, 0.3);
  var total = vec4f(0.0);
  var weights = 0.0;
  for(var k = -params.taps; k <= params.taps; k++) {
    let offset = f32(k);
    let weight = exp(-(offset*offset)/(2.0*sigma*sigma));
    total += readSource(uv + direction*offset)*weight;
    weights += weight;
  }
  textureStore(destination, id.xy, total/weights);
}

/**
 * Half the source's size: a bilinear read at the shared corner of each
 * 2 × 2 block averages the block exactly.
 */
@compute @workgroup_size(8, 8)
fn blurHalve(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  textureStore(destination, id.xy, readSource(texelUv(id.xy, size)));
}

fn bsplineWeights(f: f32) -> vec4f {
  let f2 = f*f;
  let f3 = f2*f;
  return vec4f(
    (1.0 - 3.0*f + 3.0*f2 - f3)/6.0,
    (3.0*f3 - 6.0*f2 + 4.0)/6.0,
    (-3.0*f3 + 3.0*f2 + 3.0*f + 1.0)/6.0,
    f3/6.0
  );
}

fn bsplineRow(p: vec2i, weights: vec4f) -> vec4f {
  return loadWrapped(source, p + vec2i(-1, 0))*weights.x
    + loadWrapped(source, p)*weights.y
    + loadWrapped(source, p + vec2i(1, 0))*weights.z
    + loadWrapped(source, p + vec2i(2, 0))*weights.w;
}

/**
 * A smaller (blurred) source brought up to the destination's size with a
 * cubic B-spline: smooth values and smooth slopes.
 */
@compute @workgroup_size(8, 8)
fn blurUpsample(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let q = texelUv(id.xy, size)*vec2f(textureDimensions(source)) - 0.5;
  let base = floor(q);
  let f = q - base;
  let p = vec2i(base);
  let wx = bsplineWeights(f.x);
  let wy = bsplineWeights(f.y);
  let color = bsplineRow(p + vec2i(0, -1), wx)*wy.x
    + bsplineRow(p, wx)*wy.y
    + bsplineRow(p + vec2i(0, 1), wx)*wy.z
    + bsplineRow(p + vec2i(0, 2), wx)*wy.w;
  textureStore(destination, id.xy, color);
}
