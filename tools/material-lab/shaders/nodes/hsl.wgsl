// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// HSL: shift hue, scale saturation and offset lightness, in the HSL model image editors use (on the stored sRGB
// values). Alpha passes through; the mask blends the result over the input.

struct Params {
  // Turns: 0.5 is the opposite hue.
  hue: f32,
  saturation: f32,
  lightness: f32,
  pad0: f32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var mask: texture_2d<f32>;
@group(0) @binding(4) var destination: texture_storage_2d<rgba32float, write>;

fn rgbToHsl(color: vec3f) -> vec3f {
  let high = max(color.r, max(color.g, color.b));
  let low = min(color.r, min(color.g, color.b));
  let lightness = (high + low)*0.5;
  let delta = high - low;
  if(delta <= 1e-6) {
    return vec3f(0.0, 0.0, lightness);
  }
  let saturation = select(delta/(high + low), delta/(2.0 - high - low), lightness > 0.5);
  var hue = 0.0;
  if(high == color.r) {
    hue = (color.g - color.b)/delta + select(0.0, 6.0, color.g < color.b);
  }
  else if(high == color.g) {
    hue = (color.b - color.r)/delta + 2.0;
  }
  else {
    hue = (color.r - color.g)/delta + 4.0;
  }
  return vec3f(hue/6.0, saturation, lightness);
}

fn hueChannel(p: f32, q: f32, hue: f32) -> f32 {
  let h = fract(hue);
  if(h < 1.0/6.0) {
    return p + (q - p)*6.0*h;
  }
  if(h < 0.5) {
    return q;
  }
  if(h < 2.0/3.0) {
    return p + (q - p)*(2.0/3.0 - h)*6.0;
  }
  return p;
}

fn hslToRgb(value: vec3f) -> vec3f {
  if(value.y <= 0.0) {
    return vec3f(value.z);
  }
  let q = select(value.z*(1.0 + value.y), value.z + value.y - value.z*value.y, value.z >= 0.5);
  let p = 2.0*value.z - q;
  return vec3f(hueChannel(p, q, value.x + 1.0/3.0), hueChannel(p, q, value.x), hueChannel(p, q, value.x - 1.0/3.0));
}

@compute @workgroup_size(8, 8)
fn hsl(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let color = sampleWrapped(source, uv);
  let original = rgbToHsl(clamp(color.rgb, vec3f(0.0), vec3f(1.0)));
  let adjusted = vec3f(fract(original.x + params.hue), clamp(original.y*params.saturation, 0.0, 1.0), clamp(original.z + params.lightness, 0.0, 1.0));
  let amount = clamp(sampleWrapped(mask, uv).r, 0.0, 1.0);
  textureStore(destination, id.xy, vec4f(mix(color.rgb, hslToRgb(adjusted), amount), color.a));
}
