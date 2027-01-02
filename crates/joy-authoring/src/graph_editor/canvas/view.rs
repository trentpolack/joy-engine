// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! How the canvas looks: a grid, the wires as one SVG, and an element per node in a layer that pans and zooms as a whole.
//! Nodes are laid out once, in graph units; moving the view or a node only moves what is already there.

use std::fmt::Write;

use egui::{
    Color32,
    Pos2,
    Rect,
    Vec2,
    pos2,
    vec2,
};
use indexmap::IndexMap;
use joy_game_ui::{
    PageResponse,
    PageUi,
};
use joy_node_graph::{
    GraphNode,
    GraphPosition,
    PortRef,
    PortSpec,
};
use joy_ui::theme::{
    active_palette,
    colors,
};

use super::PortSide;
use crate::graph_editor::controls::css_color;
use crate::graph_editor::session::EditorSession;
use crate::graph_editor::style::port_color;
use crate::graph_editor::{
    EditorHost,
    NodeStatus,
};
use crate::page::{
    self,
    PageFields,
    PagePicture,
};

// A node's parts, in graph units from its top-left corner. `.graph-item` and its parts in `assets/editor.css` are laid
// out to match, because wires, hits, and framing are worked out from these.
pub(super) const NODE_WIDTH: f32 = 148.0;
const HEADER: f32 = 24.0;
const STRIPE: f32 = 3.0;
const THUMBNAIL: f32 = 146.0;
const PORTS_TOP: f32 = HEADER + THUMBNAIL + 4.0;
const PORT_ROW: f32 = 18.0;
const PORTS_BOTTOM: f32 = 5.0;
pub(super) const PORT_RADIUS: f32 = 5.5;
pub(super) const PIN_RADIUS: f32 = 7.0;

/// The grid's dots are this far apart in graph units, doubled until they are [`GRID_CLOSEST`] points apart, with a faint
/// line under every fourth row.
const GRID_STEP: f32 = 24.0;
const GRID_LINE: f32 = GRID_STEP * 4.0;
const GRID_CLOSEST: f32 = 8.0;
const GRID_LINE_CLOSEST: f32 = 12.0;

/// Below this zoom, build times are too small to read.
const TIME_ZOOM: f32 = 0.6;

/// What a wire's width in graph units is, and the thinnest it gets in points.
const WIRE_WIDTH: f32 = 2.2;
const WIRE_THINNEST: f32 = 1.0;

/// The error badge: a triangle with an exclamation mark.
const WARNING_ICON: &str = r#"<svg viewBox="0 0 14 12"><path class="sign" d="M7 .8L13 11.3H1z"/><path class="mark" d="M7 4.3v3.6M7 9.1v1.2"/></svg>"#;

/// Where the view is: how far the graph's origin is from the canvas's top left, in points, and the magnification.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct View {
    /// The canvas on the page, last frame.
    pub canvas: Rect,
    pub pan: Vec2,
    pub zoom: f32,
}

impl View {
    /// Where a graph position is on the page.
    pub fn to_page(self, at: GraphPosition) -> Pos2 {
        self.canvas.min + self.pan + (vec2(at.x as f32, at.y as f32) * self.zoom)
    }

    /// The graph position at a point of the page.
    pub fn to_graph(self, at: Pos2) -> GraphPosition {
        let local = (at - self.canvas.min - self.pan) / self.zoom;
        GraphPosition::new(f64::from(local.x), f64::from(local.y))
    }

    /// A node's frame on the page.
    pub fn node_rect(self, node: &NodeView) -> Rect {
        Rect::from_min_size(self.to_page(node.position), node.size * self.zoom)
    }

    /// A port's center on the page.
    pub fn port(self, node: GraphPosition, index: usize, side: PortSide) -> Pos2 {
        self.to_page(node) + (port_offset(index, side) * self.zoom)
    }

    /// The center of a node's pin button on the page.
    pub fn pin(self, node: GraphPosition) -> Pos2 {
        self.to_page(node) + (pin_offset() * self.zoom)
    }
}

/// One port as shown.
pub(super) struct PortView {
    pub id: String,
    pub title: String,
    pub port_type: String,
    pub optional: bool,
    pub color: Color32,
    connected: bool,
}

/// One node as shown this frame, in graph units.
pub(super) struct NodeView {
    pub id: String,
    pub position: GraphPosition,
    pub size: Vec2,
    pub inputs: Vec<PortView>,
    pub outputs: Vec<PortView>,
    title: String,
    category_color: Color32,
    error: Option<String>,
    thumbnail: Option<PagePicture>,
    milliseconds: Option<f64>,
}

impl NodeView {
    pub fn ports(&self, side: PortSide) -> &[PortView] {
        match side {
            PortSide::Input => &self.inputs,
            PortSide::Output => &self.outputs,
        }
    }

