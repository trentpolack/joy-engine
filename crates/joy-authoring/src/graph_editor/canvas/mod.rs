// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The node graph editor: nodes with live thumbnails, wires between ports, pan and zoom, marquee selection, quick-add,
//! and shortcuts, on the authoring page. [`input`] has what it hears, and [`view`] how it looks.

mod input;
mod view;

use std::cell::RefCell;
use std::rc::Rc;

use egui::{
    Pos2,
    Rect,
    Vec2,
    vec2,
};
use indexmap::IndexMap;
use joy_game_ui::{
    PageButton,
    PageEventKind,
    PageModifiers,
    PageTextFields,
    PageUi,
};
use joy_node_graph::{
    GraphPosition,
    ParamValues,
    PortRef,
};
use joy_ui::is_apple_platform;

use self::input::{
    CanvasEvent,
    CanvasInput,
    Command,
    DroppedImage,
};
use self::view::{
    LooseWire,
    NodeView,
    Scene,
    View,
};
use super::EditorHost;
use super::quick_add::{
    QuickAdd,
    QuickAddResult,
};
use super::session::EditorSession;
use crate::page::{
    self,
    PageFields,
};

/// The canvas's name on the page.
const CANVAS: &str = "graph-canvas";

/// Zoom limits.
const ZOOM_MIN: f32 = 0.2;
const ZOOM_MAX: f32 = 2.0;
/// How much scrolling (in points) zooms: a wheel that zooms by itself, and one with Ctrl or ⌘ held, which is also how
/// browsers report a pinch.
const WHEEL_ZOOM_PER_POINT: f32 = 0.0015;
const PINCH_ZOOM_PER_POINT: f32 = 0.005;
/// Scrolling this far at once (in points) is a wheel's notch, which glides. Trackpads glide by themselves.
const NOTCH: f32 = 8.0;
/// A glide covers this much of what is left in each [`GLIDE_SECONDS`].
const GLIDE_SHARE: f32 = 0.9;
const GLIDE_SECONDS: f32 = 0.1;
/// What is left of a glide (in points) when it ends.
const GLIDE_END: f32 = 0.25;
/// Space kept around the graph when framing it.
const FRAME_MARGIN: f32 = 48.0;
/// How far a press moves (in points) before it drags rather than clicks.
const DRAG_THRESHOLD: f32 = 4.0;
/// Two clicks this close, in seconds and points, are a double click.
const DOUBLE_CLICK_SECONDS: f64 = 0.4;
const DOUBLE_CLICK_DISTANCE: f32 = 6.0;

/// Text in nodes stays sharp at every zoom from this many device pixels up. Pages draw smaller scaled text from stretched
/// pictures of it, which blurs.
const SHARP_TEXT_FROM: f32 = 6.0;

/// What an almost empty graph says.
const EMPTY_HINT: &str = "Right-click or double-click to add a node · drag from a port to connect";

/// Which side of a node a port is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PortSide {
    /// Where a wire ends.
    Input,
    /// Where a wire starts.
    Output,
}

impl PortSide {
    fn other(self) -> PortSide {
        match self {
            PortSide::Input => PortSide::Output,
            PortSide::Output => PortSide::Input,
        }
    }
}

/// What a frame should fit next time the canvas is built.
#[derive(Clone, Copy, Debug, PartialEq)]
enum FrameRequest {
    All,
    Selection,
}

/// A button held down.
#[derive(Clone, Copy, Debug)]
struct Press {
    at: Pos2,
    button: PageButton,
    shift: bool,
    /// Shift, Ctrl, or ⌘ was held, so it adds to the selection.
    additive: bool,
    /// It pans, whatever it is over.
    pans: bool,
    /// It moved far enough to be a drag.
    dragged: bool,
}

