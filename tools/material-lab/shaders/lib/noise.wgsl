// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Deterministic, tileable noise built on joy-compute's integer hashing, so a seed gives the same material on every GPU
// (up to float rounding).
//
// Tiling: every function takes a `period` in lattice cells and wraps its lattice coordinates by it. Sampling at p =
// uv*period for uv in 0…1 covers exactly one period, so the result repeats seamlessly across the tile. Fractal octaves
// double the frequency and the period together, which keeps every octave seamless too.

fn randomCell4(cell: vec2i, seed: u32) -> vec4f {
  let a = hashCell(cell, seed);
  let b = pcg(a);
  let c = pcg(b);
  let d = pcg(c);
  return vec4f(hashToUnit(a), hashToUnit(b), hashToUnit(c), hashToUnit(d));
}

fn wrapCell(cell: vec2i, period: vec2i) -> vec2i {
  return wrapIndex(cell, period);
}

fn latticeGradient(cell: vec2i, period: vec2i, seed: u32) -> vec2f {
  let angle = randomCell(wrapCell(cell, period), seed)*TAU;
  return vec2f(cos(angle), sin(angle));
}

/**
 * Tileable gradient (Perlin) noise, about -1…1, repeating every `period` cells.
 */
fn perlin(p: vec2f, period: vec2i, seed: u32) -> f32 {
  let cell = vec2i(floor(p));
  let f = p - floor(p);
  let u = f*f*f*(f*(f*6.0 - 15.0) + 10.0);
  let va = dot(latticeGradient(cell, period, seed), f);
  let vb = dot(latticeGradient(cell + vec2i(1, 0), period, seed), f - vec2f(1.0, 0.0));
  let vc = dot(latticeGradient(cell + vec2i(0, 1), period, seed), f - vec2f(0.0, 1.0));
  let vd = dot(latticeGradient(cell + vec2i(1, 1), period, seed), f - vec2f(1.0, 1.0));

  // Unit gradients peak near ±0.7 in 2D; rescale to about ±1.
  return mix(mix(va, vb, u.x), mix(vc, vd, u.x), u.y)*1.4142135;
}

/**
 * Tileable value noise, 0…1: blockier than gradient noise, good for stains.
 */