    fn port_rows(&self) -> usize {
        self.inputs.len().max(self.outputs.len())
    }
}

/// What the author is doing, as far as the picture of it goes.
pub(super) struct Scene<'a> {
    pub view: View,
    pub nodes: &'a [NodeView],
    /// The canvas's cursor and state, as classes.
    pub classes: &'a str,
    /// The wire being dragged.
    pub loose_wire: Option<LooseWire>,
    /// The port that wire would connect to, and whether it may.
    pub target: Option<(PortRef, PortSide, bool)>,
    pub marquee: Option<Rect>,
    pub hint: Option<&'a str>,
    /// Explain what the pointer rests on.
    pub explain: bool,
}

/// A wire with an end on the pointer, in points on the page.
pub(super) struct LooseWire {
    pub from: Pos2,
    pub to: Pos2,
    pub color: Color32,
}

/// Every node as it shows this frame. `heights` has the measured ones, in graph units, of nodes whose text wraps.
pub(super) fn node_views<S: Clone + PartialEq, T>(
    session: &EditorSession<S, T>,
    host: &impl EditorHost<S>,
    heights: &IndexMap<String, f32>,
) -> Vec<NodeView> {
    let registry = session.registry();
    let graph = session.graph();
    let node_view = |node: &GraphNode| {
        let definition = registry.get(&node.node_type);
        let ports = |specs: &[PortSpec], side: PortSide| -> Vec<PortView> {
            let connected = |port: &str| match side {
                PortSide::Input => graph.input_edge(&node.id, port).is_some(),
                PortSide::Output => {
                    graph.edges.iter().any(|edge| (edge.from.node == node.id) && (edge.from.port == port))
                }
            };
            let port_view = |spec: &PortSpec| PortView {
                id: spec.id.clone(),
                title: spec.title.clone(),
                port_type: spec.port_type.clone(),
                optional: spec.optional,
                color: port_color(registry, &spec.port_type),
                connected: connected(&spec.id),
            };
            specs.iter().map(port_view).collect()
        };
        let inputs = definition.map(|found| ports(&found.inputs, PortSide::Input)).unwrap_or_default();
        // The output node's pass-through outputs are for the runtime, not for wiring.
        let outputs = match definition {
            Some(found) if node.node_type != session.output_type() => ports(&found.outputs, PortSide::Output),
            _ => Vec::new(),
        };
        let status = host.node_status(&node.id);
        let error = match definition {
            Some(_) => status.and_then(|status| status.error.clone()),
            None => Some(format!("Unknown node type {}", node.node_type)),
        };
        let rows = inputs.len().max(outputs.len()) as f32;
        let plain = PORTS_TOP + (rows * PORT_ROW) + PORTS_BOTTOM;
        let measured = heights.get(&node.id).copied().filter(|_| error.is_some());
        let type_title = definition.map_or(node.node_type.as_str(), |found| found.title.as_str());
        NodeView {
            id: node.id.clone(),
            position: node.position,
            size: vec2(NODE_WIDTH, measured.unwrap_or(plain)),
            inputs,
            outputs,
            title: node.label.clone().unwrap_or_else(|| type_title.to_owned()),
            category_color: definition.map_or(colors::danger(), |found| host.category_color(&found.category)),
            thumbnail: status.and_then(|status: &NodeStatus| status.thumbnail.clone()).filter(|_| error.is_none()),
            milliseconds: status.and_then(|status| status.milliseconds).filter(|_| error.is_none()),
            error,
        }
    };
    graph.nodes.iter().map(node_view).collect()
}

