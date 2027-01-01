// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Slope Blur: walk downhill on a gray slope map from each texel, turning with the slope at every step, and average (or
// take the darkest or brightest of) the input along the way. Edges smear along the map's flow lines, which gives
// eroded, dripping and grungy borders.

struct Params {
  // Length of the walk, in tile widths.
  distance: f32,
  samples: i32,
  mode: u32,
  pad0: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var slopeMap: texture_2d<f32>;
@group(0) @binding(4) var mask: texture_2d<f32>;
@group(0) @binding(5) var destination: texture_storage_2d<rgba32float, write>;

const MODE_BLUR = 0u;
const MODE_MIN = 1u;

// Slopes (value change per tile width) below this move proportionally less, so flat regions of the slope map don't
// smear in arbitrary directions.
const FLAT_SLOPE = 0.5;

fn slopeAt(uv: vec2f, texel: vec2f) -> vec2f {
  let dx = sampleWrapped(slopeMap, uv + vec2f(texel.x, 0.0)).r - sampleWrapped(slopeMap, uv - vec2f(texel.x, 0.0)).r;
  let dy = sampleWrapped(slopeMap, uv + vec2f(0.0, texel.y)).r - sampleWrapped(slopeMap, uv - vec2f(0.0, texel.y)).r;
  return vec2f(dx, dy)*0.5/texel;
}

@compute @workgroup_size(8, 8)
fn slopeBlur(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let texel = 1.0/vec2f(size);
  let uv = texelUv(id.xy, size);
  let base = sampleWrapped(source, uv);
  let stride = params.distance/f32(max(params.samples - 1, 1));

  // Averages are premultiplied so transparent texels don't darken edges.
  var total = vec4f(base.rgb*base.a, base.a);
  var lowest = base;
  var highest = base;
  var position = uv;
  for(var i = 1; i < params.samples; i++) {
    let slope = slopeAt(position, texel);
    position -= slope/max(length(slope), FLAT_SLOPE)*stride;
    let color = sampleWrapped(source, position);
    total += vec4f(color.rgb*color.a, color.a);
    lowest = min(lowest, color);
    highest = max(highest, color);
  }

  var result = highest;
  if(params.mode == MODE_BLUR) {
    let average = total/f32(max(params.samples, 1));
    result = vec4f(select(base.rgb, average.rgb/max(average.a, 1e-6), average.a > 1e-4), average.a);
  }
  else if(params.mode == MODE_MIN) {
    result = lowest;
  }
  let amount = clamp(sampleWrapped(mask, uv).r, 0.0, 1.0);
  textureStore(destination, id.xy, mix(base, result, amount));
}
