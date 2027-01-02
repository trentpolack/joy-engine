// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The authoring kit shared by Joy Editor, FORM EDITOR, JOYFX EDITOR, and MATERIAL LAB: [`page`] controls for editors
//! built as HTML and CSS, [`PropertyHistory`], [`PanelLayout`], the [`graph_editor`], the [`ScriptEditor`] with its
//! [`script_language_tools`], viewport gestures, and [`FileDialogs`] (see `docs/rust-authoring.md`).
//!
//! [`AuthoringTool`] is the contract that lets authoring tools run standalone (as a `joy-app` [`App`](joy_app::App))
//! and as Joy Editor tabs. Tools reach the kit through `joy_engine::development`, beside the development tools from
//! `joy-devtools`.

mod authoring_tool;
pub mod editor_shell;
pub mod file_dialogs;
pub mod graph_editor;
mod orbit_controls;
pub mod page;
pub mod panel_layout;
mod property_history;
mod script_editor;
pub mod script_language_tools;
mod viewport_input;
#[cfg(target_arch = "wasm32")]
mod web_file_input;

pub use authoring_tool::{
    AuthoringTool,
    ToolDocument,
    ToolFileReader,
    ToolHosting,
    ToolPreviewState,
};
pub use file_dialogs::{
    FileContents,
    FileDialogError,
    FileDialogEvent,
    FileDialogs,
    FileFilter,
    OpenRequest,
    OpenedFile,
    SaveRequest,
};
pub use joy_page_controls::lab_values;
pub use joy_page_controls::lab_values::{
    EditPhase,
    NumericRules,
    RejectedDraft,
    StepScale,
    is_modified,
    rerolled_seed,
};
pub use orbit_controls::OrbitControls;
pub use panel_layout::{
    MaximizeMode,
    PaneLimits,
    PaneSide,
    PanelLayout,
    PanelLayoutOptions,
};
pub use property_history::{
    PROPERTY_HISTORY_LIMIT,
    PropertyHistory,
};
pub use script_editor::{
    DocumentSymbolProvider,
    ScriptEditor,
    ScriptEditorResponse,
};
pub use script_language_tools::{
    CompletionItem,
    DiagnosticSeverity,
    ScriptDiagnostic,
    ScriptSyntax,
    Token,
    TokenKind,
};
pub use viewport_input::{
    ViewportActions,
    ViewportGesture,
    ViewportInput,
    ViewportShortcut,
};
