// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The node graph editor: nodes with live thumbnails, wires between ports, pan and zoom, marquee selection, quick-add
//! and shortcuts, drawn with egui's painter.

use super::quick_add::{
    QuickAdd,
    QuickAddResult,
};
use super::session::EditorSession;
use super::style::{
    self,
    port_color,
};
use super::{
    EditorHost,
    image_mime,
};
use egui::epaint::{
    CubicBezierShape,
    Shadow,
};
use egui::{
    Align2,
    Color32,
    CornerRadius,
    CursorIcon,
    Event,
    Id,
    Key,
    Modifiers,
    PointerButton,
    Pos2,
    Rect,
    Response,
    Sense,
    Shape,
    Stroke,
    StrokeKind,
    Ui,
    Vec2,
    pos2,
    vec2,
};
use indexmap::IndexMap;
use joy_node_graph::{
    GraphNode,
    GraphPosition,
    ParamValues,
    PortRef,
    PortSpec,
};
use joy_ui::theme::{
    active_palette,
    colors,
};

/// Zoom limits.
const ZOOM_MIN: f32 = 0.2;
const ZOOM_MAX: f32 = 2.0;
/// Space kept around the graph when framing it.
const FRAME_MARGIN: f32 = 48.0;
/// Pointer travel (screen points) before a marquee counts.
const DRAG_THRESHOLD: f32 = 3.0;

// A node's parts, in graph units from its top-left corner.
const NODE_WIDTH: f32 = 148.0;
const HEADER: f32 = 24.0;
const STRIPE: f32 = 3.0;
const THUMBNAIL: f32 = 146.0;
const PORTS_TOP: f32 = HEADER + THUMBNAIL + 4.0;
const PORT_ROW: f32 = 18.0;
const PORTS_BOTTOM: f32 = 5.0;
const PORT_RADIUS: f32 = 5.5;
const PIN_RADIUS: f32 = 7.0;
const ERROR_FONT: f32 = 10.0;
const ERROR_WIDTH: f32 = NODE_WIDTH - 16.0;

/// The drag payload for adding a node by dragging it onto the canvas: a node type id. [`super::LibraryPanel`] rows
/// carry it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryDrag(pub String);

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

/// What a frame should fit next time the canvas draws.
#[derive(Clone, Copy, Debug, PartialEq)]
enum FrameRequest {
    All,
    Selection,
}

/// An interaction in progress.
#[derive(Clone, Debug)]
enum Gesture {
    Pan,
    Marquee { start: Pos2, additive: bool },
    Move { origins: IndexMap<String, GraphPosition> },
    Connect { fixed: PortRef, fixed_side: PortSide, detached: bool },
}

/// What the pointer is over.
#[derive(Clone, Debug, PartialEq)]
enum Hit {
    Background,
    Node(String),
    Pin(String),
    Port(PortRef, PortSide),
}

/// One port as drawn.
struct PortView {
    id: String,
    title: String,
    port_type: String,
    optional: bool,
    color: Color32,
}

/// One node as drawn this frame, in graph units.
struct NodeView {
    id: String,
    position: GraphPosition,
    size: Vec2,
    title: String,
    category_color: Color32,
    inputs: Vec<PortView>,
    outputs: Vec<PortView>,
    error: Option<String>,
    thumbnail: Option<egui::TextureId>,
    milliseconds: Option<f64>,
}

/// The graph editor's view state between frames: pan, zoom, the gesture in progress and the quick-add menu. Draw it
/// with [`GraphCanvas::ui`].
///
/// Input: drag a node to move the selection; drag the background for a marquee (Shift adds); right- or middle-drag,
/// Space-drag, or ⌘-drag on macOS and Alt-drag on Windows and Linux (anywhere, even over a node), to pan; scroll to pan
/// and Ctrl/⌘-scroll or pinch to zoom (or every wheel zooms, with [`GraphCanvas::wheel_zooms`]); right-click,
/// double-click the background or press Tab for quick-add; double-click a node or press P to pin it; drag between ports
/// to wire, off an input to unwire, from an output onto empty canvas to add a node already wired; Delete, Ctrl/⌘-C, -V,
/// -D, -A, F to frame and Escape to deselect.
pub struct GraphCanvas {
    /// Screen offset of the graph's origin from the canvas's top-left.
    pan: Vec2,
    zoom: f32,
    /// The canvas on screen, last frame.
    rect: Rect,
    gesture: Option<Gesture>,
    quick_add: Option<QuickAdd>,
    frame: Option<FrameRequest>,
    seen_generation: Option<u64>,
    /// The pointer's last position over the canvas, on screen.
    pointer: Option<Pos2>,
    /// Each node's frame on screen, last frame.
    node_rects: IndexMap<String, Rect>,
    /// Every wheel zooms about the pointer instead of scrolling panning and
    /// Ctrl/⌘-scrolling zooming. Off by default.
    pub wheel_zooms: bool,
}

impl Default for GraphCanvas {
    fn default() -> Self {
        Self::new()
    }
}

impl GraphCanvas {
    /// A canvas that frames the whole graph when it first draws.
    pub fn new() -> Self {
        GraphCanvas {
            pan: Vec2::ZERO,
            zoom: 1.0,
            rect: Rect::NOTHING,
            gesture: None,
            quick_add: None,
            frame: None,
            seen_generation: None,
            pointer: None,
            node_rects: IndexMap::new(),
            wheel_zooms: false,
        }
    }

