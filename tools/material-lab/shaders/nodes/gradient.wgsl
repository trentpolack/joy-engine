// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Gradient: linear, radial, angular and diamond ramps, repeated and optionally mirrored.
//
// Tiling: a linear ramp runs along a whole-number wave vector (waveX, waveY), so it completes whole ramps across the
// tile on both axes (the angle is snapped to such a vector on the CPU). The others are drawn around the center of each
// of `tiling` × `tiling` cells and hold their end value outside the inscribed circle or diamond, so neighboring cells
// meet without a seam.

struct Params {
  kind: u32,
  mirror: u32,
  tiling: f32,
  repeat: f32,

  // Radians, counter-clockwise on screen.
  angle: f32,

  // In repeats; slides the ramp forward.
  offset: f32,
  waveX: f32,
  waveY: f32,
}

@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var destination: texture_storage_2d<r32float, write>;

const KIND_LINEAR = 0u;
const KIND_RADIAL = 1u;
const KIND_ANGULAR = 2u;
const KIND_DIAMOND = 3u;

/**
 * A ramp position and how far it moves per output texel, so the step at
 * the end of each sawtooth can be smoothed over exactly one texel.
 */
struct Ramp {
  t: f32,
  texelStep: f32,

  // False where the ramp starts (the middle of a radial or diamond gradient): nothing comes before it, so there is no
  // step to smooth.
  continues: bool,
}

/**
 * Turn a ramp position into a 0…1 value: a sawtooth (rising, then
 * dropping back), or a rise and fall when mirrored.
 */
fn shapeRamp(ramp: Ramp) -> f32 {
  let s = fract(ramp.t);
  if(params.mirror == 1u) {
    return 1.0 - abs(2.0*s - 1.0);
  }
  let width = clamp(ramp.texelStep, 1e-5, 0.5);
  if(!ramp.continues || s >= width) {
    return s;
  }

  // The drop from 1 back to 0 spread over the first texel of each ramp.
  return mix(1.0, s, s/width);
}

fn linearRamp(uv: vec2f, texel: f32) -> Ramp {
  let wave = vec2f(params.waveX, params.waveY);
  return Ramp(dot(uv, wave) - params.offset, length(wave)*texel, true);
}

// Position within the current cell, centered, in cell units (-0.5…0.5).
fn cellPosition(uv: vec2f) -> vec2f {
  return fract(uv*params.tiling) - 0.5;
}

// Radial and diamond ramps run from the center (0) out to the edge of the cell's inscribed circle or diamond (1) and
// hold there.
fn outwardRamp(reach: f32, slope: f32, texel: f32) -> Ramp {
  let t = min(reach, 1.0)*params.repeat - params.offset;
  let texelStep = slope*params.repeat*params.tiling*texel;
  return Ramp(t, texelStep, t - texelStep > -params.offset);
}

fn angularRamp(local: vec2f, texel: f32) -> Ramp {
  // Sweep clockwise on screen from the ray pointing along `angle`.
  let direction = atan2(-local.y, local.x);
  let sweep = (params.angle - direction)/TAU;
  let t = (sweep - floor(sweep))*params.repeat - params.offset;
  let radius = max(length(local), 1e-4);
  return Ramp(t, params.repeat*params.tiling*texel/(TAU*radius), true);
}

@compute @workgroup_size(8, 8)
fn gradient(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(destination);
  if(any(id.xy >= size)) {
    return;
  }
  let uv = texelUv(id.xy, size);
  let texel = 1.0/f32(size.x);

  var ramp: Ramp;
  switch(params.kind) {
    case KIND_RADIAL: {
      ramp = outwardRamp(length(cellPosition(uv))*2.0, 2.0, texel);
    }
    case KIND_ANGULAR: {
      ramp = angularRamp(cellPosition(uv), texel);
    }
    case KIND_DIAMOND: {
      // Turning a diamond by `angle`; at 45° it becomes a square.
      let local = abs(rotate2(cellPosition(uv), params.angle));
      ramp = outwardRamp((local.x + local.y)*2.0, 2.0*sqrt(2.0), texel);
    }
    default: {
      ramp = linearRamp(uv, texel);
    }
  }
  textureStore(destination, id.xy, vec4f(clamp(shapeRamp(ramp), 0.0, 1.0), 0.0, 0.0, 0.0));
}
