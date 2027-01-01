// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// A gray or color field drawn into one slot of the thumbnail atlas, box-filtered so a 1024² field doesn't alias down to
// 96². Color with alpha sits over a dark checkerboard.

struct Params {
  size: u32,
  originX: u32,
  originY: u32,
  isColor: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var atlas: texture_storage_2d<rgba8unorm, write>;

const TAPS = 4;

@compute @workgroup_size(8, 8)
fn thumbnailField(@builtin(global_invocation_id) id: vec3u) {
  if(any(id.xy >= vec2u(params.size))) {
    return;
  }
  var sum = vec4f(0.0);
  for(var y = 0; y < TAPS; y++) {
    for(var x = 0; x < TAPS; x++) {
      let uv = (vec2f(id.xy) + (vec2f(f32(x), f32(y)) + 0.5)/f32(TAPS))/f32(params.size);
      sum += sampleWrapped(source, uv);
    }
  }
  let value = sum/f32(TAPS*TAPS);

  var color = vec3f(clamp(value.r, 0.0, 1.0));
  if(params.isColor == 1u) {
    let checker = select(0.16, 0.22, ((id.x/8u) + (id.y/8u)) % 2u == 0u);
    color = mix(vec3f(checker), clamp(value.rgb, vec3f(0.0), vec3f(1.0)), clamp(value.a, 0.0, 1.0));
  }
  textureStore(atlas, id.xy + vec2u(params.originX, params.originY), vec4f(color, 1.0));
}