    /// The current magnification; 1 draws graph units as points.
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// The graph point at the middle of the canvas, where the library adds nodes.
    pub fn center(&self) -> GraphPosition {
        if self.rect.is_positive() { self.to_graph(self.rect.center()) } else { GraphPosition::default() }
    }

    /// Fits every node in view (never zooming in past 100%) when the canvas next draws. Happens by itself when the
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

    /// Opens quick-add at a point on screen (inside the canvas).
    pub fn open_quick_add(&mut self, at: Pos2) {
        self.quick_add = Some(QuickAdd::new(at, self.to_graph(at), None));
    }

    /// Whether the quick-add menu is open.
    pub fn is_quick_add_open(&self) -> bool {
        self.quick_add.is_some()
    }

    /// A node's frame on screen as last drawn (for tests and overlays).
    pub fn node_screen_rect(&self, node: &str) -> Option<Rect> {
        self.node_rects.get(node).copied()
    }

    /// A port's center on screen, from the node's current position.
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
        Some(self.to_screen(node.position) + port_offset(index, side) * self.zoom)
    }

    /// Draws the canvas filling the available space and handles its input.
    pub fn ui<S: Clone + PartialEq, T>(
        &mut self,
        ui: &mut Ui,
        session: &mut EditorSession<S, T>,
        host: &mut impl EditorHost<S>,
    ) -> Response {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        self.rect = rect;
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, "Graph"));
        if self.seen_generation != Some(session.generation()) {
            self.seen_generation = Some(session.generation());
            self.frame = Some(FrameRequest::All);
            self.gesture = None;
            self.quick_add = None;
        }
        if let Some(pointer) = ui.input(|i| i.pointer.hover_pos()).filter(|at| rect.contains(*at)) {
            self.pointer = Some(pointer);
        }

        let views = node_views(ui, session, host);
        if let Some(request) = self.frame
            && rect.is_positive()
        {
            self.frame = None;
            let selected: Vec<&NodeView> = views.iter().filter(|view| session.is_selected(&view.id)).collect();
            if request == FrameRequest::Selection && !selected.is_empty() {
                self.fit(&selected);
            } else {
                self.fit(&views.iter().collect::<Vec<_>>());
            }
        }

        if response.is_pointer_button_down_on() {
            response.request_focus();
        }
        if response.has_focus() {
            // Tab and Escape are the canvas's shortcuts, not focus moves.
            let filter = egui::EventFilter {
                tab: true,
                escape: true,
                ..Default::default()
            };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, filter));
        }

        self.scroll_and_zoom(ui, &response);
        self.pointer_input(ui, &response, session, &views);
        self.drops(ui, &response, session, host);
        self.keyboard(ui, &response, session);

        // Edits move nodes and change statuses: lay out again to draw.
        let views = node_views(ui, session, host);
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, colors::canvas());
        self.paint_grid(&painter);
        let hover = self.connect_hover(ui, session, &views);
        self.paint_wires(&painter, ui, session, &views);
        self.node_rects.clear();
        for view in &views {
            self.paint_node(ui, &painter, session, view, hover.as_ref());
        }
        self.paint_overlays(ui, &painter, session);
        self.tooltips(&response, &views, host.preview_name());

        if let Some(menu) = &mut self.quick_add {
            match menu.show(ui, rect, session) {
                QuickAddResult::Open => {}
                QuickAddResult::Close => {
                    self.quick_add = None;
                    response.request_focus();
                }
                QuickAddResult::Add(node_type) => {
                    let menu = self.quick_add.take().expect("open");
                    let from = menu.connect_from.as_ref().map(|(port, _)| port);
                    session.add_node(&node_type, menu.position, &ParamValues::new(), from);
                    response.request_focus();
                }
            }
        }
        response
    }

    // View transform: screen = canvas origin + pan + graph × zoom.

    fn to_screen(&self, at: GraphPosition) -> Pos2 {
        self.rect.min + self.pan + vec2(at.x as f32, at.y as f32) * self.zoom
    }

    fn to_graph(&self, at: Pos2) -> GraphPosition {
        let local = (at - self.rect.min - self.pan) / self.zoom;
        GraphPosition::new(f64::from(local.x), f64::from(local.y))
    }

    fn view_rect(&self, view: &NodeView) -> Rect {
        Rect::from_min_size(self.to_screen(view.position), view.size * self.zoom)
    }

    fn zoom_at(&mut self, at: Pos2, factor: f32) {
        let before = self.to_graph(at);
        self.zoom = (self.zoom * factor).clamp(ZOOM_MIN, ZOOM_MAX);
        self.pan = at - self.rect.min - vec2(before.x as f32, before.y as f32) * self.zoom;
    }

    fn fit(&mut self, views: &[&NodeView]) {
        if views.is_empty() || !self.rect.is_positive() {
            return;
        }
        let (mut left, mut top, mut right, mut bottom) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for view in views {
            left = left.min(view.position.x as f32);
            top = top.min(view.position.y as f32);
            right = right.max(view.position.x as f32 + view.size.x);
            bottom = bottom.max(view.position.y as f32 + view.size.y);
        }
        let size = self.rect.size();
        let zoom = 1.0_f32
            .min((size.x - FRAME_MARGIN * 2.0) / (right - left))
            .min((size.y - FRAME_MARGIN * 2.0) / (bottom - top));
        self.zoom = zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        self.pan = vec2(
            (size.x - (right - left) * self.zoom) / 2.0 - left * self.zoom,
            (size.y - (bottom - top) * self.zoom) / 2.0 - top * self.zoom,
        );
    }

    // Input.

    fn scroll_and_zoom(&mut self, ui: &Ui, response: &Response) {
        if !response.contains_pointer() || self.quick_add.is_some() {
            return;
        }
        let (zoom, scroll, hover) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.pointer.hover_pos()));
        let at = hover.unwrap_or(self.rect.center());
        if zoom != 1.0 {
            self.zoom_at(at, zoom);
        }
        if scroll != Vec2::ZERO {
            if self.wheel_zooms {
                self.zoom_at(at, (scroll.y * 0.0015).exp());
            } else {
                self.pan += scroll;
            }
            ui.ctx().input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
        }
    }

    fn pointer_input<S: Clone + PartialEq, T>(
        &mut self,
        ui: &Ui,
        response: &Response,
        session: &mut EditorSession<S, T>,
        views: &[NodeView],
    ) {
        let (modifiers, space, press_origin, current) =
            ui.input(|i| (i.modifiers, i.key_down(Key::Space), i.pointer.press_origin(), i.pointer.interact_pos()));
        let additive = modifiers.shift || modifiers.command;
        // Held keys that make a plain left-drag pan.
        let pan_held = space || pan_modifier(ui.ctx().os(), modifiers);

        // Gestures start where the press landed.
        if response.drag_started() {
            self.quick_add = None;
            let start = press_origin.or(current).unwrap_or(self.rect.center());
            let pan_button = response.drag_started_by(PointerButton::Secondary)
                || response.drag_started_by(PointerButton::Middle)
                || (pan_held && response.drag_started_by(PointerButton::Primary));
            self.gesture = if pan_button {
                Some(Gesture::Pan)
            } else if response.drag_started_by(PointerButton::Primary) {
                self.begin_drag(session, views, start, modifiers.shift, additive)
            } else {
                None
            };
        }

        if response.dragged() {
            let delta = ui.input(|i| i.pointer.delta());
            match &self.gesture {
                Some(Gesture::Pan) => self.pan += delta,
                Some(Gesture::Move {
                    origins,
                }) => {
                    if let (Some(start), Some(current)) = (press_origin, current) {
                        let moved = (current - start) / self.zoom;
                        let delta = GraphPosition::new(f64::from(moved.x), f64::from(moved.y));
                        let origins = origins.clone();
                        session.move_nodes(&origins, delta);
                    }
                }
                _ => {}
            }
        }

        if response.drag_stopped() {
            let gesture = self.gesture.take();
            let at = current.or(self.pointer).unwrap_or(self.rect.center());
            match gesture {
                Some(Gesture::Move {
                    ..
                }) => session.end_gesture(),
                Some(Gesture::Marquee {
                    start,
                    additive,
                }) => self.finish_marquee(session, views, start, at, additive),
                Some(Gesture::Connect {
                    fixed,
                    fixed_side,
                    detached,
                }) => {
                    self.finish_connect(session, views, fixed, fixed_side, detached, at);
                }
                Some(Gesture::Pan) | None => {}
            }
        }

        // Clicks without a drag.
        if response.clicked() {
            self.quick_add = None;
            match self.hit(views, current.unwrap_or_default()) {
                Hit::Pin(id) => session.toggle_pin(Some(&id)),
                Hit::Node(id) => session.select([id], additive),
                Hit::Background if !modifiers.shift => session.select(Vec::<String>::new(), false),
                _ => {}
            }
        }
        if response.secondary_clicked()
            && let Some(at) = current
        {
            self.open_quick_add(at);
        }
        if response.double_clicked() {
            match self.hit(views, current.unwrap_or_default()) {
                Hit::Node(id) | Hit::Pin(id) => session.toggle_pin(Some(&id)),
                Hit::Background => {
                    if let Some(at) = current {
                        self.open_quick_add(at);
                    }
                }
                Hit::Port(..) => {}
            }
        }

        // Cursor.
        if let Some(gesture) = &self.gesture {
            let icon = match gesture {
                Gesture::Pan
                | Gesture::Move {
                    ..
                } => CursorIcon::Grabbing,
                Gesture::Connect {
                    ..
                }
                | Gesture::Marquee {
                    ..
                } => CursorIcon::Crosshair,
            };
            ui.ctx().set_cursor_icon(icon);
        } else if response.hovered() && pan_held {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        } else if response.hovered()
            && let Some(at) = self.pointer
        {
            match self.hit(views, at) {
                Hit::Port(..) => ui.ctx().set_cursor_icon(CursorIcon::Crosshair),
                Hit::Pin(_) => ui.ctx().set_cursor_icon(CursorIcon::PointingHand),
                Hit::Node(_) => ui.ctx().set_cursor_icon(CursorIcon::Grab),
                Hit::Background => {}
            }
        }
    }

    fn begin_drag<S: Clone + PartialEq, T>(
        &mut self,
        session: &mut EditorSession<S, T>,
        views: &[NodeView],
        start: Pos2,
        shift: bool,
        additive: bool,
    ) -> Option<Gesture> {
        match self.hit(views, start) {
            Hit::Port(port, side) => {
                // Dragging out of a connected input picks up its wire from the source.
                if side == PortSide::Input
                    && let Some(edge) = session.graph().input_edge(&port.node, &port.port).cloned()
                {
                    session.disconnect(&port.node, &port.port);
                    return Some(Gesture::Connect {
                        fixed: edge.from,
                        fixed_side: PortSide::Output,
                        detached: true,
                    });
                }
                Some(Gesture::Connect {
                    fixed: port,
                    fixed_side: side,
                    detached: false,
                })
            }
            Hit::Node(id) | Hit::Pin(id) => {
                if additive {
                    session.select([id], true);
                } else if !session.is_selected(&id) {
                    session.select([id], false);
                }
                let origins = session
                    .graph()
                    .nodes
                    .iter()
                    .filter(|node| session.is_selected(&node.id))
                    .map(|node| (node.id.clone(), node.position))
                    .collect();
                Some(Gesture::Move {
                    origins,
                })
            }
            Hit::Background => {
                if !shift {
                    session.select(Vec::<String>::new(), false);
                }
                Some(Gesture::Marquee {
                    start,
                    additive: shift,
                })
            }
        }
    }

    fn finish_marquee<S: Clone + PartialEq, T>(
        &mut self,
        session: &mut EditorSession<S, T>,
        views: &[NodeView],
        start: Pos2,
        end: Pos2,
        additive: bool,
    ) {
        if start.distance(end) < DRAG_THRESHOLD {
            return;
        }
        let marquee = Rect::from_two_pos(start, end);
        let hits: Vec<String> =
            views.iter().filter(|view| self.view_rect(view).intersects(marquee)).map(|view| view.id.clone()).collect();
        if additive {
            let mut next: Vec<String> = session.selection().iter().cloned().collect();
            next.extend(hits.into_iter().filter(|id| !session.is_selected(id)));
            session.select(next, false);
        } else {
            session.select(hits, false);
        }
    }

    /// The port a dragged wire would connect to, and whether it may.
    fn connect_hover<S: Clone + PartialEq, T>(
        &self,
        ui: &Ui,
        session: &EditorSession<S, T>,
        views: &[NodeView],
    ) -> Option<(PortRef, PortSide, bool)> {
        let Some(Gesture::Connect {
            fixed,
            fixed_side,
            ..
        }) = &self.gesture
        else {
            return None;
        };
        let at = ui.input(|i| i.pointer.interact_pos())?;
        let Hit::Port(port, side) = self.hit(views, at) else { return None };
        if side == *fixed_side {
            return None;
        }
        let (from, to) = if *fixed_side == PortSide::Output { (fixed, &port) } else { (&port, fixed) };
        let valid = session.graph().check_connection(session.registry(), from, to).is_ok();
        Some((port, side, valid))
    }

    fn finish_connect<S: Clone + PartialEq, T>(
        &mut self,
        session: &mut EditorSession<S, T>,
        views: &[NodeView],
        fixed: PortRef,
        fixed_side: PortSide,
        detached: bool,
        at: Pos2,
    ) {
        match self.hit(views, at) {
            Hit::Port(port, side) if side == fixed_side.other() => {
                let (from, to) = if fixed_side == PortSide::Output { (fixed, port) } else { (port, fixed) };
                let _ = session.connect(from, to);
            }
            // Dropped on empty canvas from an output: offer nodes that can take it.
            Hit::Background if fixed_side == PortSide::Output && !detached => {
                let source_type = port_type(session, &fixed, PortSide::Output);
                if let Some(source_type) = source_type {
                    self.quick_add = Some(QuickAdd::new(at, self.to_graph(at), Some((fixed, source_type))));
                }
            }
            _ => {}
        }
    }

    /// Library rows and image files dropped on the canvas.
    fn drops<S: Clone + PartialEq, T>(
        &mut self,
        ui: &Ui,
        response: &Response,
        session: &mut EditorSession<S, T>,
        host: &mut impl EditorHost<S>,
    ) {
        if let Some(payload) = response.dnd_release_payload::<LibraryDrag>() {
            let at = self.pointer.unwrap_or(self.rect.center());
            let point = self.to_graph(at);
            let position = GraphPosition::new(point.x - 70.0, point.y - 20.0);
            session.add_node(&payload.0, position, &ParamValues::new(), None);
        }

        // Images dropped anywhere on the window.
        if let Some(image) = host.image_node() {
            let files = ui.input(|i| i.raw.dropped_files.clone());
            let center = self.center();
            let position = GraphPosition::new(center.x - 70.0, center.y - 90.0);
            for file in files {
                let path = file.path();
                let name = path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
                let Some(mime) = image_mime(path) else { continue };
                if let Some(bytes) = dropped_file_bytes(&file) {
                    session.import_image(&image.node_type, &image.param, &name, mime, &bytes, position);
                }
            }
        }
    }

    fn keyboard<S: Clone + PartialEq, T>(&mut self, ui: &Ui, response: &Response, session: &mut EditorSession<S, T>) {
        let active = response.has_focus() || response.contains_pointer();
        if !active || self.quick_add.is_some() || ui.ctx().text_edit_focused() {
            return;
        }
        let at = self.pointer.unwrap_or(self.rect.center());
        let command = |i: &mut egui::InputState, key| i.consume_key(Modifiers::COMMAND, key);
        let plain = |i: &mut egui::InputState, key| i.consume_key(Modifiers::NONE, key);
        let (delete, duplicate, copy, paste, select_all, frame, pin, quick_add, escape, paste_text) =
            ui.input_mut(|i| {
                // Copy and paste arrive as events from the platform (and as keys in tests).
                let mut copy = false;
                let mut paste_text = None;
                i.events.retain(|event| match event {
                    Event::Copy => {
                        copy = true;
                        false
                    }
                    Event::Paste(text) => {
                        paste_text = Some(text.clone());
                        false
                    }
                    _ => true,
                });
                (
                    plain(i, Key::Delete) || plain(i, Key::Backspace),
                    command(i, Key::D),
                    copy || command(i, Key::C),
                    command(i, Key::V),
                    command(i, Key::A),
                    plain(i, Key::F),
                    plain(i, Key::P),
                    plain(i, Key::Tab),
                    plain(i, Key::Escape),
                    paste_text,
                )
            });
        if delete {
            session.delete_selection();
        }
        if duplicate {
            session.duplicate_selection();
        }
        if copy && let Some(text) = session.copy_selection() {
            ui.ctx().copy_text(text);
        }
        let point = self.to_graph(at);
        if let Some(text) = paste_text {
            if !session.paste_text(&text, point) {
                session.paste(point);
            }
        } else if paste {
            session.paste(point);
        }
        if select_all {
            session.select_all();
        }
        if frame {
            self.frame_selection();
        }
        if pin {
            let first = session.selection().first().cloned();
            session.toggle_pin(first.as_deref());
        }
        if quick_add {
            self.open_quick_add(at);
        }
        if escape {
            session.select(Vec::<String>::new(), false);
        }
    }

    /// The port, pin, node or background under `at` (screen). Later nodes draw on top, so they're tested first.
    fn hit(&self, views: &[NodeView], at: Pos2) -> Hit {
        let reach = (PORT_RADIUS + 3.0) * self.zoom.max(0.7);
        for view in views.iter().rev() {
            let origin = self.to_screen(view.position);
            for (ports, side) in [(&view.inputs, PortSide::Input), (&view.outputs, PortSide::Output)] {
                for (index, port) in ports.iter().enumerate() {
                    if (origin + port_offset(index, side) * self.zoom).distance(at) <= reach {
                        return Hit::Port(PortRef::new(&view.id, &port.id), side);
                    }
                }
            }
        }
        for view in views.iter().rev() {
            let origin = self.to_screen(view.position);
            if (origin + pin_offset() * self.zoom).distance(at) <= (PIN_RADIUS + 2.0) * self.zoom {
                return Hit::Pin(view.id.clone());
            }
            if self.view_rect(view).contains(at) {
                return Hit::Node(view.id.clone());
            }
        }
        Hit::Background
    }

    // Drawing.

    fn paint_grid(&self, painter: &egui::Painter) {
        let rect = self.rect;
        // Faint lines every four dots.
        let line = 96.0 * self.zoom;
        if line >= 12.0 {
            let color = style::tint(if active_palette().dark { 0.025 } else { 0.05 });
            let mut y = rect.top() + (self.pan.y).rem_euclid(line);
            while y < rect.bottom() {
                painter.hline(rect.x_range(), y, Stroke::new(1.0, color));
                y += line;
            }
        }
        let mut step = 24.0 * self.zoom;
        while step < 8.0 {
            step *= 2.0;
        }
        let color = style::tint(if active_palette().dark { 0.07 } else { 0.12 });
        let mut x = rect.left() + self.pan.x.rem_euclid(step);
        while x < rect.right() {
            let mut y = rect.top() + self.pan.y.rem_euclid(step);
            while y < rect.bottom() {
                painter.circle_filled(pos2(x, y), 1.0, color);
                y += step;
            }
            x += step;
        }
    }

    fn paint_wires<S: Clone + PartialEq, T>(
        &self,
        painter: &egui::Painter,
        ui: &Ui,
        session: &EditorSession<S, T>,
        views: &[NodeView],
    ) {
        let view = |id: &str| views.iter().find(|view| view.id == id);
        let width = (2.2 * self.zoom).max(1.0);
        for edge in &session.graph().edges {
            let (Some(from), Some(to)) = (view(&edge.from.node), view(&edge.to.node)) else { continue };
            let (Some(out), Some(input)) = (
                from.outputs.iter().position(|port| port.id == edge.from.port),
                to.inputs.iter().position(|port| port.id == edge.to.port),
            ) else {
                continue;
            };
            let a = self.to_screen(from.position) + port_offset(out, PortSide::Output) * self.zoom;
            let b = self.to_screen(to.position) + port_offset(input, PortSide::Input) * self.zoom;
            let color = style::with_opacity(from.outputs[out].color, 0.85);
            painter.add(wire(a, b, self.zoom, Stroke::new(width, color)));
        }

        // The wire being dragged: dashed, snapping to a valid port.
        if let Some(Gesture::Connect {
            fixed,
            fixed_side,
            ..
        }) = &self.gesture
            && let Some(anchor_view) = view(&fixed.node)
        {
            let ports = if *fixed_side == PortSide::Output { &anchor_view.outputs } else { &anchor_view.inputs };
            let Some(index) = ports.iter().position(|port| port.id == fixed.port) else { return };
            let anchor = self.to_screen(anchor_view.position) + port_offset(index, *fixed_side) * self.zoom;
            let mut end = ui.input(|i| i.pointer.interact_pos()).unwrap_or(anchor);
            if let Some((port, side, true)) = self.connect_hover(ui, session, views)
                && let Some(target) = view(&port.node)
            {
                let ports = if side == PortSide::Output { &target.outputs } else { &target.inputs };
                if let Some(index) = ports.iter().position(|candidate| candidate.id == port.port) {
                    end = self.to_screen(target.position) + port_offset(index, side) * self.zoom;
                }
            }
            let (a, b) = if *fixed_side == PortSide::Output { (anchor, end) } else { (end, anchor) };
            let curve = wire(a, b, self.zoom, Stroke::NONE);
            if let Shape::CubicBezier(curve) = curve {
                let samples: Vec<Pos2> = (0..=48).map(|i| curve.sample(i as f32 / 48.0)).collect();
                let stroke = Stroke::new(width, ports[index].color);
                painter.extend(Shape::dashed_line(&samples, stroke, 6.0 * self.zoom, 4.0 * self.zoom));
            }
        }
    }

    fn paint_node<S: Clone + PartialEq, T>(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        session: &EditorSession<S, T>,
        view: &NodeView,
        hover: Option<&(PortRef, PortSide, bool)>,
    ) {
        let z = self.zoom;
        let rect = self.view_rect(view);
        self.node_rects.insert(view.id.clone(), rect);
        if !painter.clip_rect().intersects(rect.expand(24.0)) {
            return;
        }
        let at = |x: f32, y: f32| rect.min + vec2(x, y) * z;
        let selected = session.is_selected(&view.id);
        let pinned = session.pinned() == Some(view.id.as_str());
        let previewing = session.preview_node() == Some(view.id.as_str());

        // Shadow, body, header and its category stripe.
        let shadow = Shadow {
            offset: [0, (4.0 * z) as i8],
            blur: (14.0 * z) as u8,
            spread: 0,
            color: style::shadow(),
        };
        painter.add(shadow.as_shape(rect, CornerRadius::ZERO));
        painter.rect_filled(rect, 0.0, colors::panel());
        let header = Rect::from_min_size(rect.min, vec2(rect.width(), HEADER * z));
        painter.rect_filled(header, 0.0, colors::surface());
        painter.rect_filled(Rect::from_min_size(rect.min, vec2(rect.width(), STRIPE * z)), 0.0, view.category_color);

        // Title, error badge and pin.
        let right = if view.error.is_some() { 40.0 } else { 24.0 };
        let title = painter.layout_no_wrap(view.title.clone(), style::strong(11.0 * z), colors::text());
        let title_pos = at(8.0, (HEADER + STRIPE) / 2.0) - vec2(0.0, title.size().y / 2.0);
        let clip = Rect::from_min_max(title_pos, at(NODE_WIDTH - right, HEADER)).intersect(painter.clip_rect());
        painter.with_clip_rect(clip).galley(title_pos, title, colors::text());
        if view.error.is_some() {
            paint_warning(painter, at(NODE_WIDTH - 31.0, (HEADER + STRIPE) / 2.0), z);
        }
        let pin = rect.min + pin_offset() * z;
        let pin_fill = if pinned {
            colors::accent()
        } else if previewing {
            colors::muted()
        } else {
            Color32::TRANSPARENT
        };
        painter.circle(
            pin,
            PIN_RADIUS * z,
            pin_fill,
            Stroke::new(z.max(0.5), if pinned { colors::accent() } else { colors::border() }),
        );

        // Thumbnail: the host's image, or the empty well.
        let thumb = Rect::from_min_size(at(1.0, HEADER), Vec2::splat(THUMBNAIL * z));
        painter.rect_filled(thumb, 0.0, colors::field());
        if view.error.is_none()
            && let Some(texture) = view.thumbnail
        {
            let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            painter.image(texture, thumb, uv, Color32::WHITE);
        }
        if let Some(milliseconds) = view.milliseconds
            && view.error.is_none()
            && z >= 0.6
        {
            let text = format!("{} ms", milliseconds.round());
            let galley = painter.layout_no_wrap(text, style::strong(9.0 * z), colors::text());
            let badge = Rect::from_min_size(
                thumb.right_bottom() - galley.size() - vec2(8.0, 6.0) * z,
                galley.size() + vec2(6.0, 2.0) * z,
            );
            painter.rect_filled(
                badge,
                CornerRadius::same((2.0 * z) as u8),
                style::with_opacity(colors::header(), 0.75),
            );
            painter.galley(badge.min + vec2(3.0, 1.0) * z, galley, colors::text());
        }

        // Ports: inputs on the left, outputs on the right.
        let label_font = style::body(9.5 * z);
        for (ports, side) in [(&view.inputs, PortSide::Input), (&view.outputs, PortSide::Output)] {
            for (index, port) in ports.iter().enumerate() {
                let center = rect.min + port_offset(index, side) * z;
                let target = hover.filter(|(hovered, hovered_side, _)| {
                    hovered.node == view.id && hovered.port == port.id && *hovered_side == side
                });
                let connected = match side {
                    PortSide::Input => session.graph().input_edge(&view.id, &port.id).is_some(),
                    PortSide::Output => {
                        session.graph().edges.iter().any(|edge| edge.from.node == view.id && edge.from.port == port.id)
                    }
                };
                let (radius, fill, ring) = match target {
                    Some((_, _, true)) => (PORT_RADIUS * 1.25, port.color, port.color),
                    Some((_, _, false)) => (PORT_RADIUS, colors::canvas(), colors::danger()),
                    None if connected => (PORT_RADIUS, style::with_opacity(port.color, 0.55), port.color),
                    None => (PORT_RADIUS, colors::canvas(), port.color),
                };
                painter.circle(center, radius * z, fill, Stroke::new(2.0 * z, ring));
                let color = if port.optional { style::with_opacity(colors::muted(), 0.7) } else { colors::muted() };
                let (anchor, x) = match side {
                    PortSide::Input => (Align2::LEFT_CENTER, 10.0),
                    PortSide::Output => (Align2::RIGHT_CENTER, NODE_WIDTH - 10.0),
                };
                painter.text(pos2(rect.min.x + x * z, center.y), anchor, &port.title, label_font.clone(), color);
            }
        }

        // The error, under the ports.
        if let Some(error) = &view.error {
            let rows = view.inputs.len().max(view.outputs.len()) as f32;
            let top = PORTS_TOP + rows * PORT_ROW + PORTS_BOTTOM;
            let galley = painter.layout(error.clone(), style::body(ERROR_FONT * z), colors::danger(), ERROR_WIDTH * z);
            painter.galley(at(8.0, top), galley, colors::danger());
        }

        // Border on top: cream when selected, red on error.
        let border = if selected {
            Stroke::new(2.0, colors::text())
        } else if view.error.is_some() {
            Stroke::new(1.0, colors::danger())
        } else {
            Stroke::new(1.0, colors::border())
        };
        painter.rect_stroke(rect, 0.0, border, StrokeKind::Outside);
        if selected && view.error.is_some() {
            painter.rect_stroke(rect, 0.0, Stroke::new(1.0, colors::danger()), StrokeKind::Inside);
        }

        // Findable by name in accessibility and tests ("Noise node").
        let id = ui.id().with(("graph-node", view.id.as_str()));
        let response = ui.interact(rect.intersect(painter.clip_rect()), id, Sense::empty());
        let name = format!("{} node", view.title);
        response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Other, true, selected, &name));
    }

    fn paint_overlays<S: Clone + PartialEq, T>(&self, ui: &Ui, painter: &egui::Painter, session: &EditorSession<S, T>) {
        if let Some(Gesture::Marquee {
            start,
            ..
        }) = &self.gesture
            && let Some(end) = ui.input(|i| i.pointer.interact_pos())
            && start.distance(end) >= DRAG_THRESHOLD
        {
            let marquee = Rect::from_two_pos(*start, end);
            painter.rect_filled(marquee, 0.0, style::with_opacity(colors::accent(), 0.08));
            painter.rect_stroke(marquee, 0.0, Stroke::new(1.0, colors::accent()), StrokeKind::Inside);
        }
        if session.graph().nodes.len() <= 1 && self.gesture.is_none() {
            painter.text(
                pos2(self.rect.center().x, self.rect.bottom() - 18.0),
                Align2::CENTER_CENTER,
                "Right-click or double-click to add a node · drag from a port to connect",
                style::body(10.5),
                style::faint(),
            );
        }
        // A node type dragged from the library: its name under the pointer.
        if let Some(payload) = egui::DragAndDrop::payload::<LibraryDrag>(ui.ctx())
            && let Some(at) = ui.input(|i| i.pointer.hover_pos())
        {
            let title = session.registry().get(&payload.0).map_or(payload.0.as_str(), |definition| &definition.title);
            let layer = egui::LayerId::new(egui::Order::Tooltip, Id::new("graph-library-drag"));
            let painter = ui.ctx().layer_painter(layer);
            let galley = painter.layout_no_wrap(title.to_owned(), style::strong(11.0), colors::on_accent());
            let tag = Rect::from_min_size(at + vec2(12.0, 8.0), galley.size() + vec2(12.0, 6.0));
            painter.rect_filled(tag, 0.0, colors::accent());
            painter.galley(tag.min + vec2(6.0, 3.0), galley, colors::on_accent());
        }
    }

    fn tooltips(&self, response: &Response, views: &[NodeView], preview_name: &str) {
        if self.gesture.is_some() || self.quick_add.is_some() {
            return;
        }
        let Some(at) = response.hover_pos() else { return };
        let text = match self.hit(views, at) {
            Hit::Port(port, side) => views.iter().find(|view| view.id == port.node).and_then(|view| {
                let ports = if side == PortSide::Output { &view.outputs } else { &view.inputs };
                let spec = ports.iter().find(|candidate| candidate.id == port.port)?;
                let optional = if spec.optional && side == PortSide::Input { ", optional" } else { "" };
                Some(format!("{} ({}{optional})", spec.title, spec.port_type))
            }),
            Hit::Pin(_) => Some(format!("Pin to the {preview_name} (P)")),
            Hit::Node(id) => {
                views.iter().find(|view| view.id == id).and_then(|view| match (&view.error, view.milliseconds) {
                    (Some(error), _) => Some(error.clone()),
                    (None, Some(milliseconds)) => Some(format!("{} ms", milliseconds.round())),
                    _ => None,
                })
            }
            Hit::Background => None,
        };
        if let Some(text) = text {
            response.clone().on_hover_text_at_pointer(text);
        }
    }
}

