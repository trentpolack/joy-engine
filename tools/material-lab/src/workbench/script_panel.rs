// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The script editor for Pixel and Material Script nodes: the kit's script editor over the node's FORM-flavored source,
//! its diagnostics, and then a control for every `param` the script declares (sliders, vectors, and colors, with FORM's
//! min, max, and step). Script values are stored as JSON in the node's `values` parameter, so changing a slider never
//! recompiles the shader.

use crate::constants::{
    MATERIAL_FILE,
    node_type,
};
use crate::nodes::script::{
    SCRIPT,
    VALUES,
};
use crate::script::{
    ScriptError,
    ScriptKind,
    ScriptParameter,
    ScriptParameterKind,
    ScriptValue,
    ScriptValues,
    check_pixel_script,
    language_catalog,
    parse_script_values,
    resolve_script_values,
    serialize_script_values,
};
use crate::settings::MaterialSettings;
use joy_engine::development::graph_editor::{
    ParamEdit,
    controls,
};
use joy_engine::development::{
    NumericDrafts,
    ScriptDiagnostic,
    ScriptEditor,
    ScriptSyntax,
    components,
};
use joy_engine::egui::{
    self,
    RichText,
    Ui,
};
use joy_engine::node_graph::{
    GraphFile,
    GraphNode,
    ParamSpec,
    ParamValue,
    ParamValues,
    param,
};
use joy_engine::runtime::theme::{
    colors,
    layout,
};
use joy_engine::scripting::ScriptLanguageSymbol;
use std::time::{
    Duration,
    Instant,
};

/// Checking runs on every keystroke (it's cheap); applying a script that checks out waits for a pause in typing.
const APPLY_DELAY: Duration = Duration::from_millis(350);

/// The source editor's height in points.
const SOURCE_HEIGHT: f32 = 280.0;

/// The values of a script nobody has adjusted.
const NO_VALUES: &str = "{}";

/// The source being edited for one node, and what the last check found.
pub struct ScriptPanel {
    id: egui::Id,
    node: Option<String>,
    kind: ScriptKind,
    editor: ScriptEditor,
    source: String,
    /// The source last written to the node.
    applied: String,
    /// When a checked-out edit applies, if one is waiting.
    apply_at: Option<Instant>,
    /// The parameters of the last source that compiled.
    parameters: Vec<ScriptParameter>,
    /// The last check's error, for the line under the source.
    error: Option<ScriptError>,
    /// Numbers typed into the parameters' fields but not acceptable yet.
    drafts: NumericDrafts,
    show_reference: bool,
}

/// A parameter's new value this frame.
struct ScriptEdit {
    name: String,
    value: Vec<f64>,
    finished: bool,
}

impl ScriptPanel {
    /// A panel with no script. `id` tells editors apart, so each keeps its own text cursor and undo history.
    pub fn new(id: egui::Id) -> Self {
        ScriptPanel {
            id,
            node: None,
            kind: ScriptKind::Pixel,
            editor: script_editor(id, ScriptKind::Pixel),
            source: String::new(),
            applied: String::new(),
            apply_at: None,
            parameters: Vec::new(),
            error: None,
            drafts: NumericDrafts::default(),
            show_reference: false,
        }
    }

