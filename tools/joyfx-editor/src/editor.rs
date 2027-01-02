// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The JOYFX EDITOR script editor: the kit's script editor with the particle language catalog, the effect's parameter
//! names highlighted, and a fresh history whenever the owner switches emitters or documents, so programmatic refreshes
//! never become undo entries. It draws with egui into a space the page leaves.

use joy_engine::development::page::{
    PageFields,
    PageUi,
};
use joy_engine::development::{
    ScriptDiagnostic,
    ScriptEditor,
    ScriptEditorResponse,
    ScriptSyntax,
};
use joy_engine::particles::particle_language_catalog;

/// A particle script editor.
pub struct ParticleScriptEditor {
    editor: ScriptEditor,
    parameters: Vec<String>,
    owner: Option<(u64, usize)>,
}

impl Default for ParticleScriptEditor {
    fn default() -> Self {
        Self {
            editor: ScriptEditor::new(ScriptSyntax::particle()).with_catalog(particle_language_catalog()),
            parameters: Vec::new(),
            owner: None,
        }
    }
}

impl ParticleScriptEditor {
    /// Get ready for the script of `owner`, a document's generation and an emitter in it, whose effect has `parameters`.
    pub fn open(&mut self, owner: (u64, usize), parameters: Vec<String>, diagnostics: Vec<ScriptDiagnostic>) {
        if self.owner != Some(owner) {
            // A document or emitter switch starts a new history.
            self.owner = Some(owner);
            self.editor.reset_history();
        }
        if parameters != self.parameters {
            self.editor.set_syntax(ScriptSyntax::particle().with_parameters(parameters.iter().map(String::as_str)));
            self.parameters = parameters;
        }
        self.editor.set_diagnostics(diagnostics);
    }

    /// Build the editor for `text`, the open script, with a text area called `name`.
    pub fn show(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        name: &str,
        text: &mut String,
    ) -> ScriptEditorResponse {
        self.editor.show(ui, fields, name, text)
    }
}
