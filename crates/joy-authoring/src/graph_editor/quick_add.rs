// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The floating "add node" menu: search as you type, arrow keys move, Enter adds, Escape or a click elsewhere closes.

use super::session::EditorSession;
use super::style;
use egui::{
    Align2,
    Color32,
    Frame,
    Key,
    Margin,
    Modifiers,
    Order,
    Pos2,
    Rect,
    Sense,
    Stroke,
    Ui,
    vec2,
};
use joy_node_graph::{
    GraphPosition,
    NodeDefinition,
    PortRef,
};
use joy_ui::theme::colors;

use crate::components;

/// Id salts of the menu and its search field within the canvas's `Ui`.
const QUICK_ADD_ID: &str = "graph-quick-add";
const QUICK_ADD_SEARCH_ID: &str = "graph-quick-add-search";

const WIDTH: f32 = 250.0;
const MAX_HEIGHT: f32 = 340.0;
const ROW: f32 = 22.0;

/// One open menu: where it opened, where the chosen node goes, and the output to wire it to when it opened from a
/// dropped wire.
pub(crate) struct QuickAdd {
    /// The pointer when it opened, on screen.
    anchor: Pos2,
    /// Where the chosen node goes, in graph units.
    pub(crate) position: GraphPosition,
    /// The output the new node gets wired to, and that output's port type.
    pub(crate) connect_from: Option<(PortRef, String)>,
    search: String,
    highlighted: usize,
    focused: bool,
}

/// What the menu did this frame.
pub(crate) enum QuickAddResult {
    Open,
    Add(String),
    Close,
}

impl QuickAdd {
    pub(crate) fn new(anchor: Pos2, position: GraphPosition, connect_from: Option<(PortRef, String)>) -> Self {
        QuickAdd {
            anchor,
            position,
            connect_from,
            search: String::new(),
            highlighted: 0,
            focused: false,
        }
    }

    /// Node types that match the search and can be added here (and, for a dropped wire, take its value), in registry
    /// order.
    fn matches<'a, S: Clone + PartialEq, T>(&self, session: &'a EditorSession<S, T>) -> Vec<&'a NodeDefinition<T>> {
        let registry = session.registry();
        registry
            .search(&self.search)
            .into_iter()
            .filter(|definition| session.can_add(&definition.id))
            .filter(|definition| match &self.connect_from {
                Some((_, source)) => definition.inputs.iter().any(|port| registry.can_connect(source, &port.port_type)),
                None => true,
            })
            .collect()
    }

    /// Draws the menu inside `bounds` (the canvas, on screen).
    pub(crate) fn show<S: Clone + PartialEq, T>(
        &mut self,
        ui: &Ui,
        bounds: Rect,
        session: &EditorSession<S, T>,
    ) -> QuickAddResult {
        let matches = self.matches(session);
        let (down, up, enter, escape) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        if escape {
            return QuickAddResult::Close;
        }
        let count = matches.len().max(1);
        if down {
            self.highlighted = (self.highlighted + 1) % count;
        }
        if up {
            self.highlighted = (self.highlighted + count - 1) % count;
        }
        self.highlighted = self.highlighted.min(matches.len().saturating_sub(1));
        if enter && let Some(definition) = matches.get(self.highlighted) {
            return QuickAddResult::Add(definition.id.clone());
        }

        // Keep the menu on screen.
        let left = (self.anchor.x).min(bounds.right() - WIDTH - 10.0).max(bounds.left() + 8.0);
        let top = (self.anchor.y).min(bounds.bottom() - MAX_HEIGHT).max(bounds.top() + 8.0);
        let search_id = ui.id().with(QUICK_ADD_SEARCH_ID);
        let mut result = QuickAddResult::Open;
        let area = egui::Area::new(ui.id().with(QUICK_ADD_ID))
            // A menu redrawn each frame inside a hosted tab must not restart its fade.
            .fade_in(false)
            .order(Order::Foreground)
            .fixed_pos(Pos2::new(left, top))
            .constrain(false)
            .show(ui.ctx(), |ui| {
                Frame::new()
                    .fill(colors::panel())
                    .stroke(Stroke::new(1.0, colors::border()))
                    .shadow(ui.visuals().popup_shadow)
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_width(WIDTH - 12.0);
                        ui.spacing_mut().item_spacing.y = 4.0;
                        let search = ui.add(
                            egui::TextEdit::singleline(&mut self.search)
                                .id(search_id)
                                .hint_text("Add node…")
                                .font(style::body(12.0))
                                .desired_width(f32::INFINITY),
                        );
                        search.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Add node"));
                        if !self.focused {
                            search.request_focus();
                            self.focused = true;
                        }
                        if search.changed() {
                            self.highlighted = 0;
                        }
                        egui::ScrollArea::vertical().max_height(MAX_HEIGHT - 44.0).auto_shrink([false, true]).show(
                            ui,
                            |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                let mut category = "";
                                for (index, definition) in matches.iter().enumerate() {
                                    if definition.category != category {
                                        category = &definition.category;
                                        ui.add_space(6.0);
                                        components::caption(ui, category, style::faint());
                                        ui.add_space(2.0);
                                    }
                                    let row = item(ui, &definition.title, index == self.highlighted);
                                    if (down || up) && index == self.highlighted {
                                        row.scroll_to_me(None);
                                    }
                                    if row.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                                        self.highlighted = index;
                                    }
                                    let row = if definition.description.is_empty() {
                                        row
                                    } else {
                                        row.on_hover_text(&definition.description)
                                    };
                                    if row.clicked() {
                                        result = QuickAddResult::Add(definition.id.clone());
                                    }
                                }
                                if matches.is_empty() {
                                    ui.add_space(6.0);
                                    ui.label(
                                        egui::RichText::new("No matching nodes")
                                            .font(style::body(11.0))
                                            .color(style::faint()),
                                    );
                                }
                            },
                        );
                    });
            });

        // A press anywhere else closes the menu.
        let pressed_outside = ui.input(|i| {
            i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|at| !area.response.rect.contains(at))
        });
        if pressed_outside && matches!(result, QuickAddResult::Open) {
            return QuickAddResult::Close;
        }
        result
    }
}

/// One row: the title, filled with the accent when highlighted.
fn item(ui: &mut Ui, title: &str, highlighted: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let (fill, text) =
        if highlighted { (colors::accent(), colors::on_accent()) } else { (Color32::TRANSPARENT, colors::text()) };
    ui.painter().rect_filled(rect, 0.0, fill);
    ui.painter().text(rect.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, title, style::strong(11.5), text);
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, highlighted, title));
    response
}
