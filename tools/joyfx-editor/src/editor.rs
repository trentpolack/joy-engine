// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The JOYFX EDITOR script editor: the kit's script editor with the particle language catalog, the effect's parameter
//! names highlighted, and a fresh history whenever the owner switches emitters or documents, so programmatic refreshes
//! never become undo entries. It draws with egui into a space the page leaves.

use joy_engine::development::{
    ScriptDiagnostic,
    ScriptEditor,
    ScriptEditorResponse,
    ScriptSyntax,
};
use joy_engine::egui;
use joy_engine::particles::particle_language_catalog;

/// A particle script editor.
pub struct ParticleScriptEditor {
    editor: ScriptEditor,
    parameters: Vec<String>,
    owner: Option<(u64, usize)>,
}

impl ParticleScriptEditor {
    /// An editor identified by `id` (unique per editor).
    pub fn new(id: &str) -> Self {
        Self {
            editor: ScriptEditor::new(id, ScriptSyntax::particle()).with_catalog(particle_language_catalog()),
            parameters: Vec::new(),
            owner: None,
        }
    }

    /// Draw the editor for `text`, owned by emitter `emitter` of document `generation`, filling `ui`.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        text: &mut String,
        owner: (u64, usize),
        parameters: Vec<String>,
        diagnostics: Vec<ScriptDiagnostic>,
    ) -> ScriptEditorResponse {
        if self.owner != Some(owner) {
            // A document or emitter switch starts a new history.
            self.owner = Some(owner);
            self.editor.reset_history();
        }
        if parameters != self.parameters {
            self.editor.set_syntax(ScriptSyntax::particle().with_parameters(parameters.iter().map(String::as_str)));
            self.parameters = parameters;
        }
        if self.editor.diagnostics() != diagnostics.as_slice() {
            self.editor.set_diagnostics(diagnostics);
        }
        self.editor.show(ui, text)
    }
}