/// Every node's look and size this frame, in graph units.
fn node_views<S: Clone + PartialEq, T>(
    ui: &Ui,
    session: &EditorSession<S, T>,
    host: &impl EditorHost<S>,
) -> Vec<NodeView> {
    let registry = session.registry();
    session
        .graph()
        .nodes
        .iter()
        .map(|node| {
            let definition = registry.get(&node.node_type);
            let ports = |specs: &[PortSpec]| -> Vec<PortView> {
                specs
                    .iter()
                    .map(|spec| PortView {
                        id: spec.id.clone(),
                        title: spec.title.clone(),
                        port_type: spec.port_type.clone(),
                        optional: spec.optional,
                        color: port_color(registry, &spec.port_type),
                    })
                    .collect()
            };
            let inputs = definition.map(|definition| ports(&definition.inputs)).unwrap_or_default();
            // The output node's pass-through outputs are for the runtime, not for wiring.
            let outputs = match definition {
                Some(definition) if node.node_type != session.output_type() => ports(&definition.outputs),
                _ => Vec::new(),
            };
            let status = host.node_status(&node.id);
            let error = match definition {
                Some(_) => status.and_then(|status| status.error.clone()),
                None => Some(format!("Unknown node type {}", node.node_type)),
            };
            let rows = inputs.len().max(outputs.len()) as f32;
            let mut height = PORTS_TOP + rows * PORT_ROW + PORTS_BOTTOM;
            if let Some(error) = &error {
                let galley = ui.painter().layout(error.clone(), style::body(ERROR_FONT), colors::danger(), ERROR_WIDTH);
                height += galley.size().y + 6.0;
            }
            NodeView {
                id: node.id.clone(),
                position: node.position,
                size: vec2(NODE_WIDTH, height),
                title: display_title(node, definition.map(|definition| definition.title.as_str())),
                category_color: definition
                    .map_or(colors::danger(), |definition| host.category_color(&definition.category)),
                inputs,
                outputs,
                error,
                thumbnail: status.and_then(|status| status.thumbnail),
                milliseconds: status.and_then(|status| status.milliseconds),
            }
        })
        .collect()
}

