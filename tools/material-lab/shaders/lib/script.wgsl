// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Helpers that generated pixel-script kernels call. Placed after common.wgsl and noise.wgsl. These are ordinary
// functions rather than WGSL built-ins on purpose: they define the edge cases (negative bases, empty ramps, zero
// vectors) the way FORM artists expect, and WGSL never evaluates them at shader-creation time, so a constant argument
// can't make the shader fail to compile.
//
// Keep the limits in step with SCRIPT_LIMIT in src/script/constants.ts.

const SCRIPT_PERIOD_MAX = 1024.0;
const SCRIPT_OCTAVES_MAX = 10.0;

/**
 * True unless `x` is an infinity or NaN. Tested on the bits, which the
 * compiler can't assume away the way it may assume floats are finite.
 */
fn scriptIsFinite(x: f32) -> bool {
  return (bitcast<u32>(x) & 0x7f800000u) != 0x7f800000u;
}

fn scriptFinite(x: f32) -> f32 {
  return select(0.0, x, scriptIsFinite(x));
}

fn scriptFinite4(v: vec4f) -> vec4f {
  return vec4f(scriptFinite(v.x), scriptFinite(v.y), scriptFinite(v.z), scriptFinite(v.w));
}

/**
 * `x^y` with FORM's (JavaScript's) meaning for negative bases: a whole
 * exponent works and keeps the sign when odd. A fractional power of a
 * negative number has no real value; it gives 0.
 */
fn scriptPow(x: f32, y: f32) -> f32 {
  if(y == 0.0) {
    return 1.0;
  }
  if(x == 0.0) {
    return 0.0;
  }
  let magnitude = pow(abs(x), y);
  if(x > 0.0) {
    return magnitude;
  }
  if(y != floor(y)) {
    return 0.0;
  }
  let odd = abs(y - 2.0*floor(y*0.5)) > 0.5;
  return select(magnitude, -magnitude, odd);
}

fn scriptPow3(x: vec3f, y: vec3f) -> vec3f {
  return vec3f(scriptPow(x.x, y.x), scriptPow(x.y, y.y), scriptPow(x.z, y.z));
}

fn scriptPow4(x: vec4f, y: vec4f) -> vec4f {
  return vec4f(scriptPow(x.x, y.x), scriptPow(x.y, y.y), scriptPow(x.z, y.z), scriptPow(x.w, y.w));
}

/**
 * Smooth 0…1 ramp from `low` to `high`. Equal edges make a hard step and
 * reversed edges a falling ramp (scripts reject both when constant, as FORM
 * does; parameters can still meet).
 */
fn scriptSmoothstep(low: f32, high: f32, x: f32) -> f32 {
  if(high == low) {
    return step(low, x);
  }
  let t = clamp((x - low)/(high - low), 0.0, 1.0);
  return t*t*(3.0 - 2.0*t);
}

fn scriptSmoothstep3(low: vec3f, high: vec3f, x: vec3f) -> vec3f {
  return vec3f(scriptSmoothstep(low.x, high.x, x.x), scriptSmoothstep(low.y, high.y, x.y), scriptSmoothstep(low.z, high.z, x.z));
}

fn scriptSmoothstep4(low: vec4f, high: vec4f, x: vec4f) -> vec4f {
  return vec4f(scriptSmoothstep(low.x, high.x, x.x), scriptSmoothstep(low.y, high.y, x.y), scriptSmoothstep(low.z, high.z, x.z), scriptSmoothstep(low.w, high.w, x.w));
}

/**
 * Unit vector, scaled first like FORM's so tiny vectors keep their
 * direction; a zero vector stays zero.
 */
fn scriptNormalize(v: vec3f) -> vec3f {
  let scale = max(max(abs(v.x), abs(v.y)), abs(v.z));
  if(scale == 0.0) {
    return vec3f(0.0);
  }
  let scaled = v/scale;
  return scaled/length(scaled);
}

/**
 * FORM's `noise(x, y, z)`: smooth value noise in -1…1 on an integer
 * lattice, bit-for-bit the same hash as joy-engine's FORM runtime (and
 * `src/script/form-noise.ts`). It doesn't tile.
 */
