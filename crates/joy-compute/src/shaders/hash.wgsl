// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// Deterministic hashing of lattice cells, so a seed gives the same result on every GPU. The libraries placed after this
// one build noise on it.

/**
 * PCG output permutation of one 32-bit state step; a fast, well-mixed hash.
 */
fn pcg(value: u32) -> u32 {
  let state = value*747796405u + 2891336453u;
  let word = ((state >> ((state >> 28u) + 4u)) ^ state)*277803737u;
  return (word >> 22u) ^ word;
}

fn hashCell(cell: vec2i, seed: u32) -> u32 {
  return pcg(bitcast<u32>(cell.x) + pcg(bitcast<u32>(cell.y) + pcg(seed)));
}

// Top 24 bits as a float in [0, 1).
fn hashToUnit(hash: u32) -> f32 {
  return f32(hash >> 8u)/16777216.0;
}

fn randomCell(cell: vec2i, seed: u32) -> f32 {
  return hashToUnit(hashCell(cell, seed));
}

fn randomCell2(cell: vec2i, seed: u32) -> vec2f {
  let hash = hashCell(cell, seed);
  return vec2f(hashToUnit(hash), hashToUnit(pcg(hash)));
}

fn octaveSeed(seed: u32, octave: i32) -> u32 {
  return pcg(seed + u32(octave)*0x9e3779b9u);
}
