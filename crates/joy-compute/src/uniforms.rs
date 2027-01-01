// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Packing kernel parameters.

/// Packs a WGSL uniform struct made only of 4-byte scalars (f32, u32, i32), in declaration order. Kernel parameter
/// structs follow that rule so the packing never needs alignment tables: write fields in the order the WGSL struct
/// declares them. The byte size is padded to 16 as uniforms require.
#[derive(Clone, Debug, Default)]
pub struct UniformWriter {
    words: Vec<u32>,
}

impl UniformWriter {
    /// An empty block.
    pub fn new() -> Self {
        Self::default()
    }

    /// An `f32` (parameters are doubles on the CPU).
    pub fn f32(mut self, value: f64) -> Self {
        self.words.push((value as f32).to_bits());
        self
    }

    /// A `u32`: a seed, a count, an option's index, a flag.
    pub fn u32(mut self, value: u32) -> Self {
        self.words.push(value);
        self
    }

    /// An `i32`; values outside it wrap.
    pub fn i32(mut self, value: i64) -> Self {
        self.words.push(value as u32);
        self
    }

    /// An `f32` per color channel, then 1 (the `vec4f` a params struct starts with).
    pub fn color(self, color: [f64; 3]) -> Self {
        self.f32(color[0]).f32(color[1]).f32(color[2]).f32(1.0)
    }

    /// The packed struct, padded to a multiple of 16 bytes (at least 16).
    pub fn bytes(&self) -> Vec<u8> {
        let length = (self.words.len() * 4).div_ceil(16).max(1) * 16;
        let mut bytes: Vec<u8> = self.words.iter().flat_map(|word| word.to_le_bytes()).collect();
        bytes.resize(length, 0);
        bytes
    }

    /// Fields written so far.
    pub fn len(&self) -> usize {
        self.words.len()
    }

    /// Whether nothing has been written.
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
}

/// f32s as little-endian bytes, for lookup tables and textures.
pub fn f32_bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_le_bytes()).collect()
}

#[cfg(test)]
#[path = "uniforms.test.rs"]
mod tests;