    /// The script editor and the script's parameters; returns edits to the node's `script` and `values` parameters.
    pub fn ui(&mut self, ui: &mut Ui, node: &GraphNode, values: &ParamValues) -> Vec<(String, ParamEdit)> {
        self.sync(node, values);
        let mut edits = Vec::new();
        let stored = parse_script_values(values.get(VALUES).and_then(ParamValue::as_str).unwrap_or(NO_VALUES));

        components::caption(ui, script_title(self.kind), colors::text());
        ui.horizontal(|ui| {
            let reference = ui.add(components::button("Reference"));
            if reference.on_hover_text("Built-in functions, fields, and inputs").clicked() {
                self.show_reference = true;
                // The source editor keeps the keyboard otherwise, and with it the dialog's keys.
                ui.memory_mut(|memory| memory.stop_text_input());
            }
            let reset = ui.add(components::button("Reset values"));
            if reset.on_hover_text("Back to the defaults the script declares").clicked() {
                self.drafts.clear();
                edits.push((VALUES.to_owned(), ParamEdit::new(NO_VALUES, true)));
            }
        });
        ui.add_space(layout::SPACE_XS);

        edits.extend(self.source_editor(ui));
        ui.add_space(layout::SPACE_XS);
        self.check_line(ui);

        if !self.parameters.is_empty() {
            ui.add_space(layout::SPACE_MD);
            components::caption(ui, "Script parameters", colors::text());
            ui.add_space(layout::SPACE_XS);
            if let Some(edit) = self.parameter_controls(ui, &stored) {
                let finished = edit.finished;
                edits.push((VALUES.to_owned(), ParamEdit::new(with_value(&stored, edit), finished)));
            }
        }
        ui.add_space(layout::SPACE_MD);
        components::caption(ui, "Node", colors::text());
        ui.add_space(layout::SPACE_XS);
        edits
    }

    /// The language reference: every keyword, function, and field. The editor draws it over everything, as a dialog
    /// opened from inside the inspector's scroll area doesn't take clicks.
    pub fn reference(&mut self, context: &egui::Context) {
        if !self.show_reference {
            return;
        }
        let groups = symbol_groups(&language_catalog(self.kind).symbols);
        let modal = egui::Modal::new(self.editor.id().with("reference")).show(context, |ui| {
            ui.set_width(620.0);
            ui.heading(RichText::new(script_title(self.kind)).strong());
            components::guidance(
                ui,
                "FORM's syntax, run once per texel: param … meta(min=, max=, step=), let, if, repeat N as i, and one \
                 wrangle pixels in <input> as p { p.field = … }. Noise built-ins tile at whole-number scales.",
            );
            ui.add_space(layout::SPACE_SM);
            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                for (kind, symbols) in &groups {
                    components::caption(ui, &format!("{kind}s"), colors::accent());
                    ui.add_space(layout::SPACE_XS);
                    for symbol in symbols {
                        reference_entry(ui, symbol);
                    }
                    ui.add_space(layout::SPACE_SM);
                }
            });
            ui.add_space(layout::SPACE_SM);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(components::button("Close")).clicked()
            })
            .inner
        });
        if modal.inner || modal.should_close() {
            self.show_reference = false;
        }
    }

    /// Take the node's stored source when the panel shows another node, or when the source changed elsewhere (undo)
    /// while nothing is waiting to apply.
    fn sync(&mut self, node: &GraphNode, values: &ParamValues) {
        let stored = values.get(SCRIPT).and_then(ParamValue::as_str).unwrap_or_default();
        let other_node = self.node.as_deref() != Some(node.id.as_str());
        let changed_elsewhere = (stored != self.applied) && (self.source == self.applied) && self.apply_at.is_none();
        if other_node {
            self.node = Some(node.id.clone());
            self.kind = script_kind(&node.node_type);
            self.editor = script_editor(self.id.with(&node.id), self.kind);
            self.drafts.clear();
        }
        if other_node || changed_elsewhere {
            self.editor.reset_history();
            self.source = stored.to_owned();
            self.applied = stored.to_owned();
            self.apply_at = None;
            self.parameters.clear();
            self.check();
        }
    }

    /// Check the source, keeping its parameters and marking its error. Returns whether it compiles.
    fn check(&mut self) -> bool {
        match check_pixel_script(&self.source, self.kind) {
            Ok(parameters) => {
                self.parameters = parameters;
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
        let diagnostic = |error: &ScriptError| {
            ScriptDiagnostic::error(error.line as usize, error.column as usize, error.message.as_str())
        };
        self.editor.set_diagnostics(self.error.iter().map(diagnostic).collect());
        self.error.is_none()
    }

    /// The source, and the edit to the node once one applies: after a pause in typing, on leaving the editor, or on
    /// Ctrl/Cmd+Enter.
    fn source_editor(&mut self, ui: &mut Ui) -> Option<(String, ParamEdit)> {
        let size = egui::vec2(ui.available_width(), SOURCE_HEIGHT);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let border = if self.error.is_some() { colors::danger() } else { colors::border() };
        let shown = joy_engine::runtime::ui_layout::show_region(ui, "script-source", rect, |ui| {
            self.editor.show(ui, &mut self.source)
        })
        .inner;
        let stroke = egui::Stroke::new(layout::BORDER_THIN, border);
        ui.painter().rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside);

        if shown.changed {
            self.apply_at = self.check().then(|| Instant::now() + APPLY_DELAY);
        }
        let due = self.apply_at.is_some_and(|at| Instant::now() >= at);
        if (shown.run_requested && self.check()) || shown.response.lost_focus() {
            self.apply(true)
        } else if due {
            self.apply(false)
        } else {
            None
        }
    }

    /// Write the source to the node. `finished` ends the undo step, so the next edits are another.
    fn apply(&mut self, finished: bool) -> Option<(String, ParamEdit)> {
        self.apply_at = None;
        if (self.source == self.applied) && !finished {
            return None;
        }
        self.applied = self.source.clone();
        Some((SCRIPT.to_owned(), ParamEdit::new(self.source.clone(), finished)))
    }

    /// What the last check found.
    fn check_line(&self, ui: &mut Ui) {
        if let Some(error) = &self.error {
            components::error_text(ui, error.formatted());
            return;
        }
        let count = self.parameters.len();
        let plural = if count == 1 { "" } else { "s" };
        let text = format!("Compiles · {count} parameter{plural} · Ctrl/Cmd+Enter applies now");
        ui.add(egui::Label::new(RichText::new(text).color(colors::success()).size(layout::TYPE_SM)).wrap());
    }

    /// One control per script parameter, showing the stored value or the declared default.
    fn parameter_controls(&mut self, ui: &mut Ui, stored: &ScriptValues) -> Option<ScriptEdit> {
        let resolved = resolve_script_values(&self.parameters, stored);
        let mut controls = ParameterControls {
            // Script parameters have no units, presets, or assets, so an empty document answers for them.
            document: GraphFile::new(&MATERIAL_FILE, MaterialSettings::default(), Default::default()),
            drafts: &mut self.drafts,
        };
        let mut change = None;
        for (parameter, value) in self.parameters.iter().zip(&resolved) {
            ui.push_id(("script-parameter", parameter.name.as_str()), |ui| {
                change = controls.show(ui, parameter, value).or(change.take());
            });
        }
        change
    }
}

