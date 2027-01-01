// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The script editor for Pixel and Material Script nodes: the kit's script editor over the node's FORM-flavored source
//! (egui's, in a slot of the page), its diagnostics, and then a control for every `param` the script declares (sliders,
//! vectors, and colors, with FORM's min, max, and step). Script values are stored as JSON in the node's `values` parameter, so changing a slider never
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
use crate::workbench::dialogs::close_row;
use joy_engine::development::graph_editor::{
    PageParams,
    ParamEdit,
};
use joy_engine::development::page::{
    self,
    Action,
    PageFields,
    PageUi,
};
use joy_engine::development::{
    ScriptDiagnostic,
    ScriptEditor,
    ScriptSyntax,
};
use joy_engine::egui::{
    self,
    Rect,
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
use joy_engine::runtime::ui_layout::show_region;
use joy_engine::scripting::ScriptLanguageSymbol;
use std::time::{
    Duration,
    Instant,
};

/// Checking runs on every keystroke (it's cheap); applying a script that checks out waits for a pause in typing.
const APPLY_DELAY: Duration = Duration::from_millis(350);

/// The page's slot for the source editor.
pub const SOURCE_SLOT: &str = "script-source";

/// The name of the line under the source, and what starts the names of the script's own parameters.
const CHECK_LINE: &str = "script-check";
const PARAMETER_PREFIX: &str = "script";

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
    /// The parameters' controls.
    controls: PageParams,
    show_reference: bool,
    /// Where the page has the source editor; nothing while no script node is shown.
    slot: Option<Rect>,
    /// Whether the source editor had the keyboard last frame: a press on the page takes it without egui noticing.
    was_focused: bool,
    /// Wheel movement over the source editor that it had no use for, in points; the inspector scrolls by it instead.
    spare_scroll: f32,
}

/// An edit to one of the script node's own parameters.
pub struct NodeEdit {
    pub node: String,
    pub param: String,
    pub edit: ParamEdit,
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
            controls: PageParams::default(),
            show_reference: false,
            slot: None,
            was_focused: false,
            spare_scroll: 0.0,
        }
    }

    /// Forget where the source editor was, before a page is built that may leave it out.
    pub fn hide(&mut self) {
        self.slot = None;
    }

    /// Where the page has the source editor.
    pub fn slot(&self) -> Option<Rect> {
        self.slot
    }

    /// How far the inspector should scroll for the wheel turning over the source editor since the last call, in points.
    pub fn take_spare_scroll(&mut self) -> f32 {
        std::mem::take(&mut self.spare_scroll)
    }

    /// Whether the language reference covers the page.
    pub fn is_reference_open(&self) -> bool {
        self.show_reference
    }

    /// The script's tools, the source editor's slot, and the script's parameters; returns edits to the node's `script`
    /// and `values` parameters.
    pub fn build(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        node: &GraphNode,
        values: &ParamValues,
    ) -> Vec<(String, ParamEdit)> {
        self.sync(node, values);
        let mut edits = Vec::new();
        let stored = parse_script_values(values.get(VALUES).and_then(ParamValue::as_str).unwrap_or(NO_VALUES));

        ui.class("graph-block material-script-tools").id("script-tools").element("div", |ui| {
            ui.class("caption spread").text(script_title(self.kind));
            let reference = Action::new("open-reference", "Reference").tip("Built-in functions, fields, and inputs");
            self.show_reference |= reference.clicked(ui);
            let reset = Action::new("reset-values", "Reset values").tip("Back to the defaults the script declares");
            if reset.clicked(ui) {
                fields.clear();
                edits.push((VALUES.to_owned(), ParamEdit::new(NO_VALUES, true)));
            }
        });

        let source = if self.error.is_some() { "material-source invalid" } else { "material-source" };
        ui.class(source).id("source").element("div", |ui| {
            self.slot = page::slot(ui, SOURCE_SLOT);
        });

        ui.class("graph-block").id("script-values").element("div", |ui| {
            self.check_line(ui);
            if !self.parameters.is_empty() {
                ui.class("caption material-subhead").text("Script parameters");
                if let Some(edit) = self.parameter_controls(ui, fields, &stored) {
                    let finished = edit.finished;
                    edits.push((VALUES.to_owned(), ParamEdit::new(with_value(&stored, edit), finished)));
                }
            }
            ui.class("caption material-subhead").text("Node");
        });
        edits
    }

    /// The language reference, while it is open: every keyword, function, and field.
    pub fn build_reference(&mut self, ui: &mut PageUi<'_>) {
        if !self.show_reference {
            return;
        }
        let groups = symbol_groups(&language_catalog(self.kind).symbols);
        let mut open = true;
        let closed = page::dialog(ui, "script-reference", script_title(self.kind), &mut open, |ui| {
            ui.class("hint").text(
                "FORM's syntax, run once per texel: param … meta(min=, max=, step=), let, if, repeat N as i, and one \
                 wrangle pixels in <input> as p { p.field = … }. Noise built-ins tile at whole-number scales.",
            );
            ui.class("scroll material-reference").id("symbols").element("div", |ui| {
                for (kind, symbols) in &groups {
                    ui.class("material-reference-kind").text(format!("{kind}s"));
                    for (index, symbol) in symbols.iter().enumerate() {
                        ui.scope((kind, index), |ui| reference_entry(ui, symbol));
                    }
                }
            });
            close_row(ui, "close-reference")
        });
        self.show_reference = open && (closed != Some(true));
    }

    /// Draw the source editor in its slot, as far as `clip` shows it, and the edit to the node once one applies: after a
    /// pause in typing, on leaving the editor, or on Ctrl/Cmd+Enter.
    pub fn draw(&mut self, ui: &mut Ui, clip: Rect) -> Option<NodeEdit> {
        let rect = self.slot.filter(Rect::is_positive)?;
        let shown = ui
            .scope(|ui| {
                ui.set_clip_rect(clip);
                show_region(ui, SOURCE_SLOT, rect, |ui| self.editor.show(ui, &mut self.source)).inner
            })
            .inner;
        if ui.rect_contains_pointer(clip) {
            // What the editor scrolled by is gone from the input by now.
            self.spare_scroll -= ui.input(|input| input.smooth_scroll_delta().y);
        }
        if shown.changed {
            self.apply_at = self.check().then(|| Instant::now() + APPLY_DELAY);
        }
        let focused = shown.response.has_focus();
        let left = std::mem::replace(&mut self.was_focused, focused) && !focused;
        let due = self.apply_at.is_some_and(|at| Instant::now() >= at);
        let edit = if (shown.run_requested && self.check()) || left {
            self.apply(true)
        } else if due {
            self.apply(false)
        } else {
            None
        }?;
        Some(NodeEdit {
            node: self.node.clone()?,
            param: SCRIPT.to_owned(),
            edit,
        })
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
            self.controls.clear();
            self.was_focused = false;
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

    /// Write the source to the node. `finished` ends the undo step, so the next edits are another.
    fn apply(&mut self, finished: bool) -> Option<ParamEdit> {
        self.apply_at = None;
        if (self.source == self.applied) && !finished {
            return None;
        }
        self.applied = self.source.clone();
        Some(ParamEdit::new(self.source.clone(), finished))
    }

    /// What the last check found.
    fn check_line(&self, ui: &mut PageUi<'_>) {
        if let Some(error) = &self.error {
            page::error(ui, CHECK_LINE, &error.formatted());
            return;
        }
        let count = self.parameters.len();
        let plural = if count == 1 { "" } else { "s" };
        let text = format!("Compiles · {count} parameter{plural} · Ctrl/Cmd+Enter applies now");
        page::label(ui, "material-check", CHECK_LINE, &text);
    }

    /// One control per script parameter, showing the stored value or the declared default.
    fn parameter_controls(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        stored: &ScriptValues,
    ) -> Option<ScriptEdit> {
        let resolved = resolve_script_values(&self.parameters, stored);
        let mut controls = ParameterControls {
            // Script parameters have no units, presets, or assets, so an empty document answers for them.
            document: GraphFile::new(&MATERIAL_FILE, MaterialSettings::default(), Default::default()),
            controls: &mut self.controls,
        };
        let mut change = None;
        for (parameter, value) in self.parameters.iter().zip(&resolved) {
            change = controls.show(ui, fields, parameter, value).or(change);
        }
        change
    }
}