fn valueNoise(p: vec2f, period: vec2i, seed: u32) -> f32 {
  let cell = vec2i(floor(p));
  let f = p - floor(p);
  let u = f*f*(3.0 - 2.0*f);
  let a = randomCell(wrapCell(cell, period), seed);
  let b = randomCell(wrapCell(cell + vec2i(1, 0), period), seed);
  let c = randomCell(wrapCell(cell + vec2i(0, 1), period), seed);
  let d = randomCell(wrapCell(cell + vec2i(1, 1), period), seed);
  return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

/**
 * Settings shared by the fractal sums. Octave n samples at 2ⁿ times the
 * frequency with 2ⁿ times the period, weighted by gainⁿ.
 */
struct Fractal {
  octaves: i32,
  gain: f32,
  seed: u32,
  pad0: u32,
}

// Shifts each octave by a different offset so their lattices don't line up. Whole-cell offsets keep the wrap exact.
fn octaveOffset(seed: u32, octave: i32) -> vec2f {
  let hash = pcg(octaveSeed(seed, octave) ^ 0x51ed270bu);
  return vec2f(f32(hash & 1023u), f32((hash >> 10u) & 1023u));
}

/**
 * Fractal Brownian motion over Perlin noise, about -1…1.
 */
fn fbm(p: vec2f, period: vec2i, fractal: Fractal) -> f32 {
  var sum = 0.0;
  var amplitude = 1.0;
  var norm = 0.0;
  var scale = 1.0;
  for(var octave = 0; octave < fractal.octaves; octave++) {
    let q = p*scale + octaveOffset(fractal.seed, octave);
    sum += amplitude*perlin(q, period*i32(scale), octaveSeed(fractal.seed, octave));
    norm += amplitude;
    amplitude *= fractal.gain;
    scale *= 2.0;
  }
  return sum/max(norm, 1e-6);
}

/**
 * Ridged multifractal, 0…1: sharp crests where the noise crosses zero.
 */
fn ridged(p: vec2f, period: vec2i, fractal: Fractal) -> f32 {
  var sum = 0.0;
  var amplitude = 1.0;
  var norm = 0.0;
  var weight = 1.0;
  var scale = 1.0;
  for(var octave = 0; octave < fractal.octaves; octave++) {
    let q = p*scale + octaveOffset(fractal.seed, octave);
    var ridge = 1.0 - abs(perlin(q, period*i32(scale), octaveSeed(fractal.seed, octave)));
    ridge = ridge*ridge;
    sum += ridge*amplitude*weight;
    norm += amplitude;
    weight = clamp(ridge*1.5, 0.0, 1.0);
    amplitude *= fractal.gain;
    scale *= 2.0;
  }
  return sum/max(norm, 1e-6);
}

/**
 * Billow noise, 0…1: rounded lumps and creased valleys.
 */
fn billow(p: vec2f, period: vec2i, fractal: Fractal) -> f32 {
  var sum = 0.0;
  var amplitude = 1.0;
  var norm = 0.0;
  var scale = 1.0;
  for(var octave = 0; octave < fractal.octaves; octave++) {
    let q = p*scale + octaveOffset(fractal.seed, octave);
    sum += amplitude*abs(perlin(q, period*i32(scale), octaveSeed(fractal.seed, octave)));
    norm += amplitude;
    amplitude *= fractal.gain;
    scale *= 2.0;
  }
  return sum/max(norm, 1e-6);
}

/**
 * Fractal value noise, 0…1.
 */
fn valueFbm(p: vec2f, period: vec2i, fractal: Fractal) -> f32 {
  var sum = 0.0;
  var amplitude = 1.0;
  var norm = 0.0;
  var scale = 1.0;
  for(var octave = 0; octave < fractal.octaves; octave++) {
    let q = p*scale + octaveOffset(fractal.seed, octave);
    sum += amplitude*valueNoise(q, period*i32(scale), octaveSeed(fractal.seed, octave));
    norm += amplitude;
    amplitude *= fractal.gain;
    scale *= 2.0;
  }
  return sum/max(norm, 1e-6);
}

/**
 * Tileable Worley (cellular) noise. Returns (F1, F2, the nearest cell's
 * random id in 0…1, distance to the nearest cell edge), distances in cells.
 * `jitter` 0 gives a square grid, 1 fully random points.
 *
 * The edge distance is exact (the distance to the bisector between the two
 * nearest points), which gives clean mortar lines and cracks of even width.
 */
fn cellular(p: vec2f, period: vec2i, jitter: f32, seed: u32) -> vec4f {
  let cell = vec2i(floor(p));
  let f = p - floor(p);

  var nearest = 1e9;
  var second = 1e9;
  var nearestOffset = vec2f(0.0);
  var nearestCell = vec2i(0);
  for(var y = -2; y <= 2; y++) {
    for(var x = -2; x <= 2; x++) {
      let neighbor = vec2i(x, y);
      let wrapped = wrapCell(cell + neighbor, period);
      let point = vec2f(neighbor) + 0.5 + (randomCell2(wrapped, seed) - 0.5)*jitter;
      let offset = point - f;
      let distance = length(offset);
      if(distance < nearest) {
        second = nearest;
        nearest = distance;
        nearestOffset = offset;
        nearestCell = wrapped;
      }
      else if(distance < second) {
        second = distance;
      }
    }
  }

  // Exact distance to the nearest Voronoi edge: the smallest distance to a bisector between the nearest point and any
  // other.
  var edge = 1e9;
  for(var y = -2; y <= 2; y++) {
    for(var x = -2; x <= 2; x++) {
      let neighbor = vec2i(x, y);
      let wrapped = wrapCell(cell + neighbor, period);
      let point = vec2f(neighbor) + 0.5 + (randomCell2(wrapped, seed) - 0.5)*jitter;
      let offset = point - f;
      let between = offset - nearestOffset;
      if(dot(between, between) > 1e-6) {
        edge = min(edge, dot(0.5*(nearestOffset + offset), normalize(between)));
      }
    }
  }
  return vec4f(nearest, second, randomCell(nearestCell, seed ^ 0x2545f491u), edge);
}
