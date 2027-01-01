// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// The last step of a color Blur: the premultiplied f32 result back to straight color, blended over the original by the
// mask.

@group(0) @binding(2) var blurred: texture_2d<f32>;
@group(0) @binding(3) var original: texture_2d<f32>;
@group(0) @binding(4) var mask: texture_2d<f32>;
@group(0) @binding(5) var destination: texture_storage_2d<rgba32float, write>;

@compute @workgroup_size(8, 8)
fn blurResolve(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let premultiplied = sampleWrapped(blurred, uv);
  let base = sampleWrapped(original, uv);

  // Fully transparent neighbourhoods have no color; keep the original's.
  let color = select(base.rgb, premultiplied.rgb/max(premultiplied.a, 1e-6), premultiplied.a > 1e-4);
  let amount = clamp(sampleWrapped(mask, uv).r, 0.0, 1.0);
  textureStore(destination, id.xy, mix(base, vec4f(color, premultiplied.a), amount));
}