/// A drag in progress.
#[derive(Clone, Debug)]
enum Gesture {
    Pan,
    Marquee {
        start: Pos2,
        additive: bool,
    },
    /// Nodes move with the pointer, from where they and it were.
    Move {
        start: Pos2,
        origins: IndexMap<String, GraphPosition>,
    },
    Connect {
        fixed: PortRef,
        fixed_side: PortSide,
        detached: bool,
    },
}

/// What the pointer is over.
#[derive(Clone, Debug, PartialEq)]
enum Hit {
    Background,
    Node(String),
    Pin(String),
    Port(PortRef, PortSide),
}

/// The graph editor's view state between frames: pan, zoom, the gesture in progress, and the quick-add menu. Build it
/// into the page with [`GraphCanvas::build`].
///
/// Input: drag a node to move the selection; drag the background for a marquee (Shift adds); right- or middle-drag,
/// Space-drag, or ⌘-drag on Apple platforms and Alt-drag elsewhere (anywhere, even over a node), to pan; scroll to pan
/// and Ctrl/⌘-scroll or pinch to zoom (or every wheel zooms, with [`GraphCanvas::wheel_zooms`]); right-click,
/// double-click the background, or press Tab for quick-add; double-click a node or press P to pin it; drag between ports
/// to wire, off an input to unwire, from an output onto empty canvas to add a node already wired; Delete, Ctrl/⌘-C, -V,
/// -D, -A, F to frame, and Escape to deselect. Images dropped on the window become nodes of the host's
/// [`image_node`](EditorHost::image_node).
///
/// The canvas has the keyboard once it is pressed, and while the pointer is over it. Points are on the page, in logical
/// pixels.
pub struct GraphCanvas {
    view: View,
    input: Rc<RefCell<CanvasInput>>,
    press: Option<Press>,
    gesture: Option<Gesture>,
    /// Where and when the last click was, in the page's seconds.
    last_click: Option<(Pos2, f64)>,
    quick_add: Option<QuickAdd>,
    frame: Option<FrameRequest>,
    seen_generation: Option<u64>,
    /// The pointer's last position over the canvas.
    pointer: Option<Pos2>,
    /// Each node's frame on the page, last frame.
    node_rects: IndexMap<String, Rect>,
    /// How tall nodes with an error came out, in graph units.
    node_heights: IndexMap<String, f32>,
    /// Scrolling not shown yet: points to pan by, and the zoom's logarithm.
    pan_left: Vec2,
    zoom_left: f32,
    /// When the canvas was last built, in the page's seconds.
    built_at: f64,
    /// ⌘ is the key that pans, rather than Alt.
    pub(super) pans_with_command: bool,
    /// Every wheel zooms about the pointer instead of scrolling panning and Ctrl/⌘-scrolling zooming. Off by default.
    pub wheel_zooms: bool,
}

impl Default for GraphCanvas {
    fn default() -> Self {
        Self::new()
    }
}

impl GraphCanvas {
    /// A canvas that frames the whole graph when it is first built.
    pub fn new() -> Self {
        GraphCanvas {
            view: View {
                canvas: Rect::NOTHING,
                pan: Vec2::ZERO,
                zoom: 1.0,
            },
            input: Rc::default(),
            press: None,
            gesture: None,
            last_click: None,
            quick_add: None,
            frame: None,
            seen_generation: None,
            pointer: None,
            node_rects: IndexMap::new(),
            node_heights: IndexMap::new(),
            pan_left: Vec2::ZERO,
            zoom_left: 0.0,
            built_at: 0.0,
            pans_with_command: is_apple_platform(),
            wheel_zooms: false,
        }
    }