/// Draws script parameters with the graph editor's own controls.
struct ParameterControls<'a> {
    document: GraphFile<MaterialSettings>,
    drafts: &'a mut NumericDrafts,
}

impl ParameterControls<'_> {
    fn show(&mut self, ui: &mut Ui, parameter: &ScriptParameter, value: &[f64]) -> Option<ScriptEdit> {
        match parameter.kind {
            ScriptParameterKind::Scalar => self.component(ui, parameter, value, 0, &parameter.name),
            ScriptParameterKind::Vector => {
                let mut change = None;
                for (component, axis) in ["x", "y", "z"].iter().enumerate() {
                    let title = format!("{}.{axis}", parameter.name);
                    change = self.component(ui, parameter, value, component, &title).or(change);
                }
                change
            }
            ScriptParameterKind::Color => self.color(ui, parameter, value),
        }
    }

    /// A slider for one component of the parameter.
    fn component(
        &mut self,
        ui: &mut Ui,
        parameter: &ScriptParameter,
        value: &[f64],
        component: usize,
        title: &str,
    ) -> Option<ScriptEdit> {
        let (minimum, maximum) = (parameter.min[component], parameter.max[component]);
        let spec = param::float(title, minimum, maximum, parameter.default[component])
            .step(parameter.step[component])
            .title(title);
        let edit = self.control(ui, &spec, ParamValue::Number(value[component]))?;
        let mut next = value.to_vec();
        next[component] = edit.value.as_number()?;
        Some(ScriptEdit {
            name: parameter.name.clone(),
            value: next,
            finished: edit.finished,
        })
    }

    /// A color well, with an alpha slider once the color is (or defaults to) translucent.
    fn color(&mut self, ui: &mut Ui, parameter: &ScriptParameter, value: &[f64]) -> Option<ScriptEdit> {
        let default = &parameter.default;
        let spec =
            param::color(parameter.name.as_str(), [default[0], default[1], default[2]]).title(parameter.name.as_str());
        let alpha = value.get(ALPHA).copied().unwrap_or(1.0);
        let picked = self.control(ui, &spec, ParamValue::Numbers(value[..ALPHA].to_vec()));
        let mut change = picked.and_then(|edit| {
            let mut next = edit.value.as_numbers()?.to_vec();
            next.push(alpha);
            Some(ScriptEdit {
                name: parameter.name.clone(),
                value: next,
                finished: edit.finished,
            })
        });
        if (default.get(ALPHA).copied().unwrap_or(1.0) < 1.0) || (alpha < 1.0) {
            let title = format!("{} alpha", parameter.name);
            change = self.component(ui, parameter, value, ALPHA, &title).or(change);
        }
        change
    }

    fn control(&mut self, ui: &mut Ui, spec: &ParamSpec, value: ParamValue) -> Option<ParamEdit> {
        controls::param_control(ui, "", spec, &value, &self.document, self.drafts, &mut ())
    }
}