/// Builds script parameters with the graph editor's own controls.
struct ParameterControls<'a> {
    document: GraphFile<MaterialSettings>,
    controls: &'a mut PageParams,
}

impl ParameterControls<'_> {
    fn show(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        parameter: &ScriptParameter,
        value: &[f64],
    ) -> Option<ScriptEdit> {
        match parameter.kind {
            ScriptParameterKind::Scalar => self.component(ui, fields, parameter, value, 0, &parameter.name),
            ScriptParameterKind::Vector => {
                let mut change = None;
                for (component, axis) in ["x", "y", "z"].iter().enumerate() {
                    let title = format!("{}.{axis}", parameter.name);
                    change = self.component(ui, fields, parameter, value, component, &title).or(change);
                }
                change
            }
            ScriptParameterKind::Color => self.color(ui, fields, parameter, value),
        }
    }

    /// A slider for one component of the parameter.
    fn component(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        parameter: &ScriptParameter,
        value: &[f64],
        component: usize,
        title: &str,
    ) -> Option<ScriptEdit> {
        let (minimum, maximum) = (parameter.min[component], parameter.max[component]);
        let spec = param::float(title, minimum, maximum, parameter.default[component])
            .step(parameter.step[component])
            .title(title);
        let edit = self.control(ui, fields, &spec, ParamValue::Number(value[component]))?;
        let mut next = value.to_vec();
        next[component] = edit.value.as_number()?;
        Some(ScriptEdit {
            name: parameter.name.clone(),
            value: next,
            finished: edit.finished,
        })
    }

    /// A color well, with an alpha slider once the color is (or defaults to) translucent.
    fn color(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        parameter: &ScriptParameter,
        value: &[f64],
    ) -> Option<ScriptEdit> {
        let default = &parameter.default;
        let spec =
            param::color(parameter.name.as_str(), [default[0], default[1], default[2]]).title(parameter.name.as_str());
        let alpha = value.get(ALPHA).copied().unwrap_or(1.0);
        let picked = self.control(ui, fields, &spec, ParamValue::Numbers(value[..ALPHA].to_vec()));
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
            change = self.component(ui, fields, parameter, value, ALPHA, &title).or(change);
        }
        change
    }

    fn control(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        spec: &ParamSpec,
        value: ParamValue,
    ) -> Option<ParamEdit> {
        let name = format!("{PARAMETER_PREFIX}:{}", spec.id);
        self.controls.show(ui, fields, &name, "", spec, &value, &self.document, &mut ())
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
fn reference_entry(ui: &mut PageUi<'_>, symbol: &ScriptLanguageSymbol) {
    let signature = if symbol.signatures.is_empty() { symbol.name.clone() } else { symbol.signatures.join("\n") };
    ui.class("material-signature").text(signature);
    let detail = if symbol.documentation.is_empty() {
        symbol.detail.clone()
    } else {
        format!("{} — {}", symbol.detail, symbol.documentation)
    };
    ui.class("hint").text(detail);
}