    /// Builds the canvas, filling the space its parent gives it, after acting on the input since the last frame. A page
    /// has one.
    pub fn build<S: Clone + PartialEq, T>(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        session: &mut EditorSession<S, T>,
        host: &impl EditorHost<S>,
    ) {
        if self.seen_generation != Some(session.generation()) {
            self.seen_generation = Some(session.generation());
            self.frame = Some(FrameRequest::All);
            self.press = None;
            self.gesture = None;
            self.quick_add = None;
        }
        let document = ui.document();
        let text = PageTextFields {
            zoomed_from: SHARP_TEXT_FROM,
            ..document.text_fields()
        };
        document.set_text_fields(text);
        let element = document.element_by_id(CANVAS);
        self.view.canvas = element.and_then(|element| page::drawn_rect(ui, element)).unwrap_or(Rect::NOTHING);

        let now = ui.document().time();
        let events = std::mem::take(&mut self.input.borrow_mut().events);
        let mut nodes = view::node_views(session, host, &self.node_heights);
        self.fit_request(session, &nodes);
        for event in events {
            self.take_event(fields, session, host, &nodes, event, now);
            // Edits move nodes and add ports.
            nodes = view::node_views(session, host, &self.node_heights);
        }
        if let Some(element) = element {
            for event in fields.events_on(ui, element) {
                if let PageEventKind::Gesture(pinch) = event.kind {
                    self.stop(session);
                    self.zoom_at(Pos2::new(pinch.x, pinch.y), pinch.scale);
                    self.view.pan += vec2(pinch.pan.0, pinch.pan.1);
                }
            }
        }
        self.glide(now);

        ui.class("graph-view").id("graph-view").element("div", |ui| {
            self.build_scene(ui, fields, session, host, &nodes);
            self.build_quick_add(ui, fields, session);
        });
        self.node_rects.clear();
        let node_rect = |node: &NodeView| (node.id.clone(), self.view.node_rect(node));
        self.node_rects.extend(nodes.iter().map(node_rect));
    }

    /// The current magnification; 1 draws graph units as points.
    pub fn zoom(&self) -> f32 {
        self.view.zoom
    }

    /// The graph point at the middle of the canvas, where the library adds nodes.
    pub fn center(&self) -> GraphPosition {
        let canvas = self.view.canvas;
        if canvas.is_positive() { self.view.to_graph(canvas.center()) } else { GraphPosition::default() }
    }

    /// Adds a node where a library row was let go, `at` in logical points, if the canvas is there; returns whether it is.
    pub fn drop_node<S: Clone + PartialEq, T>(
        &self,
        session: &mut EditorSession<S, T>,
        node_type: &str,
        at: Pos2,
    ) -> bool {
        if !self.view.canvas.contains(at) {
            return false;
        }
        let point = self.view.to_graph(at);
        let position = GraphPosition::new(point.x - 70.0, point.y - 20.0);
        session.add_node(node_type, position, &ParamValues::new(), None);
        true
    }

    /// Fits every node in view (never zooming in past 100%) when the canvas is next built. Happens by itself when the
    /// session loads a document.
    pub fn frame_all(&mut self) {
        self.frame = Some(FrameRequest::All);
    }

    /// Fits the selected nodes (or every node, with none selected) in view.
    pub fn frame_selection(&mut self) {
        self.frame = Some(FrameRequest::Selection);
    }

    /// Adds a node (one undo step) at `position` and selects it.
    pub fn add_node_at<S: Clone + PartialEq, T>(
        &mut self,
        session: &mut EditorSession<S, T>,
        node_type: &str,
        position: GraphPosition,
    ) -> Option<String> {
        session.add_node(node_type, position, &ParamValues::new(), None)
    }

    /// Opens quick-add at a point of the page (inside the canvas).
    pub fn open_quick_add(&mut self, at: Pos2) {
        self.quick_add = Some(QuickAdd::new(at, self.view.to_graph(at), None));
    }

    /// Whether the quick-add menu is open.
    pub fn is_quick_add_open(&self) -> bool {
        self.quick_add.is_some()
    }

    /// A node's frame on the page as last built (for tests and overlays).
    pub fn node_screen_rect(&self, node: &str) -> Option<Rect> {
        self.node_rects.get(node).copied()
    }

