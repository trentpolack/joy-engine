// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Where a color wire feeds a gray port: its luma (Rec. 709 weights on the stored sRGB values, as image editors do).

@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var destination: texture_storage_2d<r32float, write>;

@compute @workgroup_size(8, 8)
fn colorToGray(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let color = sampleWrapped(source, texelUv(id.xy, size));
  textureStore(destination, id.xy, vec4f(luminance(color.rgb), 0.0, 0.0, 0.0));
}
