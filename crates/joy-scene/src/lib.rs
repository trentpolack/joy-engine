// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Scene presentation: the bridge between engine content and the renderer, so the renderer never depends on gameplay,
//! FORM, or particle documents.
//!
//! [`LevelScene`] presents authored levels and runtime entities, [`AssetScene`] adds FORM meshes and per-entity particle
//! effects, [`PostProcessVolumes`] resolves `postProcess` volumes into the renderer's post-processing at a view point,
//! the presentation components' readers and schemas live in [`components`](RenderComponent) beside them, and the FORM
//! adapters ([`compile_form_mesh`], [`compile_cooked_form_mesh`], [`form_mesh_asset`], [`FormAssetLibrary`]) are the
//! only path from FORM output to the screen, live or cooked at build time. [`FormPlacement`]s carry the points a FORM
//! asset tags for its host, and [`placement_entities`] turns their `object` templates into level entities, so levels
//! can be built from procedural assets. [`environment_lighting`]
//! lights frames from the environment simulation, so games, tools, and previews present the same content the same way,
//! and the studio ([`prepare_studio_environment`]) is the one light tool previews inspect assets in.
//! Everything here draws through `joy-renderer`'s retained [`RenderScene`](joy_renderer::RenderScene);
//! `joy_engine::rendering` combines both crates for games and tools.

mod asset_scene;
mod components;
mod environment;
mod form_assets;
mod form_placements;
mod level_scene;
mod post_process_volumes;
mod studio_lighting;

pub use asset_scene::{
    AssetScene,
    AssetSceneError,
    AssetSceneStage,
    EffectInstance,
    LEVEL_FORM_SHADING,
};
pub use components::{
    ComponentError,
    EFFECT_COMPONENT_DEFAULTS,
    EffectComponentDefaults,
    EnvironmentComponent,
    LIGHT_COMPONENT_DEFAULTS,
    LightComponent,
    LightComponentDefaults,
    POST_PROCESS_COMPONENT_DEFAULTS,
    PostProcessComponent,
    PostProcessComponentDefaults,
    PostProcessShape,
    RENDER_COMPONENT_DEFAULTS,
    RenderComponent,
    RenderComponentDefaults,
    RenderSource,
    engine_component_catalog,
    presentation_component_schemas,
};
pub use environment::environment_lighting;
pub use form_assets::{
    FormAsset,
    FormAssetLibrary,
    FormMeshError,
    FormTextureCache,
    compile_cooked_form_mesh,
    compile_form_mesh,
    form_mesh_asset,
    form_mesh_asset_with_textures,
    primitive_box,
    primitive_sphere,
};
pub use form_placements::{
    FormPlacement,
    MAXIMUM_OBJECT_PLACEMENTS,
    PLACEMENT_COMPONENT,
    PLACEMENT_KIND,
    PLACEMENT_OBJECT,
    PLACEMENT_ROTATION,
    PLACEMENT_SCALE,
    PlacementLimitError,
    form_placements,
    placement_entities,
    placement_entity_id,
};
pub use level_scene::{
    LevelEntity,
    LevelScene,
    LevelSceneError,
};
pub use post_process_volumes::PostProcessVolumes;
pub use studio_lighting::{
    STUDIO_AMBIENT,
    STUDIO_BACKGROUND,
    STUDIO_KEY_DIRECTION,
    STUDIO_KEY_INTENSITY,
    prepare_studio_environment,
    studio_shadow_options,
};