    /// A port's center on the page, from the node's current position.
    pub fn port_screen_pos<S: Clone + PartialEq, T>(
        &self,
        session: &EditorSession<S, T>,
        port: &PortRef,
        side: PortSide,
    ) -> Option<Pos2> {
        let node = session.graph().node(&port.node)?;
        let definition = session.registry().get(&node.node_type)?;
        let ports = match side {
            PortSide::Input => &definition.inputs,
            PortSide::Output if node.node_type == session.output_type() => return None,
            PortSide::Output => &definition.outputs,
        };
        let index = ports.iter().position(|candidate| candidate.id == port.port)?;
        Some(self.view.port(node.position, index, side))
    }

    // -----------------------------------------------------------------------------------------------------------------
    // The View
    // -----------------------------------------------------------------------------------------------------------------

    fn zoom_at(&mut self, at: Pos2, factor: f32) {
        let before = self.view.to_graph(at);
        self.view.zoom = (self.view.zoom * factor).clamp(ZOOM_MIN, ZOOM_MAX);
        // What was under the pointer stays there.
        self.view.pan += at - self.view.to_page(before);
    }

    /// Frame what was asked for, once the canvas has a size.
    fn fit_request<S: Clone + PartialEq, T>(&mut self, session: &EditorSession<S, T>, nodes: &[NodeView]) {
        if !self.view.canvas.is_positive() {
            return;
        }
        let Some(request) = self.frame.take() else {
            return;
        };
        let selected = nodes.iter().filter(|node| session.is_selected(&node.id));
        let selected = view::bounds(selected).filter(|_| request == FrameRequest::Selection);
        let Some(bounds) = selected.or_else(|| view::bounds(nodes)) else {
            return;
        };
        let size = self.view.canvas.size();
        let room = size - Vec2::splat(FRAME_MARGIN * 2.0);
        let zoom = (room.x / bounds.width()).min(room.y / bounds.height()).min(1.0);
        self.view.zoom = zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        self.view.pan = (size * 0.5) - (bounds.center().to_vec2() * self.view.zoom);
        self.pan_left = Vec2::ZERO;
        self.zoom_left = 0.0;
    }