/// A color's alpha component.
const ALPHA: usize = 3;

fn script_kind(node_type: &str) -> ScriptKind {
    if node_type == node_type::SCRIPT_MATERIAL { ScriptKind::Material } else { ScriptKind::Pixel }
}

fn script_title(kind: ScriptKind) -> &'static str {
    match kind {
        ScriptKind::Material => "Material script · FORM",
        ScriptKind::Pixel => "Pixel script · FORM",
    }
}

/// The kit's editor set up for `kind`'s language. Each node has its own, so undo never crosses nodes.
fn script_editor(id: egui::Id, kind: ScriptKind) -> ScriptEditor {
    let catalog = language_catalog(kind);
    ScriptEditor::new(id, ScriptSyntax::form_dialect(catalog)).with_catalog(catalog.clone())
}

/// The stored values with `edit` in them, as the node keeps them.
fn with_value(stored: &ScriptValues, edit: ScriptEdit) -> String {
    let mut values = stored.clone();
    let value = match edit.value[..] {
        [number] => ScriptValue::Number(number),
        _ => ScriptValue::Components(edit.value),
    };
    values.insert(edit.name, value);
    serialize_script_values(&values)
}

/// The catalog by kind, in catalog order.
fn symbol_groups(symbols: &[ScriptLanguageSymbol]) -> Vec<(&'static str, Vec<&ScriptLanguageSymbol>)> {
    let mut groups: Vec<(&'static str, Vec<&ScriptLanguageSymbol>)> = Vec::new();
    for symbol in symbols {
        let name = symbol.kind.as_str();
        match groups.iter_mut().find(|(group, _)| *group == name) {
            Some((_, symbols)) => symbols.push(symbol),
            None => groups.push((name, vec![symbol])),
        }
    }
    groups
}

/// One symbol of the reference: its signatures, then what it is.
fn reference_entry(ui: &mut Ui, symbol: &ScriptLanguageSymbol) {
    let signature = if symbol.signatures.is_empty() { symbol.name.clone() } else { symbol.signatures.join("\n") };
    ui.label(RichText::new(signature).monospace().color(colors::text()).size(layout::TYPE_CODE));
    let detail = if symbol.documentation.is_empty() {
        symbol.detail.clone()
    } else {
        format!("{} — {}", symbol.detail, symbol.documentation)
    };
    components::guidance(ui, detail);
    ui.add_space(layout::SPACE_XS);
}
