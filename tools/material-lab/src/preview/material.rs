// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! A bake on the CPU, on its way to the preview: read back whole, mips and all, in one submission. The app evaluates
//! and bakes on a device of its own; the preview draws on the window's.

use crate::bake::{
    BakeSettings,
    BakedMaps,
};
use crate::gpu::lab_gpu::LabGpu;
use joy_engine::compute::readback::{
    TextureRegion,
    floats,
    read_textures,
};
use joy_engine::compute::wgpu;

/// An 8-bit RGBA texture's mip chain on the CPU, level 0 first, rows unpadded.
#[derive(Clone, Debug, PartialEq)]
pub struct MipChain {
    pub size: u32,
    pub levels: Vec<Vec<u8>>,
}

impl MipChain {
    /// Texels per side of `level`.
    pub fn level_size(&self, level: usize) -> u32 {
        (self.size >> level).max(1)
    }

    /// The largest level no bigger than `size` texels per side (or the smallest there is), with its size.
    pub fn level_at_most(&self, size: u32) -> (u32, &[u8]) {
        let level = (0..self.levels.len())
            .find(|&level| self.level_size(level) <= size)
            .unwrap_or(self.levels.len().saturating_sub(1));
        (self.level_size(level), &self.levels[level])
    }
}

/// Every mip level of square 8-bit RGBA textures.
fn mip_regions(texture: &wgpu::Texture) -> impl Iterator<Item = TextureRegion<'_>> {
    (0..texture.mip_level_count()).map(move |mip| {
        let size = (texture.width() >> mip).max(1);
        TextureRegion {
            texture,
            mip,
            width: size,
            height: size,
            texel_bytes: 4,
        }
    })
}

/// Split read-back levels into chains, one per texture.
fn chains(textures: &[&wgpu::Texture], levels: &mut impl Iterator<Item = Vec<u8>>) -> Vec<MipChain> {
    textures
        .iter()
        .map(|texture| MipChain {
            size: texture.width(),
            levels: levels.by_ref().take(texture.mip_level_count() as usize).collect(),
        })
        .collect()
}

/// Read square 8-bit RGBA textures back whole, in one submission.
pub fn read_mip_chains(gpu: &LabGpu, textures: &[&wgpu::Texture]) -> Result<Vec<MipChain>, String> {
    let regions: Vec<TextureRegion> = textures.iter().flat_map(|texture| mip_regions(texture)).collect();
    let mut levels = read_textures(gpu, &regions)?.into_iter();
    Ok(chains(textures, &mut levels))
}

/// Baked maps on the CPU, on their way to another device.
#[derive(Clone, Debug)]
pub struct BakedMapPixels {
    pub size: u32,
    pub base_color: MipChain,
    pub normal: MipChain,
    pub orm: MipChain,
    pub emissive: MipChain,
    /// Heights, `size * size` floats, row-major.
    pub height: Vec<f32>,
    pub settings: BakeSettings,
}

impl BakedMapPixels {
    /// Read a bake back (one submission).
    pub fn read(gpu: &LabGpu, maps: &BakedMaps) -> Result<BakedMapPixels, String> {
        let textures = [&maps.base_color, &maps.normal, &maps.orm, &maps.emissive];
        let height = maps.height.texture();
        let mut regions: Vec<TextureRegion> = textures.iter().flat_map(|texture| mip_regions(texture)).collect();
        regions.push(TextureRegion {
            texture: height,
            mip: 0,
            width: height.width(),
            height: height.height(),
            texel_bytes: 4,
        });
        let mut levels = read_textures(gpu, &regions)?.into_iter();
        let [base_color, normal, orm, emissive]: [MipChain; 4] =
            chains(&textures, &mut levels).try_into().expect("four chains");
        let height = floats(&levels.next().unwrap_or_default());
        Ok(BakedMapPixels {
            size: maps.size,
            base_color,
            normal,
            orm,
            emissive,
            height,
            settings: maps.settings,
        })
    }
}