fn formNoise(x: f32, y: f32, z: f32) -> f32 {
  let p = vec3f(x, y, z);
  let base = floor(p);
  let t = p - base;
  let blend = t*t*(3.0 - 2.0*t);
  let cell = vec3i(base);
  var result = 0.0;
  for(var corner = 0u; corner < 8u; corner++) {
    let offset = vec3u(corner & 1u, (corner >> 1u) & 1u, (corner >> 2u) & 1u);
    let lattice = bitcast<vec3u>(cell + vec3i(offset));
    var hash = (lattice.x*374761393u) ^ (lattice.y*668265263u) ^ (lattice.z*1442695041u);
    hash = (hash ^ (hash >> 13u))*1274126177u;
    let sample = f32(hash ^ (hash >> 16u))/4294967295.0*2.0 - 1.0;
    let weight = select(1.0 - blend, blend, offset == vec3u(1u));
    result += sample*weight.x*weight.y*weight.z;
  }
  return clamp(result, -1.0, 1.0);
}

// Tileable noise on texture-space positions. `scale` is the number of features across the tile, rounded so the noise
// repeats exactly; the position's x and y are used.

fn scriptPeriod(scale: f32) -> i32 {
  return clamp(i32(clamp(floor(scale + 0.5), 1.0, SCRIPT_PERIOD_MAX)), 1, i32(SCRIPT_PERIOD_MAX));
}

fn scriptOctaves(octaves: f32) -> i32 {
  return clamp(i32(clamp(floor(octaves + 0.5), 1.0, SCRIPT_OCTAVES_MAX)), 1, i32(SCRIPT_OCTAVES_MAX));
}

/**
 * The node's seed varied by a script's optional per-call seed.
 */
fn scriptSeed(seed: u32, extra: f32) -> u32 {
  return pcg(seed ^ pcg(bitcast<u32>(i32(floor(extra + 0.5)))));
}

fn scriptPerlin(uv: vec3f, scale: f32, seed: u32) -> f32 {
  let period = scriptPeriod(scale);
  return perlin(uv.xy*f32(period), vec2i(period), seed);
}

fn scriptFractal(octaves: f32, seed: u32) -> Fractal {
  return Fractal(scriptOctaves(octaves), 0.5, seed, 0u);
}

fn scriptFbm(uv: vec3f, scale: f32, octaves: f32, seed: u32) -> f32 {
  let period = scriptPeriod(scale);
  return fbm(uv.xy*f32(period), vec2i(period), scriptFractal(octaves, seed));
}

fn scriptRidged(uv: vec3f, scale: f32, octaves: f32, seed: u32) -> f32 {
  let period = scriptPeriod(scale);
  return ridged(uv.xy*f32(period), vec2i(period), scriptFractal(octaves, seed));
}

fn scriptBillow(uv: vec3f, scale: f32, octaves: f32, seed: u32) -> f32 {
  let period = scriptPeriod(scale);
  return billow(uv.xy*f32(period), vec2i(period), scriptFractal(octaves, seed));
}

/**
 * Cellular noise: (F1, F2, cell id, edge distance), as `cellular` returns.
 */
fn scriptCellular(uv: vec3f, scale: f32, seed: u32) -> vec4f {
  let period = scriptPeriod(scale);
  return cellular(uv.xy*f32(period), vec2i(period), 1.0, seed);
}

/**
 * The per-texel random stream behind `rand()`: seeded by the texel and the
 * node seed, advanced by every call. Each call site mixes in its own number
 * so two calls in a row never repeat each other.
 */
fn scriptRandomStart(texel: vec2u, seed: u32) -> u32 {
  return hashCell(vec2i(texel), seed ^ 0x5bd1e995u);
}

fn scriptRand(state: ptr<function, u32>, site: u32) -> f32 {
  *state = pcg(*state ^ (site*0x9e3779b9u));
  return hashToUnit(*state);
}

/**
 * `rand(x)`: a 0…1 hash of a value (the same value, the same number).
 * Zero is canonicalised so 0 and -0 agree.
 */
fn scriptHash1(x: f32, seed: u32) -> f32 {
  let bits = select(bitcast<u32>(x), 0u, x == 0.0);
  return hashToUnit(pcg(bits ^ pcg(seed ^ 0x68e31da4u)));
}

fn scriptHash3(v: vec3f, seed: u32) -> f32 {
  let bits = select(bitcast<vec3u>(v), vec3u(0u), v == vec3f(0.0));
  return hashToUnit(pcg(bits.x ^ pcg(bits.y ^ pcg(bits.z ^ pcg(seed ^ 0x68e31da4u)))));
}
