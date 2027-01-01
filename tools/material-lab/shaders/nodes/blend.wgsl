// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Blend: a foreground over a background with a blend mode, on the stored (sRGB) values as image editors do. Compositing
// follows the W3C model: the mode applies where the background is opaque, the foreground's own color shows where it
// isn't, and the foreground covers the background by its alpha times opacity times the mask.

struct Params {
  mode: u32,
  opacity: f32,
  pad0: u32,
  pad1: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var background: texture_2d<f32>;
@group(0) @binding(3) var foreground: texture_2d<f32>;
@group(0) @binding(4) var mask: texture_2d<f32>;
@group(0) @binding(5) var destination: texture_storage_2d<rgba32float, write>;

// In the order of the node's mode list.
const MODE_NORMAL = 0u;
const MODE_MULTIPLY = 1u;
const MODE_SCREEN = 2u;
const MODE_OVERLAY = 3u;
const MODE_ADD = 4u;
const MODE_SUBTRACT = 5u;
const MODE_DIFFERENCE = 6u;
const MODE_DARKEN = 7u;
const MODE_LIGHTEN = 8u;
const MODE_DIVIDE = 9u;
const MODE_SOFT_LIGHT = 10u;

// W3C soft light: a gentle overlay that never clips.
fn softLight(back: vec3f, front: vec3f) -> vec3f {
  let lifted = select(sqrt(back), ((16.0*back - 12.0)*back + 4.0)*back, back <= vec3f(0.25));
  let darker = back - (1.0 - 2.0*front)*back*(1.0 - back);
  let lighter = back + (2.0*front - 1.0)*(lifted - back);
  return select(lighter, darker, front <= vec3f(0.5));
}

fn blendColors(back: vec3f, front: vec3f, mode: u32) -> vec3f {
  switch mode {
    case MODE_MULTIPLY: {
      return back*front;
    }
    case MODE_SCREEN: {
      return 1.0 - (1.0 - back)*(1.0 - front);
    }
    case MODE_OVERLAY: {
      return select(1.0 - 2.0*(1.0 - back)*(1.0 - front), 2.0*back*front, back < vec3f(0.5));
    }
    case MODE_ADD: {
      return min(back + front, vec3f(1.0));
    }
    case MODE_SUBTRACT: {
      return max(back - front, vec3f(0.0));
    }
    case MODE_DIFFERENCE: {
      return abs(back - front);
    }
    case MODE_DARKEN: {
      return min(back, front);
    }
    case MODE_LIGHTEN: {
      return max(back, front);
    }
    case MODE_DIVIDE: {
      return select(min(back/max(front, vec3f(1e-4)), vec3f(1.0)), vec3f(1.0), front <= vec3f(1e-4));
    }
    case MODE_SOFT_LIGHT: {
      return softLight(back, front);
    }
    default: {
      return front;
    }
  }
}

@compute @workgroup_size(8, 8)
fn blend(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let back = clamp(sampleWrapped(background, uv), vec4f(0.0), vec4f(1.0));
  let front = clamp(sampleWrapped(foreground, uv), vec4f(0.0), vec4f(1.0));
  let coverage = clamp(front.a*params.opacity*sampleWrapped(mask, uv).r, 0.0, 1.0);

  let blended = mix(front.rgb, blendColors(back.rgb, front.rgb, params.mode), back.a);
  let alpha = coverage + back.a*(1.0 - coverage);
  let premultiplied = coverage*blended + (1.0 - coverage)*back.a*back.rgb;
  let color = select(back.rgb, premultiplied/max(alpha, 1e-6), alpha > 1e-6);
  textureStore(destination, id.xy, vec4f(color, alpha));
}
