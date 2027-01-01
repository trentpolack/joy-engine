// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Grayscale: one gray value per texel from a color: its luma, the average or brightest of its channels, or one channel.

struct Params {
  channel: u32,
  pad0: u32,
  pad1: u32,
  pad2: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var destination: texture_storage_2d<r32float, write>;

// In the order of the node's channel list.
const CHANNEL_LUMINANCE = 0u;
const CHANNEL_AVERAGE = 1u;
const CHANNEL_MAX = 2u;
const CHANNEL_RED = 3u;
const CHANNEL_GREEN = 4u;
const CHANNEL_BLUE = 5u;

fn grayOf(color: vec4f) -> f32 {
  switch params.channel {
    case CHANNEL_LUMINANCE: {
      return luminance(color.rgb);
    }
    case CHANNEL_AVERAGE: {
      return (color.r + color.g + color.b)/3.0;
    }
    case CHANNEL_MAX: {
      return max(color.r, max(color.g, color.b));
    }
    case CHANNEL_RED: {
      return color.r;
    }
    case CHANNEL_GREEN: {
      return color.g;
    }
    case CHANNEL_BLUE: {
      return color.b;
    }
    default: {
      return color.a;
    }
  }
}

@compute @workgroup_size(8, 8)
fn grayscale(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let color = sampleWrapped(source, texelUv(id.xy, size));
  textureStore(destination, id.xy, vec4f(grayOf(color), 0.0, 0.0, 0.0));
}
