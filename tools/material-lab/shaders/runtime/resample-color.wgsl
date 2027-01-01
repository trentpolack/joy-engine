// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Imported images: an 8-bit RGBA texture of any size, resampled (bilinear, wrapping) to a color field. Larger sources
// are box-filtered first by averaging a 2 × 2 footprint of bilinear taps, which keeps downscaled photos from
// shimmering.

@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var destination: texture_storage_2d<rgba32float, write>;

@compute @workgroup_size(8, 8)
fn resampleColor(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let ratio = vec2f(textureDimensions(source))/vec2f(size);
  var color = sampleWrapped(source, uv);
  if(ratio.x > 1.5) {
    let offset = 0.25/vec2f(size);
    color = 0.25*(sampleWrapped(source, uv + vec2f(-offset.x, -offset.y)) + sampleWrapped(source, uv + vec2f(offset.x, -offset.y))
      + sampleWrapped(source, uv + vec2f(-offset.x, offset.y)) + sampleWrapped(source, uv + vec2f(offset.x, offset.y)));
  }
  textureStore(destination, id.xy, color);
}
