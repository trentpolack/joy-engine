// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Every node type by category, searchable. Click adds a node at the middle of the canvas; drag drops it where you let
//! go.

use super::canvas::{
    GraphCanvas,
    LibraryDrag,
};
use super::session::EditorSession;
use super::{
    EditorHost,
    style,
};
use egui::{
    Align2,
    Color32,
    Frame,
    Margin,
    Rect,
    Sense,
    Ui,
    vec2,
};
use joy_node_graph::GraphPosition;
use joy_ui::theme::colors;

use crate::components;

const ROW: f32 = 24.0;

/// The library's search text and how many nodes it has placed (so repeated clicks don't stack nodes exactly).
#[derive(Debug, Default)]
pub struct LibraryPanel {
    search: String,
    placements: usize,
}

impl LibraryPanel {
    /// A library with an empty search.
    pub fn new() -> Self {
        Self::default()
    }

    /// Draws the panel filling the available space. Unique types already in the graph (the output) are grayed out.
    pub fn ui<S: Clone + PartialEq, T>(
        &mut self,
        ui: &mut Ui,
        session: &mut EditorSession<S, T>,
        canvas: &mut GraphCanvas,
        host: &impl EditorHost<S>,
    ) {
        let mut add = None;
        Frame::new()
            .inner_margin(Margin {
                left: 10,
                right: 10,
                top: 12,
                bottom: 10,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let search = ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("Search nodes")
                        .font(style::body(11.5))
                        .desired_width(f32::INFINITY),
                );
                search.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Search nodes"));
                ui.add_space(8.0);

                let registry = session.registry();
                let matches = registry.search(&self.search);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for category in registry.categories() {
                        let in_category: Vec<_> =
                            matches.iter().filter(|definition| definition.category == *category).collect();
                        if in_category.is_empty() {
                            continue;
                        }
                        let color = host.category_color(category);
                        ui.add_space(4.0);
                        components::caption(ui, category, style::text_color(color));
                        ui.add_space(2.0);
                        for definition in in_category {
                            let enabled = session.can_add(&definition.id);
                            if library_row(
                                ui,
                                &definition.id,
                                &definition.title,
                                &definition.description,
                                color,
                                enabled,
                            ) {
                                add = Some(definition.id.clone());
                            }
                        }
                        ui.add_space(8.0);
                    }
                });
            });

        if let Some(node_type) = add {
            let center = canvas.center();
            let offset = (self.placements % 6) as f64 * 24.0;
            self.placements += 1;
            let position = GraphPosition::new(center.x - 70.0 + offset, center.y - 90.0 + offset);
            canvas.add_node_at(session, &node_type, position);
        }
    }
}

/// One node type. Returns whether it was clicked; dragging it carries a [`LibraryDrag`] to the canvas.
fn library_row(ui: &mut Ui, id: &str, title: &str, description: &str, color: Color32, enabled: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click_and_drag());
    let active = enabled && (response.hovered() || response.dragged());
    if active {
        ui.painter().rect_filled(rect, 0.0, colors::panel());
        ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), 0.0, color);
    }
    let text = if enabled { colors::text() } else { style::with_opacity(colors::text(), 0.4) };
    ui.painter().text(rect.left_center() + vec2(11.0, 0.0), Align2::LEFT_CENTER, title, style::strong(11.5), text);
    if enabled {
        response.dnd_set_drag_payload(LibraryDrag(id.to_owned()));
    }
    let response =
        if description.is_empty() || response.dragged() { response } else { response.on_hover_text(description) };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, title));
    enabled && response.clicked()
}
