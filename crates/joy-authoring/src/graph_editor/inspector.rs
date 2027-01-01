// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The selected node's header, parameters, and status: the node half of a tool's inspector. With nothing or several nodes
//! selected, tools show their document's settings instead, which are theirs to build (with [`param_row`](super::param_row)
//! for the same look).

use super::controls::{
    PageParams,
    css_color,
};
use super::session::EditorSession;
use super::{
    EditorHost,
    NodeStatus,
    ParamEdit,
    style,
};
use crate::page::{
    self,
    Action,
    PageFields,
    PageUi,
    TextField,
};
use joy_node_graph::{
    GraphNode,
    NodeDefinition,
    is_param_visible,
    resolve_params,
};
use joy_ui::theme::colors;

/// The names of the header's controls and of the status line.
const LABEL_FIELD: &str = "node-label";
const PIN_BUTTON: &str = "node-pin";
const STATUS_LINE: &str = "node-status";

/// What starts the names of a node's parameter controls.
const PARAM_PREFIX: &str = "param";

/// What the inspector shows of a node's type, apart from the session so edits can borrow that.
struct NodeKind {
    title: String,
    category: String,
    description: String,
}

/// The inspector's own state: which node it shows, and its parameter controls' selections and drags.
#[derive(Debug, Default)]
pub struct NodeInspector {
    label_node: Option<String>,
    params: PageParams,
}

impl NodeInspector {
    /// An inspector showing nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds the single selected node: its label (`node-label`, typed to rename it) and `node-pin`, the host's
    /// [`inspector_extras`](EditorHost::inspector_extras), a control called `param:<id>` per visible parameter, and the
    /// status line (`node-status`). Returns false, building nothing, when zero or several nodes are selected.
    pub fn build<S: Clone + PartialEq, T>(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        session: &mut EditorSession<S, T>,
        host: &mut impl EditorHost<S>,
    ) -> bool {
        let Some(node) = session.selected_node().cloned() else {
            self.label_node = None;
            return false;
        };
        // Another node's fields are never this one's.
        if self.label_node.as_ref() != Some(&node.id) {
            self.label_node = Some(node.id.clone());
            self.params.clear();
            fields.clear();
        }
        let definition = session.registry().get(&node.node_type);
        let specs = definition.map(|definition| definition.params.clone());
        let kind = definition.map(NodeKind::of);

        ui.class("graph-inspector").id(("node", &node.id)).element("div", |ui| {
            header(ui, fields, session, host, &node, kind.as_ref());
            let Some(specs) = specs else { return };
            let values = resolve_params(&specs, &node.params);
            let mut edits: Vec<(String, ParamEdit)> = host.inspector_extras(ui, fields, &node, &values);
            ui.class("graph-block graph-params").id("params").element("div", |ui| {
                for spec in &specs {
                    if !is_param_visible(spec, &values) || host.hides_param(&node.node_type, &spec.id) {
                        continue;
                    }
                    let name = format!("{PARAM_PREFIX}:{}", spec.id);
                    let value = &values[spec.id.as_str()];
                    let document = session.document();
                    let edit = self.params.show(ui, fields, &name, &node.id, spec, value, document, host);
                    edits.extend(edit.map(|edit| (spec.id.clone(), edit)));
                }
                if specs.is_empty() {
                    ui.class("hint").text("No settings.");
                }
            });
            for (param, edit) in edits {
                session.set_param(&node.id, &param, edit.value, edit.finished);
            }
            status(ui, host.node_status(&node.id));
        });
        true
    }
}

impl NodeKind {
    fn of<T>(definition: &NodeDefinition<T>) -> Self {
        Self {
            title: definition.title.clone(),
            category: definition.category.clone(),
            description: definition.description.clone(),
        }
    }
}

/// Category and type, the label (typed to rename the node), Pin, and the description.
fn header<S: Clone + PartialEq, T>(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    session: &mut EditorSession<S, T>,
    host: &impl EditorHost<S>,
    node: &GraphNode,
    kind: Option<&NodeKind>,
) {
    let color = kind.map_or(colors::danger(), |kind| host.category_color(&kind.category));
    let eyebrow = kind.map_or_else(|| node.node_type.clone(), |kind| format!("{} · {}", kind.category, kind.title));
    let placeholder = kind.map_or(node.node_type.as_str(), |kind| kind.title.as_str());
    let description = kind.map_or("This node type is not available in this build.", |kind| kind.description.as_str());

    ui.class("graph-block graph-header").id("header").element("header", |ui| {
        let style = format!("color: {}", css_color(style::text_color(color)));
        ui.class("graph-eyebrow").style(&style).text(eyebrow);
        ui.class("row").element("div", |ui| {
            let label = node.label.as_deref().unwrap_or_default();
            ui.class("graph-label");
            let field = TextField::new(LABEL_FIELD, label).hint(placeholder).label("Node label");
            if let Some(label) = field.show(ui, fields) {
                session.rename_node(&node.id, &label);
            }
            let pinned = session.pinned() == Some(node.id.as_str());
            let tip = format!("Keep this node in the {} (P)", host.preview_name());
            let pin = Action::new(PIN_BUTTON, if pinned { "Unpin" } else { "Pin" }).pressed(pinned).tip(&tip);
            if pin.clicked(ui) {
                session.toggle_pin(Some(&node.id));
            }
        });
        if !description.is_empty() {
            ui.class("hint").text(description);
        }
    });
}

/// The node's error, or how long it took.
fn status(ui: &mut PageUi<'_>, status: Option<&NodeStatus>) {
    let Some(status) = status else { return };
    let (classes, text) = match (&status.error, status.milliseconds) {
        (Some(error), _) => ("error-text", error.clone()),
        (None, Some(milliseconds)) => {
            let detail = status.detail.as_deref().filter(|detail| !detail.is_empty());
            let detail = detail.map(|detail| format!(" · {detail}")).unwrap_or_default();
            ("hint", format!("Built in {} ms{detail}", milliseconds.round()))
        }
        (None, None) => return,
    };
    ui.class("graph-block graph-status").id("status").element("footer", |ui| {
        page::label(ui, classes, STATUS_LINE, &text);
    });
}