/// Whether `modifiers` hold the key that turns a left-drag into a pan: ⌘ on macOS, Alt on Windows and Linux. Public so
/// hosts with a canvas of their own (and their help text) can match it.
pub fn pan_modifier(os: egui::os::OperatingSystem, modifiers: Modifiers) -> bool {
    if os == egui::os::OperatingSystem::Mac { modifiers.mac_cmd || modifiers.command } else { modifiers.alt }
}

/// The key [`pan_modifier`] checks, as a label for help text: "⌘" or "Alt".
pub fn pan_modifier_label(os: egui::os::OperatingSystem) -> &'static str {
    if os == egui::os::OperatingSystem::Mac { "⌘" } else { "Alt" }
}

fn display_title(node: &GraphNode, type_title: Option<&str>) -> String {
    node.label.clone().unwrap_or_else(|| type_title.unwrap_or(&node.node_type).to_owned())
}

/// A port's center from its node's top-left corner, in graph units.
fn port_offset(index: usize, side: PortSide) -> Vec2 {
    let x = match side {
        PortSide::Input => 0.0,
        PortSide::Output => NODE_WIDTH,
    };
    vec2(x, PORTS_TOP + PORT_ROW * (index as f32 + 0.5))
}

/// The pin button's center from its node's top-left corner.
fn pin_offset() -> Vec2 {
    vec2(NODE_WIDTH - 14.0, (HEADER + STRIPE) / 2.0)
}