impl Scene<'_> {
    /// Builds the canvas, called `name`, and returns its element, with the heights of nodes whose text wraps.
    pub fn build<S: Clone + PartialEq, T>(
        &self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        name: &str,
        session: &EditorSession<S, T>,
        preview_name: &str,
    ) -> (PageResponse, IndexMap<String, f32>) {
        let mut heights = IndexMap::new();
        let mut tip = None;
        ui.style(&self.grid_style());
        let classes = format!("graph-canvas {}", self.classes);
        let (canvas, ()) = page::element(ui, "div", &classes, name, |ui| {
            ui.class("graph-wires").html(&self.wires(session));
            let zoom = self.view.zoom;
            ui.style(&format!("transform: scale({zoom}); --graph-line: {}px", 1.0 / zoom));
            let (world, ()) = ui.class("graph-world").id("world").element("div", |ui| {
                for node in self.nodes {
                    let (height, node_tip) = self.build_node(ui, fields, session, node, preview_name);
                    if node.error.is_some() {
                        heights.extend(height.map(|height| (node.id.clone(), height)));
                    }
                    tip = tip.take().or(node_tip);
                }
            });
            ui.document().set_translate(world.node(), Some((self.view.pan.x, self.view.pan.y)));

            if let Some(marquee) = self.marquee {
                let corner = marquee.min - self.view.canvas.min;
                let size = marquee.size();
                let place =
                    format!("left: {}px; top: {}px; width: {}px; height: {}px", corner.x, corner.y, size.x, size.y);
                ui.class("graph-marquee").id("marquee").style(&place).element("i", |_| {});
            }
            if let Some(hint) = self.hint {
                ui.class("graph-hint").id("hint").text(hint);
            }
        });
        // Beside the canvas, as anything in it would be scaled with the graph.
        if let Some((element, text)) = tip.filter(|_| self.explain) {
            ui.tooltip(&element, &text);
        }
        (canvas, heights)
    }

    /// Builds one node. Returns its height in graph units, once it has been laid out, and what to say of the part under
    /// the pointer.
    fn build_node<S: Clone + PartialEq, T>(
        &self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        session: &EditorSession<S, T>,
        node: &NodeView,
        preview_name: &str,
    ) -> (Option<f32>, Option<(PageResponse, String)>) {
        let selected = session.is_selected(&node.id);
        let pin_state = if session.pinned() == Some(node.id.as_str()) {
            "graph-item-pin pinned"
        } else if session.preview_node() == Some(node.id.as_str()) {
            "graph-item-pin previewing"
        } else {
            "graph-item-pin"
        };
        let classes = match (selected, node.error.is_some()) {
            (false, false) => "graph-item",
            (true, false) => "graph-item selected",
            (false, true) => "graph-item failed",
            (true, true) => "graph-item selected failed",
        };
        let mut tip = None;

        ui.style(&format!("--graph-category: {}", css_color(node.category_color)));
        let (element, ()) = page::element(ui, "div", classes, &format!("graph:{}", node.id), |ui| {
            ui.class("graph-item-heading").id("heading").element("div", |ui| {
                ui.class("graph-item-title").text(&node.title);
                if node.error.is_some() {
                    ui.class("graph-item-warning").id("warning").html(WARNING_ICON);
                }
                let (pin, ()) = ui.class(pin_state).id("pin").element("i", |_| {});
                if pin.hovered() {
                    tip = Some((pin, format!("Pin to the {preview_name} (P)")));
                }
            });
            ui.class("graph-item-picture").id("picture").element("div", |ui| {
                if let Some(address) = node.thumbnail.as_ref().and_then(|picture| fields.picture(ui, picture)) {
                    let image = format!("background-image: url(\"{address}\")");
                    ui.style(&image).id("image").element("i", |_| {});
                }
                if let Some(milliseconds) = node.milliseconds.filter(|_| self.view.zoom >= TIME_ZOOM) {
                    ui.class("graph-item-time").text(format_time(milliseconds));
                }
            });
            let height = format!("height: {}px", node.port_rows() as f32 * PORT_ROW);
            ui.class("graph-item-ports").id("ports").style(&height).element("div", |ui| {
                for side in [PortSide::Input, PortSide::Output] {
                    for (index, port) in node.ports(side).iter().enumerate() {
                        let dot = self.build_port(ui, node, port, index, side);
                        if dot.hovered() {
                            let optional = if port.optional && (side == PortSide::Input) { ", optional" } else { "" };
                            tip = Some((dot, format!("{} ({}{optional})", port.title, port.port_type)));
                        }
                    }
                }
            });
            if let Some(error) = &node.error {
                ui.class("graph-item-error").text(error);
            }
        });
        let node_id = element.node();
        page::set_attribute(ui, node_id, "role", Some("group"));
        page::set_attribute(ui, node_id, "aria-label", Some(&format!("{} node", node.title)));
        ui.document().set_translate(node_id, Some((node.position.x as f32, node.position.y as f32)));

        if tip.is_none() && element.hovered() {
            let text = node.error.clone().or_else(|| node.milliseconds.map(format_time));
            tip = text.map(|text| (element, text));
        }
        let height = page::drawn_rect(ui, node_id).map(|drawn| drawn.height() / self.view.zoom);
        (height, tip)
    }

    /// One port: its dot and title. Returns the dot.
    fn build_port(
        &self,
        ui: &mut PageUi<'_>,
        node: &NodeView,
        port: &PortView,
        index: usize,
        side: PortSide,
    ) -> PageResponse {
        let mut classes = match side {
            PortSide::Input => "graph-port input",
            PortSide::Output => "graph-port output",
        }
        .to_owned();
        let target = self.target.as_ref().filter(|(target, target_side, _)| {
            (target.node == node.id) && (target.port == port.id) && (*target_side == side)
        });
        for (class, on) in [
            (" optional", port.optional),
            (" connected", port.connected),
            (" valid", target.is_some_and(|(_, _, valid)| *valid)),
            (" invalid", target.is_some_and(|(_, _, valid)| !valid)),
        ] {
            classes.push_str(if on { class } else { "" });
        }
        let top = index as f32 * PORT_ROW;
        ui.class(&classes).style(&format!("top: {top}px; --graph-port: {}", css_color(port.color)));
        let (_, dot) = ui.id((side, &port.id)).element("div", |ui| {
            let (dot, ()) = ui.id("dot").element("i", |_| {});
            ui.text(&port.title);
            dot
        });
        dot
    }

    /// Every wire, and the one being dragged, in points from the canvas's top left.
    fn wires<S: Clone + PartialEq, T>(&self, session: &EditorSession<S, T>) -> String {
        let find = |id: &str| self.nodes.iter().find(|node| node.id == id);
        let width = (WIRE_WIDTH * self.view.zoom).max(WIRE_THINNEST);
        let mut markup = format!("<svg fill=\"none\" stroke-width=\"{width}\">");
        for edge in &session.graph().edges {
            let (Some(from), Some(to)) = (find(&edge.from.node), find(&edge.to.node)) else { continue };
            let (Some(output), Some(input)) = (
                from.outputs.iter().position(|port| port.id == edge.from.port),
                to.inputs.iter().position(|port| port.id == edge.to.port),
            ) else {
                continue;
            };
            let start = self.view.port(from.position, output, PortSide::Output);
            let end = self.view.port(to.position, input, PortSide::Input);
            let color = css_color(from.outputs[output].color);
            let path = self.wire_path(start, end);
            let _ = write!(markup, "<path d=\"{path}\" stroke=\"{color}\" stroke-opacity=\"0.85\"/>");
        }
        if let Some(wire) = &self.loose_wire {
            let (path, color) = (self.wire_path(wire.from, wire.to), css_color(wire.color));
            let (dash, gap) = (6.0 * self.view.zoom, 4.0 * self.view.zoom);
            let _ = write!(markup, "<path d=\"{path}\" stroke=\"{color}\" stroke-dasharray=\"{dash} {gap}\"/>");
        }
        markup.push_str("</svg>");
        markup
    }

    /// A horizontal S-curve from an output to an input; the bend grows with the horizontal distance (40 graph units at
    /// least).
    fn wire_path(&self, from: Pos2, to: Pos2) -> String {
        let (from, to) = (from - self.view.canvas.min, to - self.view.canvas.min);
        let bend = ((to.x - from.x).abs() * 0.5).max(40.0 * self.view.zoom);
        format!("M{} {}C{} {} {} {} {} {}", from.x, from.y, from.x + bend, from.y, to.x - bend, to.y, to.x, to.y)
    }

    /// The dots and lines behind the graph, which move with it.
    fn grid_style(&self) -> String {
        let View {
            pan,
            zoom,
            ..
        } = self.view;
        let dark = active_palette().dark;
        let tint = |opacity: f32| {
            let level = if dark { 255 } else { 0 };
            format!("rgba({level}, {level}, {level}, {opacity})")
        };
        let mut step = GRID_STEP * zoom;
        while step < GRID_CLOSEST {
            step *= 2.0;
        }
        let dot = tint(if dark { 0.07 } else { 0.12 });
        // A dot is in the middle of its tile.
        let (dot_x, dot_y) = ((pan.x - (step * 0.5)).rem_euclid(step), (pan.y - (step * 0.5)).rem_euclid(step));
        let line = GRID_LINE * zoom;
        let line_color = tint(if line < GRID_LINE_CLOSEST {
            0.0
        } else if dark {
            0.025
        } else {
            0.05
        });
        let line_y = pan.y.rem_euclid(line);
        format!(
            "background-image: radial-gradient(circle, {dot} 1px, transparent 1.5px), \
             linear-gradient({line_color} 1px, transparent 1px); \
             background-size: {step}px {step}px, 100% {line}px; \
             background-position: {dot_x}px {dot_y}px, 0 {line_y}px"
        )
    }
}

/// A port's center from its node's top-left corner, in graph units.
fn port_offset(index: usize, side: PortSide) -> Vec2 {
    let x = match side {
        PortSide::Input => 0.0,
        PortSide::Output => NODE_WIDTH,
    };
    vec2(x, PORTS_TOP + (PORT_ROW * (index as f32 + 0.5)))
}

/// The pin button's center from its node's top-left corner.
fn pin_offset() -> Vec2 {
    vec2(NODE_WIDTH - 14.0, (HEADER + STRIPE) / 2.0)
}

fn format_time(milliseconds: f64) -> String {
    format!("{} ms", milliseconds.round())
}

/// The smallest rectangle around every node, in graph units.
pub(super) fn bounds<'a>(nodes: impl IntoIterator<Item = &'a NodeView>) -> Option<Rect> {
    nodes
        .into_iter()
        .map(|node| Rect::from_min_size(pos2(node.position.x as f32, node.position.y as f32), node.size))
        .reduce(Rect::union)
}
