// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Image: an imported picture (any size, sRGB values as stored) stretched over the tile `tiles` times. Reads wrap, so
// whole repeats line up.
//
// Each output texel averages a grid of bilinear taps spread over the source texels it covers, so a large photo or a
// high repeat count shrinks without shimmering. Taps are weighted by alpha, so transparent pixels don't bleed their
// (meaningless) color into the edges of opaque ones. Filtering stays in stored values: imported heightmaps keep their
// heights.

struct Params {
  tiles: f32,
  pad0: u32,
  pad1: u32,
  pad2: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var destination: texture_storage_2d<rgba32float, write>;

// Taps per axis at most; past this a footprint is undersampled a little.
const MAX_TAPS = 8.0;

@compute @workgroup_size(8, 8)
fn image(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size)*params.tiles;

  // The output texel's footprint, in source uv and in source texels.
  let span = vec2f(params.tiles)/vec2f(size);
  let footprint = span*vec2f(textureDimensions(source));
  let taps = clamp(ceil(footprint), vec2f(1.0), vec2f(MAX_TAPS));

  var premultiplied = vec3f(0.0);
  var coverage = 0.0;
  var plain = vec3f(0.0);
  for(var y = 0.0; y < taps.y; y += 1.0) {
    for(var x = 0.0; x < taps.x; x += 1.0) {
      let offset = ((vec2f(x, y) + 0.5)/taps - 0.5)*span;
      let color = sampleWrapped(source, uv + offset);
      premultiplied += color.rgb*color.a;
      coverage += color.a;
      plain += color.rgb;
    }
  }
  let count = taps.x*taps.y;

  // Fully transparent footprints keep their plain average color.
  let rgb = select(plain/count, premultiplied/max(coverage, 1e-6), coverage > 1e-4);
  textureStore(destination, id.xy, vec4f(rgb, coverage/count));
}
