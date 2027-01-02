// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Joy Engine development tools: the development dock games share (the standard CONFIG and JOY-EDITOR menus), the
//! runtime statistics and console ([`DevTools`], [`Console`], and [`ConsoleVariables`]), config panels and
//! [`LiveTuning`], the [`PostProcessEditor`] for post-process volumes, and [`SceneEffectsControls`]. They are one HTML and
//! CSS page that [`DevTools`] owns and the shell draws over the game, styled by `assets/devtools.css`.
//! Development builds that turn the overlay off use the shell's development option; release and browser production
//! builds leave this crate out entirely (the facade's `devtools` feature), and the shell hands games an inert
//! `DevTools` instead.

#[cfg(not(target_arch = "wasm32"))]
mod config_file;
mod config_panel;
mod config_session;
mod console;
mod console_variables;
mod dev_editors;
mod dev_page;
mod dev_tools;
mod dock;
#[cfg(not(target_arch = "wasm32"))]
mod files;
mod live_tuning;
mod post_process_editor;
mod post_process_session;
pub mod render_variables;
mod scene_effects_controls;
mod stats_panel;
#[cfg(not(target_arch = "wasm32"))]
mod volume_file;

pub use config_panel::{
    ConfigEditor,
    ConfigEditorOptions,
    ConfigPanel,
    ConfigPanelResponse,
};
pub use config_session::{
    ConfigChangeAdapter,
    ConfigSaveAdapter,
    ConfigSession,
    ConfigSessionError,
};
pub use console::{
    Console,
    ConsoleLine,
    LineKind,
    StatOverlays,
};
pub use console_variables::{
    ConsoleError,
    ConsoleVariables,
    VariableDefinition,
    VariableKind,
    VariableValue,
};
pub use dev_editors::{
    DevEditors,
    DevEditorsOptions,
    TuningPanel,
    development_file,
};
#[doc(hidden)]
pub use dev_page::DevKey;
pub use dev_tools::DevTools;
pub use dock::DockTool;
pub use live_tuning::{
    LiveTuning,
    TuningError,
    TuningField,
};
pub use post_process_editor::{
    PostProcessEditor,
    PostProcessEditorError,
    PostProcessEditorOptions,
};
pub use post_process_session::{
    PostProcessConflict,
    PostProcessSession,
    PostProcessValue,
};
pub use scene_effects_controls::{
    EffectPreset,
    EffectQuality,
    EffectTuning,
    SCENE_EFFECTS,
    SceneEffectsControls,
};