fn port_type<S: Clone + PartialEq, T>(session: &EditorSession<S, T>, port: &PortRef, side: PortSide) -> Option<String> {
    let node = session.graph().node(&port.node)?;
    let definition = session.registry().get(&node.node_type)?;
    let ports = if side == PortSide::Output { &definition.outputs } else { &definition.inputs };
    ports.iter().find(|candidate| candidate.id == port.port).map(|spec| spec.port_type.clone())
}

/// A horizontal S-curve from an output to an input; the bend grows with the horizontal distance (40 graph units at
/// least).
fn wire(a: Pos2, b: Pos2, zoom: f32, stroke: Stroke) -> Shape {
    let bend = (((b.x - a.x).abs() / zoom) * 0.5).max(40.0) * zoom;
    let points = [a, pos2(a.x + bend, a.y), pos2(b.x - bend, b.y), b];
    Shape::CubicBezier(CubicBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, stroke))
}

/// The error badge: a danger triangle with an exclamation mark, centered on `center`.
fn paint_warning(painter: &egui::Painter, center: Pos2, zoom: f32) {
    let corner = |x: f32, y: f32| center + vec2(x, y) * zoom;
    let triangle = vec![corner(0.0, -5.5), corner(6.0, 5.0), corner(-6.0, 5.0)];
    painter.add(Shape::convex_polygon(triangle, colors::danger(), Stroke::NONE));
    let mark = Stroke::new(1.4 * zoom, colors::canvas());
    painter.line_segment([corner(0.0, -2.0), corner(0.0, 1.6)], mark);
    painter.line_segment([corner(0.0, 2.8), corner(0.0, 4.0)], mark);
}

/// What a dropped file holds, or `None` when it can't be read.
#[cfg(not(target_arch = "wasm32"))]
fn dropped_file_bytes(file: &egui::DroppedFileHandle) -> Option<Vec<u8>> {
    file.bytes().ok()
}

/// Browsers read dropped files asynchronously, which the canvas doesn't wait for, so drops add nothing there; an image
/// parameter's file button still works.
#[cfg(target_arch = "wasm32")]
fn dropped_file_bytes(_file: &egui::DroppedFileHandle) -> Option<Vec<u8>> {
    None
}
