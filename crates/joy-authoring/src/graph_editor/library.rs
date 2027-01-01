// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Every node type by category, searchable. Click adds a node at the middle of the canvas; drag drops it where you let
//! go. The canvas is egui's and never hears a drag that began on the page, so the library follows the drag itself and
//! hands the canvas the drop.

use super::EditorHost;
use super::canvas::GraphCanvas;
use super::controls::css_color;
use super::session::EditorSession;
use super::style;
use crate::page::{
    self,
    PageFields,
    PageUi,
    TextField,
};
use egui::{
    Pos2,
    pos2,
};
use joy_game_ui::PageEventKind;
use joy_node_graph::{
    GraphPosition,
    NodeDefinition,
};

/// The search field's name.
const SEARCH_FIELD: &str = "node-search";

/// How far a press on a row moves before it drags rather than clicks, in logical points.
const DRAG_THRESHOLD: f32 = 4.0;

/// The library's search text, its drag, and how many nodes it has placed (so repeated clicks don't stack nodes exactly).
#[derive(Debug, Default)]
pub struct LibraryPanel {
    search: String,
    placements: usize,
    /// The row being dragged.
    dragged: Option<NodeDrag>,
}

/// A node type on its way from the library to the canvas.
#[derive(Clone, Debug)]
struct NodeDrag {
    node_type: String,
    /// Where the press went down, and where the pointer is, in logical points.
    origin: Pos2,
    at: Pos2,
}

impl LibraryPanel {
    /// A library with an empty search.
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds the library, filling its column: the search field (`node-search`), then a button per
    /// node type (`node:<type id>`) by category. Click adds a node at the middle of the canvas; drag drops it where you
    /// let go. Unique types already in the graph are disabled.
    pub fn build<S: Clone + PartialEq, T>(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &PageFields,
        session: &mut EditorSession<S, T>,
        canvas: &mut GraphCanvas,
        host: &impl EditorHost<S>,
    ) {
        let mut clicked = None;
        let mut dropped = None;
        ui.class("graph-library").id("graph-library").element("div", |ui| {
            TextField::live(SEARCH_FIELD, &mut self.search, "Search nodes", ui);
            let registry = session.registry();
            let matches = registry.search(&self.search);
            ui.class("scroll").id("graph-library-nodes").element("div", |ui| {
                for category in registry.categories() {
                    let in_category: Vec<_> =
                        matches.iter().filter(|definition| definition.category == *category).collect();
                    if in_category.is_empty() {
                        continue;
                    }
                    let color = css_color(style::text_color(host.category_color(category)));
                    let style = format!("--graph-category: {color}");
                    ui.style(&style).id(("category", category)).element("section", |ui| {
                        ui.class("graph-category").text(category);
                        for definition in in_category {
                            let enabled = session.can_add(&definition.id);
                            let row = self.row(ui, fields, definition, enabled);
                            match row {
                                RowAction::Clicked => clicked = Some(definition.id.clone()),
                                RowAction::Dropped(at) => dropped = Some((definition.id.clone(), at)),
                                RowAction::None => {}
                            }
                        }
                    });
                }
                if matches.is_empty() {
                    page::empty(ui, "No matching nodes");
                }
            });
            self.drag_tag(ui, session);
        });

        if let Some(node_type) = clicked {
            self.place(session, canvas, &node_type);
        } else if let Some((node_type, at)) = dropped {
            canvas.drop_node(session, &node_type, at);
        }
    }

    /// Adds a clicked node type near the middle of the canvas.
    fn place<S: Clone + PartialEq, T>(
        &mut self,
        session: &mut EditorSession<S, T>,
        canvas: &mut GraphCanvas,
        node_type: &str,
    ) {
        let center = canvas.center();
        let offset = (self.placements % 6) as f64 * 24.0;
        self.placements += 1;
        let position = GraphPosition::new(center.x - 70.0 + offset, center.y - 90.0 + offset);
        canvas.add_node_at(session, node_type, position);
    }

    /// One node type: what the author did with its row.
    fn row<T>(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &PageFields,
        definition: &NodeDefinition<T>,
        enabled: bool,
    ) -> RowAction {
        let name = format!("node:{}", definition.id);
        let (response, ()) = page::element(ui, "button", "graph-node", &name, |ui| {
            ui.text(&definition.title);
        });
        let node = response.node();
        page::set_attribute(ui, node, "disabled", (!enabled).then_some(""));
        if !definition.description.is_empty() && self.dragged.is_none() {
            ui.tooltip(&response, &definition.description);
        }
        let mut action = if response.clicked() { RowAction::Clicked } else { RowAction::None };
        if !enabled {
            return RowAction::None;
        }
        for event in fields.events_on(ui, node) {
            match event.kind {
                PageEventKind::Press {
                    x,
                    y,
                } => {
                    self.dragged = Some(NodeDrag {
                        node_type: definition.id.clone(),
                        origin: pos2(x, y),
                        at: pos2(x, y),
                    });
                }
                PageEventKind::Drag {
                    x,
                    y,
                } => {
                    if let Some(drag) = &mut self.dragged {
                        drag.at = pos2(x, y);
                    }
                }
                PageEventKind::Release => {
                    if let Some(drag) = self.dragged.take().filter(NodeDrag::is_moving) {
                        action = RowAction::Dropped(drag.at);
                    }
                }
                _ => {}
            }
        }
        action
    }

    /// The dragged node type's name under the pointer.
    fn drag_tag<S: Clone + PartialEq, T>(&self, ui: &mut PageUi<'_>, session: &EditorSession<S, T>) {
        let Some(drag) = self.dragged.as_ref().filter(|drag| drag.is_moving()) else { return };
        let title = session.registry().get(&drag.node_type).map_or(drag.node_type.as_str(), |found| &found.title);
        let style = format!("left: {}px; top: {}px", drag.at.x + 12.0, drag.at.y + 8.0);
        ui.class("graph-drag").id("graph-drag").style(&style).text(title);
    }
}

/// What the author did with a library row this frame.
enum RowAction {
    None,
    Clicked,
    /// Dragged and let go here, in logical points.
    Dropped(Pos2),
}

impl NodeDrag {
    fn is_moving(&self) -> bool {
        self.origin.distance(self.at) > DRAG_THRESHOLD
    }
}
