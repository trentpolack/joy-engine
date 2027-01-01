// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The selected node's header, parameters and status: the node half of a tool's inspector. With nothing or several
//! nodes selected, tools show their document's settings instead, which are theirs to draw (with [`super::controls`]
//! for the same look).

use super::controls::param_control;
use super::session::EditorSession;
use super::{
    EditorHost,
    ParamEdit,
    style,
};
use egui::{
    Frame,
    Margin,
    RichText,
    Stroke,
    Ui,
};
use joy_node_graph::{
    ParamSpec,
    is_param_visible,
    resolve_params,
};
use joy_ui::theme::colors;

use crate::{
    NumericDrafts,
    components,
};

/// The inspector's own state: the label being typed, for the node it belongs to.
#[derive(Debug, Default)]
pub struct NodeInspector {
    label: String,
    label_node: Option<String>,
    /// Numbers typed but not acceptable yet, for the node shown.
    drafts: NumericDrafts,
}

impl NodeInspector {
    /// An inspector with nothing typed.
    pub fn new() -> Self {
        Self::default()
    }

    /// Draws the single selected node: category and type, its label (typed to rename it), Pin, description, a control
    /// per visible parameter and the host's status line. Returns false, drawing nothing, when zero or several nodes are
    /// selected.
    pub fn ui<S: Clone + PartialEq, T>(
        &mut self,
        ui: &mut Ui,
        session: &mut EditorSession<S, T>,
        host: &mut impl EditorHost<S>,
    ) -> bool {
        let Some(node) = session.selected_node().cloned() else {
            self.label_node = None;
            return false;
        };
        let definition = session.registry().get(&node.node_type).map(|definition| {
            (
                definition.title.clone(),
                definition.category.clone(),
                definition.description.clone(),
                definition.params.clone(),
            )
        });
        if self.label_node.as_ref() != Some(&node.id) {
            self.label_node = Some(node.id.clone());
            self.drafts.clear();
            self.label = node.label.clone().unwrap_or_default();
        }

        // Header: category · type, the label, Pin, the description.
        let color = definition.as_ref().map_or(colors::danger(), |(_, category, _, _)| host.category_color(category));
        let eyebrow = match &definition {
            Some((title, category, _, _)) => format!("{category} · {title}"),
            None => node.node_type.clone(),
        };
        let pinned = session.pinned() == Some(node.id.as_str());
        Frame::new()
            .inner_margin(Margin {
                left: 0,
                right: 0,
                top: 0,
                bottom: 10,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 6.0;
                components::caption(ui, &eyebrow, style::text_color(color));
                ui.horizontal(|ui| {
                    let placeholder = definition.as_ref().map_or(node.node_type.as_str(), |(title, ..)| title.as_str());
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut self.label)
                            .hint_text(placeholder)
                            .font(style::strong(16.0))
                            .frame(Frame::NONE)
                            .desired_width(ui.available_width() - 64.0),
                    );
                    field.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Node label"));
                    if field.lost_focus() {
                        session.rename_node(&node.id, &self.label);
                    }
                    let pin_text = if pinned { "Unpin" } else { "Pin" };
                    let pin =
                        ui.add(egui::Button::new(RichText::new(pin_text).font(style::strong(10.5)).color(if pinned {
                            colors::accent()
                        } else {
                            colors::text()
                        })));
                    let pin = pin.on_hover_text(format!("Keep this node in the {} (P)", host.preview_name()));
                    if pin.clicked() {
                        session.toggle_pin(Some(&node.id));
                    }
                });
                let description = definition
                    .as_ref()
                    .map_or("This node type is not available in this build.", |(_, _, description, _)| {
                        description.as_str()
                    });
                if !description.is_empty() {
                    ui.add(
                        egui::Label::new(RichText::new(description).font(style::body(11.0)).color(colors::muted()))
                            .wrap(),
                    );
                }
            });
        let separator = ui.available_rect_before_wrap();
        ui.painter().hline(separator.x_range(), separator.top(), Stroke::new(1.0, colors::line()));
        ui.add_space(12.0);

        let Some((_, _, _, specs)) = definition else { return true };
        let values = resolve_params(&specs, &node.params);
        let mut edits: Vec<(String, ParamEdit)> = host.inspector_extras(ui, &node, &values);
        ui.push_id(("graph-inspector", node.id.as_str()), |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            let shown: Vec<&ParamSpec> = specs
                .iter()
                .filter(|spec| is_param_visible(spec, &values) && !host.hides_param(&node.node_type, &spec.id))
                .collect();
            for spec in &shown {
                let value = &values[spec.id.as_str()];
                let document = session.document();
                if let Some(edit) = param_control(ui, &node.id, spec, value, document, &mut self.drafts, host) {
                    edits.push((spec.id.clone(), edit));
                }
            }
            if specs.is_empty() {
                ui.label(RichText::new("No settings.").font(style::body(11.0)).color(colors::muted()));
            }
        });
        for (param, edit) in edits {
            session.set_param(&node.id, &param, edit.value, edit.finished);
        }

        // Status: the error, or how long the node took.
        if let Some(status) = host.node_status(&node.id) {
            ui.add_space(4.0);
            let line = ui.available_rect_before_wrap();
            ui.painter().hline(line.x_range(), line.top(), Stroke::new(1.0, colors::line()));
            ui.add_space(10.0);
            let (text, color) = match (&status.error, status.milliseconds) {
                (Some(error), _) => (error.clone(), colors::danger()),
                (None, Some(milliseconds)) => {
                    let mut text = format!("Built in {} ms", milliseconds.round());
                    if let Some(detail) = status.detail.as_deref().filter(|detail| !detail.is_empty()) {
                        text.push_str(" · ");
                        text.push_str(detail);
                    }
                    (text, colors::muted())
                }
                (None, None) => (String::new(), colors::muted()),
            };
            if !text.is_empty() {
                ui.add(egui::Label::new(RichText::new(text).font(style::body(10.5)).color(color)).wrap());
            }
        }
        true
    }
}
