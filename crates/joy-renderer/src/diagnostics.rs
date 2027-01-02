// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Scene counters. Count submissions where the passes record them, and explain material choices from the same
//! prepared entries that built the camera queue. No GPU queries or references to live assets are needed.

use crate::draw_items::OpaqueQueues;
use crate::material::{
    MaterialCache,
    ShadingModels,
    UNLIT_MODEL_ID,
};

/// Draw calls in the scene total. Full-screen post effects, profiling markers and the host interface are excluded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PassDraws {
    /// Shadow maps, including point atlas tile clears.
    pub shadows: usize,
    /// Opaque depth pre-pass.
    pub depth: usize,
    /// Geometry writing deferred surfaces.
    pub gbuffer: usize,
    /// Full-screen lighting draws.
    pub lighting: usize,
    /// Forward opaque draws, including terrain when forward.
    pub forward: usize,
    /// Atmospheric sky.
    pub sky: usize,
    /// Transparent draws, including those recorded inside the scene pass.
    pub transparent: usize,
}

impl PassDraws {
    /// Total scene draw calls across all passes.
    pub fn total(self) -> usize {
        self.shadows + self.depth + self.gbuffer + self.lighting + self.forward + self.sky + self.transparent
    }
}

/// One directional shadow map in near-to-far order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CascadeStats {
    /// Mesh submesh instances held in the map, including when reused.
    pub casters: usize,
    /// Whether this frame drew the map again.
    pub rendered: bool,
}

/// One opaque material drawn in the forward pass, grouped by asset identity across meshes and transient surfaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForwardMaterial {
    /// Process-unique MaterialAsset ID, including for unnamed assets.
    pub id: u64,
    /// Authored name, possibly empty.
    pub name: String,
    /// Registered shading model.
    pub model: String,
    /// First condition that chose the forward path.
    pub reason: &'static str,
    /// Number of batches using this material.
    pub batches: usize,
    /// Total instances across those batches.
    pub instances: usize,
}

/// Camera queue counts. Opaque batches include mesh and transient materials. Terrain has its own LOD draws.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BatchStats {
    /// Batches that wrote the G-buffer.
    pub deferred: usize,
    /// Forward batches with no lighting.
    pub unlit: usize,
    /// Batches whose material or shading model requires forward lighting.
    pub fallback: usize,
    /// Deferred-capable batches in a forward-only frame.
    pub forward_only: usize,
    /// Blended meshes, transient ranges, and particle batches.
    pub transparent: usize,
    /// Details collected while material inspection is enabled.
    pub materials: Vec<ForwardMaterial>,
}

impl BatchStats {
    pub(crate) fn record(
        &mut self,
        opaque: &OpaqueQueues,
        transparent: usize,
        cache: &MaterialCache,
        models: &ShadingModels,
        forward_only: Option<&'static str>,
        inspect: bool,
    ) {
        let mut materials = std::mem::take(&mut self.materials);
        materials.clear();
        *self = Self {
            transparent,
            materials,
            ..Self::default()
        };

        // Only the inspector needs a grouping table or copies of asset names.
        let mut rows = std::collections::HashMap::new();
        for item in &opaque.shading_order {
            if item.material == crate::draw_items::OWN_MATERIAL {
                continue;
            }
            if item.deferred && forward_only.is_none() {
                self.deferred += 1;
                continue;
            }
            if item.model == UNLIT_MODEL_ID {
                self.unlit += 1;
            } else if !item.deferred {
                self.fallback += 1;
            } else {
                self.forward_only += 1;
            }
            if !inspect {
                continue;
            }

            let index = *rows.entry(item.material).or_insert_with(|| {
                let (name, reason) = cache.description(item.material);
                self.materials.push(ForwardMaterial {
                    id: item.material,
                    name: name.to_owned(),
                    model: models.get(item.model).definition.name.clone(),
                    reason: reason.or(forward_only).expect("a forward material has a routing reason"),
                    batches: 0,
                    instances: 0,
                });
                self.materials.len() - 1
            });
            let row = &mut self.materials[index];
            row.batches += 1;
            row.instances += item.instances.len();
        }
        self.materials.sort_unstable_by(|a, b| (&a.name, a.id).cmp(&(&b.name, b.id)));
    }
}
