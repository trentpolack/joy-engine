// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Bare metal: plain, brushed (fine streaks in roughness and a whisper of height along one direction), hammered
// (overlapping round dents) or tread plate (raised diagonal lozenges). Smudges vary the roughness at a large scale and
// light scratches catch the light.

struct Params {
  color: vec4f,
  finish: u32,
  roughness: f32,
  brushing: f32,
  dents: f32,
  dentScale: i32,
  smudges: f32,
  scratches: f32,
  variation: f32,
  seed: u32,
  vertical: u32,
  pad0: u32,
  pad1: u32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var albedoOut: texture_storage_2d<rgba32float, write>;
@group(0) @binding(3) var surfaceOut: texture_storage_2d<rgba32float, write>;

const FINISH_PLAIN = 0u;
const FINISH_BRUSHED = 1u;
const FINISH_HAMMERED = 2u;
const FINISH_TREAD = 3u;

@compute @workgroup_size(8, 8)
fn metal(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(albedoOut);
  if(any(id.xy >= size)) {
    return;
  }
  var uv = texelUv(id.xy, size);
  if(params.vertical == 1u) {
    uv = uv.yx;
  }

  var height = 0.5;
  var roughness = params.roughness;
  var tint = 1.0;

  // Large, soft smudges: fingerprints and handling.
  let smudge = fbm01(uv, 3, 5, 0.55, params.seed ^ 0x51u);
  roughness += (smudge - 0.5)*0.35*params.smudges;
  tint *= 1.0 + (smudge - 0.5)*0.12*params.variation;

  if(params.finish == FINISH_BRUSHED || params.brushing > 0.0) {
    let amount = select(params.brushing*0.5, params.brushing, params.finish == FINISH_BRUSHED);
    let streak = fbmStretched(uv, vec2i(2, 512), 3, 0.55, params.seed ^ 0x99u);
    let fine = fbmStretched(uv, vec2i(8, 1024), 2, 0.5, params.seed ^ 0x98u);
    roughness += ((streak - 0.5)*0.35 + (fine - 0.5)*0.2)*amount;
    height += (streak - 0.5)*0.02*amount;
    tint *= 1.0 + (fine - 0.5)*0.1*amount;
  }
  if(params.finish == FINISH_HAMMERED) {
    // Overlapping dents: the distance to the nearest of a jittered set of points, squared into a shallow cup.
    let dent = cellular(uv*f32(params.dentScale), vec2i(params.dentScale), 1.0, params.seed ^ 0x123u);
    let cup = clamp(dent.x/0.7, 0.0, 1.0);
    height = 0.5 + (cup*cup - 0.5)*0.5*params.dents;
    roughness += (1.0 - cup)*0.06*params.dents;
  }
  if(params.finish == FINISH_TREAD) {
    // Raised lozenges alternating direction on a grid.
    let cells = f32(params.dentScale);
    let p = uv*cells;
    let cell = floor(p);
    let local = fract(p) - 0.5;
    let flip = (i32(cell.x) + i32(cell.y)) % 2 == 0;
    let axis = select(normalize(vec2f(1.0, -1.0)), normalize(vec2f(1.0, 1.0)), flip);
    let along = dot(local, axis);
    let across = dot(local, vec2f(-axis.y, axis.x));
    let lozenge = 1.0 - smoothstep(0.0, 0.05, length(vec2f(max(abs(along) - 0.26, 0.0), abs(across))) - 0.055);
    height = 0.45 + lozenge*0.45*max(params.dents, 0.2);
  }

  let scratch = scratchField(uv, 12, 0.85, 0.12, 0.0016, 0.3, 0.5, params.seed ^ 0x777u)*params.scratches;
  roughness = mix(roughness, roughness*0.55, scratch);
  height -= scratch*0.03;
  tint *= 1.0 + scratch*0.15;

  let color = clamp(params.color.rgb*tint, vec3f(0.0), vec3f(1.0));
  textureStore(albedoOut, id.xy, vec4f(color, 1.0));
  textureStore(surfaceOut, id.xy, clamp(vec4f(height, roughness, 1.0, 1.0), vec4f(0.0), vec4f(1.0)));
}