    /// Show some of the scrolling that is left, so that a wheel's notches run together.
    fn glide(&mut self, now: f64) {
        let elapsed = (now - self.built_at).max(0.0) as f32;
        self.built_at = now;
        let share = |left: f32| {
            if left < GLIDE_END { 1.0 } else { 1.0 - (1.0 - GLIDE_SHARE).powf(elapsed / GLIDE_SECONDS) }
        };
        if self.pan_left != Vec2::ZERO {
            let step = self.pan_left * share(self.pan_left.length());
            self.view.pan += step;
            self.pan_left -= step;
        }
        if self.zoom_left != 0.0 {
            let step = self.zoom_left * share(self.zoom_left.abs() / WHEEL_ZOOM_PER_POINT);
            self.zoom_left -= step;
            self.zoom_at(self.pointer.unwrap_or(self.view.canvas.center()), step.exp());
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Input
    // -----------------------------------------------------------------------------------------------------------------

    fn take_event<S: Clone + PartialEq, T>(
        &mut self,
        fields: &mut PageFields,
        session: &mut EditorSession<S, T>,
        host: &impl EditorHost<S>,
        nodes: &[NodeView],
        event: CanvasEvent,
        now: f64,
    ) {
        match event {
            CanvasEvent::Move(at) => self.pointer_moved(session, nodes, at),
            CanvasEvent::Press {
                at,
                button,
                modifiers,
                space,
            } => {
                self.pointer = Some(at);
                self.quick_add = None;
                // One button at a time.
                if self.press.is_none() {
                    self.press = Some(Press {
                        at,
                        button,
                        shift: modifiers.shift,
                        additive: modifiers.shift || modifiers.ctrl || modifiers.meta,
                        pans: (button != PageButton::Primary) || space || self.is_pan_modifier(modifiers),
                        dragged: false,
                    });
                }
            }
            CanvasEvent::Release {
                at,
                button,
            } => {
                self.pointer_moved(session, nodes, at);
                let Some(press) = self.press.take_if(|press| press.button == button) else {
                    return;
                };
                match self.gesture.take() {
                    Some(gesture) => self.finish(session, nodes, gesture, at),
                    None if !press.dragged => self.click(session, nodes, press, now),
                    None => {}
                }
            }
            CanvasEvent::Wheel {
                at,
                delta,
                modifiers,
            } => {
                self.pointer = Some(at);
                self.scroll(delta, modifiers);
            }
            CanvasEvent::Command(command) => self.command(fields, session, nodes, command),
            CanvasEvent::Paste(text) => {
                let point = self.view.to_graph(self.pointer.unwrap_or(self.view.canvas.center()));
                // Text that is not nodes leaves what the session copied itself.
                if !session.paste_text(&text, point) {
                    session.paste(point);
                }
            }
            CanvasEvent::Image(image) => self.add_image(session, host, &image),
            CanvasEvent::Cancel => self.stop(session),
        }
    }

    fn is_pan_modifier(&self, modifiers: PageModifiers) -> bool {
        if self.pans_with_command { modifiers.meta } else { modifiers.alt }
    }

    fn scroll(&mut self, delta: Vec2, modifiers: PageModifiers) {
        if self.quick_add.is_some() {
            return;
        }
        let zooms = modifiers.ctrl || modifiers.meta;
        let glides = delta.length() >= NOTCH;
        if zooms || self.wheel_zooms {
            self.zoom_left -= delta.y * if zooms { PINCH_ZOOM_PER_POINT } else { WHEEL_ZOOM_PER_POINT };
        } else if modifiers.shift && (delta.x == 0.0) {
            self.pan_left.x -= delta.y;
        } else {
            self.pan_left -= delta;
        }
        if !glides {
            self.view.pan += std::mem::take(&mut self.pan_left);
            let zoom = std::mem::take(&mut self.zoom_left);
            self.zoom_at(self.pointer.unwrap_or(self.view.canvas.center()), zoom.exp());
        }
    }

    fn pointer_moved<S: Clone + PartialEq, T>(
        &mut self,
        session: &mut EditorSession<S, T>,
        nodes: &[NodeView],
        at: Pos2,
    ) {
        let last = self.pointer.replace(at).unwrap_or(at);
        let Some(press) = &mut self.press else {
            return;
        };
        if !press.dragged {
            if press.at.distance(at) < DRAG_THRESHOLD {
                return;
            }
            press.dragged = true;
            let press = *press;
            self.gesture = match press.button {
                _ if press.pans => {
                    // The part of the drag that could still have been a click counts too.
                    self.view.pan += last - press.at;
                    Some(Gesture::Pan)
                }
                PageButton::Primary => Some(self.begin_drag(session, nodes, press)),
                _ => None,
            };
        }
        match &self.gesture {
            Some(Gesture::Pan) => self.view.pan += at - last,
            Some(Gesture::Move {
                start,
                origins,
            }) => {
                let moved = (at - *start) / self.view.zoom;
                session.move_nodes(origins, GraphPosition::new(f64::from(moved.x), f64::from(moved.y)));
            }
            _ => {}
        }
    }

    fn begin_drag<S: Clone + PartialEq, T>(
        &mut self,
        session: &mut EditorSession<S, T>,
        nodes: &[NodeView],
        press: Press,
    ) -> Gesture {
        match self.hit(nodes, press.at) {
            Hit::Port(port, side) => {
                // Dragging out of a connected input picks up its wire from the source.
                if side == PortSide::Input
                    && let Some(edge) = session.graph().input_edge(&port.node, &port.port).cloned()
                {
                    session.disconnect(&port.node, &port.port);
                    return Gesture::Connect {
                        fixed: edge.from,
                        fixed_side: PortSide::Output,
                        detached: true,
                    };
                }
                Gesture::Connect {
                    fixed: port,
                    fixed_side: side,
                    detached: false,
                }
            }
            Hit::Node(id) | Hit::Pin(id) => {
                if press.additive {
                    session.select([id], true);
                } else if !session.is_selected(&id) {
                    session.select([id], false);
                }
                let selected = session.graph().nodes.iter().filter(|node| session.is_selected(&node.id));
                Gesture::Move {
                    start: press.at,
                    origins: selected.map(|node| (node.id.clone(), node.position)).collect(),
                }
            }
            Hit::Background => {
                if !press.shift {
                    session.select(Vec::<String>::new(), false);
                }
                Gesture::Marquee {
                    start: press.at,
                    additive: press.shift,
                }
            }
        }
    }

    fn finish<S: Clone + PartialEq, T>(
        &mut self,
        session: &mut EditorSession<S, T>,
        nodes: &[NodeView],
        gesture: Gesture,
        at: Pos2,
    ) {
        match gesture {
            Gesture::Pan => {}
            Gesture::Move {
                ..
            } => session.end_gesture(),
            Gesture::Marquee {
                start,
                additive,
            } => self.finish_marquee(session, nodes, Rect::from_two_pos(start, at), additive),
            Gesture::Connect {
                fixed,
                fixed_side,
                detached,
            } => self.finish_connect(session, nodes, fixed, fixed_side, detached, at),
        }
    }

    fn finish_marquee<S: Clone + PartialEq, T>(
        &self,
        session: &mut EditorSession<S, T>,
        nodes: &[NodeView],
        marquee: Rect,
        additive: bool,
    ) {
        let hit = |node: &&NodeView| self.view.node_rect(node).intersects(marquee);
        let hits = nodes.iter().filter(hit).map(|node| node.id.clone());
        if additive {
            let mut next: Vec<String> = session.selection().iter().cloned().collect();
            next.extend(hits.filter(|id| !session.is_selected(id)));
            session.select(next, false);
        } else {
            session.select(hits, false);
        }
    }

    fn finish_connect<S: Clone + PartialEq, T>(
        &mut self,
        session: &mut EditorSession<S, T>,
        nodes: &[NodeView],
        fixed: PortRef,
        fixed_side: PortSide,
        detached: bool,
        at: Pos2,
    ) {
        match self.hit(nodes, at) {
            Hit::Port(port, side) if side == fixed_side.other() => {
                let (from, to) = if fixed_side == PortSide::Output { (fixed, port) } else { (port, fixed) };
                let _ = session.connect(from, to);
            }
            // Dropped on empty canvas from an output: offer nodes that can take it.
            Hit::Background if (fixed_side == PortSide::Output) && !detached => {
                let source = find_port(nodes, &fixed, fixed_side).map(|(_, port)| port.port_type.clone());
                if let Some(source_type) = source {
                    self.quick_add = Some(QuickAdd::new(at, self.view.to_graph(at), Some((fixed, source_type))));
                }
            }
            _ => {}
        }
    }

    /// A press that came up where it went down.
    fn click<S: Clone + PartialEq, T>(
        &mut self,
        session: &mut EditorSession<S, T>,
        nodes: &[NodeView],
        press: Press,
        now: f64,
    ) {
        match press.button {
            PageButton::Primary => {}
            PageButton::Secondary => return self.open_quick_add(press.at),
            _ => return,
        }
        let doubles = |(at, time): (Pos2, f64)| {
            ((now - time) < DOUBLE_CLICK_SECONDS) && (at.distance(press.at) < DOUBLE_CLICK_DISTANCE)
        };
        let double = self.last_click.take().is_some_and(doubles);
        if !double {
            self.last_click = Some((press.at, now));
        }
        match self.hit(nodes, press.at) {
            Hit::Pin(id) => session.toggle_pin(Some(&id)),
            Hit::Node(id) if double => session.toggle_pin(Some(&id)),
            Hit::Node(id) => session.select([id], press.additive),
            Hit::Background if double => self.open_quick_add(press.at),
            Hit::Background if !press.shift => session.select(Vec::<String>::new(), false),
            Hit::Background | Hit::Port(..) => {}
        }
    }

    fn command<S: Clone + PartialEq, T>(
        &mut self,
        fields: &mut PageFields,
        session: &mut EditorSession<S, T>,
        nodes: &[NodeView],
        command: Command,
    ) {
        match command {
            Command::Delete => {
                session.delete_selection();
            }
            Command::Duplicate => {
                session.duplicate_selection();
            }
            Command::Copy => {
                if let Some(text) = session.copy_selection() {
                    fields.copy(text);
                }
            }
            Command::SelectAll => session.select_all(),
            Command::Frame => {
                self.frame_selection();
                self.fit_request(session, nodes);
            }
            Command::Pin => {
                let first = session.selection().first().cloned();
                session.toggle_pin(first.as_deref());
            }
            Command::QuickAdd => self.open_quick_add(self.pointer.unwrap_or(self.view.canvas.center())),
            Command::Deselect => session.select(Vec::<String>::new(), false),
        }
    }

    /// An image dropped anywhere on the window becomes a node in the middle.
    fn add_image<S: Clone + PartialEq, T>(
        &self,
        session: &mut EditorSession<S, T>,
        host: &impl EditorHost<S>,
        image: &DroppedImage,
    ) {
        let Some(node) = host.image_node() else {
            return;
        };
        let center = self.center();
        let position = GraphPosition::new(center.x - 70.0, center.y - 90.0);
        session.import_image(&node.node_type, &node.param, &image.name, image.mime, &image.bytes, position);
    }

    /// Let go of whatever is being dragged, where it is.
    fn stop<S: Clone + PartialEq, T>(&mut self, session: &mut EditorSession<S, T>) {
        self.press = None;
        if let Some(Gesture::Move {
            ..
        }) = self.gesture.take()
        {
            session.end_gesture();
        }
    }

    /// The port, pin, node, or background under `at`. Later nodes are on top, so they are tested first.
    fn hit(&self, nodes: &[NodeView], at: Pos2) -> Hit {
        let reach = (view::PORT_RADIUS + 3.0) * self.view.zoom.max(0.7);
        for node in nodes.iter().rev() {
            for side in [PortSide::Input, PortSide::Output] {
                for (index, port) in node.ports(side).iter().enumerate() {
                    if self.view.port(node.position, index, side).distance(at) <= reach {
                        return Hit::Port(PortRef::new(&node.id, &port.id), side);
                    }
                }
            }
        }
        for node in nodes.iter().rev() {
            if self.view.pin(node.position).distance(at) <= ((view::PIN_RADIUS + 2.0) * self.view.zoom) {
                return Hit::Pin(node.id.clone());
            }
            if self.view.node_rect(node).contains(at) {
                return Hit::Node(node.id.clone());
            }
        }
        Hit::Background
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Building
    // -----------------------------------------------------------------------------------------------------------------

    fn build_scene<S: Clone + PartialEq, T>(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        session: &EditorSession<S, T>,
        host: &impl EditorHost<S>,
        nodes: &[NodeView],
    ) {
        let (loose_wire, target) = self.loose_wire(session, nodes);
        let marquee = match (&self.gesture, self.pointer) {
            (
                Some(Gesture::Marquee {
                    start,
                    ..
                }),
                Some(end),
            ) => Some(Rect::from_two_pos(*start, end)),
            _ => None,
        };
        let idle = self.press.is_none() && self.quick_add.is_none();
        let scene = Scene {
            view: self.view,
            nodes,
            classes: self.classes(nodes),
            loose_wire,
            target,
            marquee,
            hint: ((nodes.len() <= 1) && self.gesture.is_none()).then_some(EMPTY_HINT),
            explain: idle,
        };
        let (canvas, heights) = scene.build(ui, fields, CANVAS, session, host.preview_name());
        self.node_heights = heights;

        let node = canvas.node();
        for (attribute, value) in [("tabindex", "0"), ("role", "application"), ("aria-label", "Graph")] {
            page::set_attribute(ui, node, attribute, Some(value));
        }
        fields.add_surface(node, self.input.clone());
    }

    /// The classes that give the canvas its cursor, and hide the graph until it has been framed.
    fn classes(&self, nodes: &[NodeView]) -> &'static str {
        if !self.view.canvas.is_positive() || (self.frame.is_some() && !nodes.is_empty()) {
            return "unframed";
        }
        match &self.gesture {
            Some(
                Gesture::Pan
                | Gesture::Move {
                    ..
                },
            ) => "grabbing",
            Some(
                Gesture::Marquee {
                    ..
                }
                | Gesture::Connect {
                    ..
                },
            ) => "drawing",
            None if self.input.borrow().space => "pannable",
            None => match self.pointer.map(|at| self.hit(nodes, at)) {
                // A port reaches past its dot.
                Some(Hit::Port(..)) => "drawing",
                _ => "",
            },
        }
    }

    /// The wire being dragged, which snaps to a port that takes it, and the port under the pointer with whether it does.
    fn loose_wire<S: Clone + PartialEq, T>(
        &self,
        session: &EditorSession<S, T>,
        nodes: &[NodeView],
    ) -> (Option<LooseWire>, Option<(PortRef, PortSide, bool)>) {
        let Some(Gesture::Connect {
            fixed,
            fixed_side,
            ..
        }) = &self.gesture
        else {
            return (None, None);
        };
        let Some((anchor, port)) =
            self.port_on_page(nodes, fixed, *fixed_side).zip(find_port(nodes, fixed, *fixed_side))
        else {
            return (None, None);
        };
        let color = port.1.color;
        let pointer = self.pointer.unwrap_or(anchor);
        let target = match self.hit(nodes, pointer) {
            Hit::Port(port, side) if side != *fixed_side => {
                let (from, to) = if *fixed_side == PortSide::Output { (fixed, &port) } else { (&port, fixed) };
                let valid = session.graph().check_connection(session.registry(), from, to).is_ok();
                Some((port, side, valid))
            }
            _ => None,
        };
        let snapped = target.as_ref().filter(|(_, _, valid)| *valid);
        let end = snapped.and_then(|(port, side, _)| self.port_on_page(nodes, port, *side)).unwrap_or(pointer);
        let (from, to) = if *fixed_side == PortSide::Output { (anchor, end) } else { (end, anchor) };
        let wire = LooseWire {
            from,
            to,
            color,
        };
        (Some(wire), target)
    }

    fn port_on_page(&self, nodes: &[NodeView], port: &PortRef, side: PortSide) -> Option<Pos2> {
        let (index, _) = find_port(nodes, port, side)?;
        let node = nodes.iter().find(|node| node.id == port.node)?;
        Some(self.view.port(node.position, index, side))
    }

    fn build_quick_add<S: Clone + PartialEq, T>(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        session: &mut EditorSession<S, T>,
    ) {
        let Some(menu) = &mut self.quick_add else {
            return;
        };
        match menu.build(ui, fields, self.view.canvas, session) {
            QuickAddResult::Open => return,
            QuickAddResult::Close => {}
            QuickAddResult::Add(node_type) => {
                let from = menu.connect_from.as_ref().map(|(port, _)| port);
                session.add_node(&node_type, menu.position, &ParamValues::new(), from);
            }
        }
        self.quick_add = None;
        fields.request_focus(CANVAS);
    }
}

/// A port as shown, and its place among its side's.
fn find_port<'a>(nodes: &'a [NodeView], port: &PortRef, side: PortSide) -> Option<(usize, &'a view::PortView)> {
    let node = nodes.iter().find(|node| node.id == port.node)?;
    node.ports(side).iter().enumerate().find(|(_, candidate)| candidate.id == port.port)
}

/// The key that makes a left-drag over the canvas pan, as a label for help text: "⌘" or "Alt".
pub fn pan_modifier_label() -> &'static str {
    if is_apple_platform() { "⌘" } else { "Alt" }
}
