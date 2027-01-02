// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The floating "add node" menu: search as you type, arrow keys move, Enter adds, Escape or a press elsewhere closes.

use super::session::EditorSession;
use crate::page::{
    self,
    PageFields,
    PageUi,
    TextField,
};
use joy_core::math::{
    Rect,
    Vec2,
};
use joy_game_ui::{
    PageEventKind,
    PageKey,
};
use joy_node_graph::{
    GraphPosition,
    NodeDefinition,
    PortRef,
};

/// The names of the menu, its search field, and its rows, before the node type's id.
const MENU: &str = "graph-menu";
const SEARCH_FIELD: &str = "graph-menu-search";
const ROW_PREFIX: &str = "add";

/// The menu's size, in logical points, which `.graph-menu` in `assets/editor.css` gives it.
const WIDTH: f32 = 250.0;
const MAX_HEIGHT: f32 = 340.0;
/// The space it keeps from the canvas's edges.
const MARGIN: f32 = 8.0;

/// One open menu: where it opened, where the chosen node goes, and the output to wire it to when it opened from a
/// dropped wire.
pub(crate) struct QuickAdd {
    /// The pointer when it opened, on the page.
    anchor: Vec2,
    /// Where the chosen node goes, in graph units.
    pub(crate) position: GraphPosition,
    /// The output the new node gets wired to, and that output's port type.
    pub(crate) connect_from: Option<(PortRef, String)>,
    search: String,
    highlighted: usize,
    /// The row last under the pointer, so that one scrolled under it is not highlighted.
    hovered: Option<usize>,
    /// It has been on the page before this frame.
    shown: bool,
}

/// What the menu did this frame.
pub(crate) enum QuickAddResult {
    Open,
    Add(String),
    Close,
}

impl QuickAdd {
    pub(crate) fn new(anchor: Vec2, position: GraphPosition, connect_from: Option<(PortRef, String)>) -> Self {
        QuickAdd {
            anchor,
            position,
            connect_from,
            search: String::new(),
            highlighted: 0,
            hovered: None,
            shown: false,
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

    /// Builds the menu over `canvas`, its place on the page.
    pub(crate) fn build<S: Clone + PartialEq, T>(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        canvas: Rect,
        session: &EditorSession<S, T>,
    ) -> QuickAddResult {
        // Keep the menu on the canvas.
        let corner = self.anchor - canvas.min;
        let left = corner.x.min(canvas.width() - WIDTH - MARGIN).max(MARGIN);
        let top = corner.y.min(canvas.height() - MAX_HEIGHT - MARGIN).max(MARGIN);
        ui.style(&format!("left: {left}px; top: {top}px"));
        let (menu, chosen) =
            page::element(ui, "div", "graph-menu", MENU, |ui| self.build_contents(ui, fields, session));
        // The arrow keys are the menu's own; the page would move its focus out of the search field with them.
        page::set_attribute(ui, menu.node(), "navkeys", Some("app"));
        if let Some(node_type) = chosen {
            return QuickAddResult::Add(node_type);
        }
        if !std::mem::replace(&mut self.shown, true) {
            fields.request_focus(SEARCH_FIELD);
        } else if fields.dismissed(ui, menu.node()) {
            return QuickAddResult::Close;
        }
        QuickAddResult::Open
    }

    /// The search field and the rows. Returns the node type the author chose.
    fn build_contents<S: Clone + PartialEq, T>(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &PageFields,
        session: &EditorSession<S, T>,
    ) -> Option<String> {
        let searched = self.search.clone();
        let entered = TextField::live(SEARCH_FIELD, &mut self.search, "Add node…", ui);
        if self.search != searched {
            self.highlighted = 0;
        }
        let matches = self.matches(session);
        let moved = self.move_highlight(ui, fields, matches.len());
        if entered && let Some(definition) = matches.get(self.highlighted) {
            return Some(definition.id.clone());
        }

        let mut chosen = None;
        let mut hovered = None;
        ui.class("scroll").id("graph-menu-nodes").element("div", |ui| {
            let mut category = "";
            for (index, definition) in matches.iter().enumerate() {
                if definition.category != category {
                    category = &definition.category;
                    page::caption(ui, category);
                }
                let highlighted = index == self.highlighted;
                let classes = if highlighted { "graph-menu-node highlighted" } else { "graph-menu-node" };
                let name = format!("{ROW_PREFIX}:{}", definition.id);
                let (row, ()) = page::element(ui, "button", classes, &name, |ui| {
                    ui.text(&definition.title);
                });
                // The search field keeps the keyboard.
                page::set_attribute(ui, row.node(), "tabindex", Some("-1"));
                if highlighted && moved {
                    ui.document().scroll_into_view(row.node());
                }
                if row.hovered() {
                    hovered = Some(index);
                }
                if !definition.description.is_empty() {
                    ui.tooltip(&row, &definition.description);
                }
                if row.clicked() {
                    chosen = Some(definition.id.clone());
                }
            }
            if matches.is_empty() {
                page::empty(ui, "No matching nodes");
            }
        });
        if hovered != self.hovered {
            self.hovered = hovered;
            self.highlighted = hovered.filter(|_| !moved).unwrap_or(self.highlighted);
        }
        chosen
    }

    /// Move the highlight among `count` rows with the arrow keys; returns whether they did.
    fn move_highlight(&mut self, ui: &mut PageUi<'_>, fields: &PageFields, count: usize) -> bool {
        let before = self.highlighted;
        let rows = count.max(1);
        let Some(search) = ui.document().element_by_id(SEARCH_FIELD) else {
            return false;
        };
        for event in fields.events_on(ui, search) {
            match event.kind {
                PageEventKind::Key {
                    key: PageKey::Down,
                    ..
                } => self.highlighted = (self.highlighted + 1) % rows,
                PageEventKind::Key {
                    key: PageKey::Up,
                    ..
                } => self.highlighted = (self.highlighted + rows - 1) % rows,
                _ => {}
            }
        }
        self.highlighted = self.highlighted.min(count.saturating_sub(1));
        self.highlighted != before
    }
}
