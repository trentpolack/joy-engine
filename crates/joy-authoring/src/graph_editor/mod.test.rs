// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Tests for the graph editor: a small editor laid out on a page as tools lay it out, driven headlessly: quick-add,
//! wiring, parameter edits with undo and redo, marquee and delete, and copy and paste.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{
    Event,
    Key,
    Modifiers,
    PointerButton,
    Pos2,
    Rect,
    Vec2,
    pos2,
    vec2,
};
use joy_game_ui::{
    PageButton,
    PageModifiers,
};
use joy_node_graph::{
    CurvePoint,
    Graph,
    GraphFile,
    GraphFormat,
    GraphPosition,
    NodeDefinition,
    NodeRegistry,
    ParamValue,
    ParamValues,
    PortRef,
    PortSpec,
    PortTypeInfo,
    RampStop,
    io,
    param,
};
use serde::Serialize;

use super::*;
use crate::page::{
    self,
    EditorPage,
};

/// The window, with the library and inspector columns beside the canvas.
const WINDOW: Vec2 = vec2(1280.0, 800.0);
const LIBRARY_WIDTH: f32 = 180.0;
const INSPECTOR_WIDTH: f32 = 330.0;

/// How far the clock moves per pass: slow enough that separate clicks never read as a double-click.
const PASS_SECONDS: f64 = 0.25;

/// Time between the events of a double-click.
const DOUBLE_CLICK_SECONDS: f64 = 0.05;

const FORMAT: GraphFormat = GraphFormat {
    name: "toy",
    version: 1,
    migrate: None,
};

/// The toy document's settings: the width of the world, for unit hints.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct ToySettings {
    size: f64,
}

const ALPINE: &[RampStop] = &[
    RampStop::new(0.0, [0.16, 0.2, 0.12]),
    RampStop::new(0.3, [0.29, 0.34, 0.19]),
    RampStop::new(0.55, [0.45, 0.4, 0.33]),
    RampStop::new(0.78, [0.58, 0.56, 0.54]),
    RampStop::new(1.0, [0.93, 0.94, 0.96]),
];
const LAVA: &[RampStop] = &[
    RampStop::new(0.0, [0.05, 0.03, 0.03]),
    RampStop::new(0.55, [0.45, 0.06, 0.02]),
    RampStop::new(1.0, [1.0, 0.86, 0.45]),
];
const PRESETS: &[RampPreset] = &[
    RampPreset {
        name: "Alpine",
        stops: ALPINE,
    },
    RampPreset {
        name: "Lava",
        stops: LAVA,
    },
];

/// A terrain-flavored registry with every kind of parameter.
fn registry() -> NodeRegistry {
    let mut registry = NodeRegistry::new();
    registry.register_port_type(PortTypeInfo::new("height", "Height", 0xED6C39));
    registry.register_port_type(PortTypeInfo::new("mask", "Mask", 0x87DCE3));
    registry.register_port_type(PortTypeInfo::new("color", "Color", 0xC9A7FF));
    registry.register_conversion("height", "mask");
    registry.register_conversion("mask", "height");
    registry.register_conversion("height", "color");
    registry.register_conversion("mask", "color");
    let out = |port_type: &str| PortSpec::new("out", "Out", port_type);
    let definitions = [
        NodeDefinition::new("toy.noise", "Noise", "Generate", ())
            .description("Fractal gradient noise.")
            .keywords(["perlin", "fbm"])
            .outputs([out("height")])
            .params([
                param::option("mode", [("fbm", "Perlin (fBm)"), ("ridged", "Ridged")], "fbm").title("Type"),
                param::float("scale", 0.002, 4.0, 0.35)
                    .unit("extent")
                    .logarithmic()
                    .help("Size of the largest features."),
                param::int("octaves", 1, 14, 8),
                param::float("roughness", 0.0, 1.0, 0.5),
                param::seed(),
            ]),
        NodeDefinition::new("toy.shape", "Shape", "Generate", ())
            .description("One primitive landform.")
            .outputs([out("height")])
            .params([
                param::option("shape", [("cone", "Cone"), ("dome", "Dome"), ("ridge", "Ridge")], "dome"),
                param::vector2("center", -0.5, 1.5, [0.5, 0.5]).step(0.01),
                param::float("radius", 0.01, 2.0, 0.35).unit("extent"),
                param::float("rotation", -180.0, 180.0, 0.0).unit("°").visible_when("shape", ["ridge"]),
            ]),
        NodeDefinition::new("toy.image", "Image", "Generate", ())
            .description("An imported heightmap.")
            .outputs([out("height")])
            .params([param::asset("image", "image/png"), param::bool("flip", false).title("Flip vertically")]),
        NodeDefinition::new("toy.combine", "Combine", "Combine", ())
            .description("Two heights into one.")
            .inputs([PortSpec::new("a", "A", "height"), PortSpec::new("b", "B", "mask").optional()])
            .outputs([out("height")])
            .params([
                param::option("mode", [("add", "Add"), ("max", "Max")], "add"),
                param::float("ratio", 0.0, 1.0, 0.5),
            ]),
        NodeDefinition::new("toy.curve", "Curve", "Adjust", ())
            .description("Reshape the height profile.")
            .inputs([PortSpec::new("in", "In", "height")])
            .outputs([out("height")])
            .params([param::curve(
                "curve",
                [
                    CurvePoint::new(0.0, 0.0),
                    CurvePoint::new(0.35, 0.15),
                    CurvePoint::new(0.7, 0.75),
                    CurvePoint::new(1.0, 1.0),
                ],
            )]),
        NodeDefinition::new("toy.colorize", "Colorize", "Color", ())
            .description("A height through a color ramp.")
            .inputs([PortSpec::new("in", "In", "height")])
            .outputs([out("color")])
            .params([param::ramp("ramp", ALPINE), param::color("tint", [0.42, 0.38, 0.33]), param::string("note", "")]),
        NodeDefinition::new("toy.output", "Terrain Output", "Output", ())
            .description("The finished terrain.")
            .unique()
            .inputs([PortSpec::new("height", "Height", "height"), PortSpec::new("color", "Color", "color").optional()])
            .outputs([PortSpec::new("height", "Height", "height")])
            .params([param::bool("normalize", true).title("Normalize")]),
    ];
    for definition in definitions {
        registry.register(definition).unwrap();
    }
    registry
}

/// Category colors, unit hints, ramp presets, and timings.
#[derive(Default)]
struct ToyHost {
    statuses: HashMap<String, NodeStatus>,
    requests: Vec<FileRequest>,
    failing: Option<String>,
}

impl ToyHost {
    /// A status per node, as an evaluation controller would report them.
    fn refresh(&mut self, session: &EditorSession<ToySettings>) {
        self.statuses.clear();
        for (index, node) in session.graph().nodes.iter().enumerate() {
            let error = (self.failing.as_deref() == Some(node.id.as_str())).then(|| "Connect the In input.".to_owned());
            self.statuses.insert(
                node.id.clone(),
                NodeStatus {
                    thumbnail: None,
                    error,
                    milliseconds: Some(4.0 + index as f64 * 3.0),
                    detail: Some("range 0.000 … 1.000".into()),
                },
            );
        }
    }
}

impl EditorHost<ToySettings> for ToyHost {
    fn category_color(&self, category: &str) -> egui::Color32 {
        style::hex(match category {
            "Generate" => 0xED6C39,
            "Adjust" => 0xA9B4FF,
            "Combine" => 0xF6C443,
            "Color" => 0xC9A7FF,
            _ => 0xFFF3CF,
        })
    }

    fn node_status(&self, node: &str) -> Option<&NodeStatus> {
        self.statuses.get(node)
    }

    fn unit_hint(&self, unit: &str, value: f64, settings: &ToySettings) -> String {
        match unit {
            "extent" => format!("≈ {} m", (value * settings.size).round()),
            "°" => "°".into(),
            _ => String::new(),
        }
    }

    fn ramp_presets(&self) -> &[RampPreset] {
        PRESETS
    }

    fn request_file(&mut self, request: FileRequest) {
        self.requests.push(request);
    }

    fn image_node(&self) -> Option<ImageNode> {
        Some(ImageNode {
            node_type: "toy.image".into(),
            param: "image".into(),
        })
    }

    fn preview_name(&self) -> &str {
        "viewport"
    }
}

/// The editor laid out as the apps lay it out: library, canvas, inspector.
struct Editor {
    session: EditorSession<ToySettings>,
    canvas: GraphCanvas,
    library: LibraryPanel,
    inspector: NodeInspector,
    host: ToyHost,
    events: Vec<SessionEvent>,
}

impl Editor {
    fn new(graph: Graph) -> Self {
        let document = GraphFile::new(
            &FORMAT,
            ToySettings {
                size: 8192.0,
            },
            graph,
        );
        Editor {
            session: EditorSession::new(Arc::new(registry()), document, "toy.output"),
            canvas: GraphCanvas::new(),
            library: LibraryPanel::new(),
            inspector: NodeInspector::new(),
            host: ToyHost::default(),
            events: Vec::new(),
        }
    }

    /// Build the three panes.
    fn build(&mut self, page: &mut EditorPage) {
        self.host.refresh(&self.session);
        let column = |side: &str, width: f32| {
            format!(
                "position: absolute; {side}: 0; top: 0; width: {width}px; height: 100%; display: flex; overflow: auto"
            )
        };
        page.build(|ui, fields| {
            ui.style(&column("left", LIBRARY_WIDTH));
            page::element(ui, "div", "panel", "library", |ui| {
                self.library.build(ui, fields, &mut self.session, &mut self.canvas, &self.host);
            });
            let canvas = WINDOW.x - LIBRARY_WIDTH - INSPECTOR_WIDTH;
            ui.style(&format!(
                "position: absolute; left: {LIBRARY_WIDTH}px; width: {canvas}px; height: 100%; display: flex"
            ));
            page::element(ui, "div", "panel", "graph", |ui| {
                self.canvas.build(ui, fields, &mut self.session, &self.host);
            });
            ui.style(&column("right", INSPECTOR_WIDTH));
            page::element(ui, "div", "panel", "inspector", |ui| {
                self.inspector.build(ui, fields, &mut self.session, &mut self.host);
            });
        });
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        undo_shortcuts(ui, &mut self.session);
        self.events.extend(self.session.take_events());
    }
}

/// The editor on its page, over a headless egui context that hears the keys the page leaves. Events queue until the next
/// pass.
struct Harness {
    page: EditorPage,
    context: egui::Context,
    editor: Editor,
    events: Vec<Event>,
    time: f64,
}

fn editor_harness(graph: Graph) -> Harness {
    let context = egui::Context::default();
    joy_ui::theme::apply_editor(&context);
    let mut harness = Harness {
        page: EditorPage::new(&[]),
        context,
        editor: Editor::new(graph),
        events: Vec::new(),
        time: 0.0,
    };
    harness.page.page().isolate_clipboard();
    harness.run_ok();
    harness
}

impl Harness {
    /// Runs a pass for each queued event, or one without any.
    fn step(&mut self) {
        self.step_after(PASS_SECONDS);
    }

    fn step_after(&mut self, seconds: f64) {
        let mut events = std::mem::take(&mut self.events).into_iter();
        self.pass(seconds, events.next());
        for event in events {
            self.pass(seconds, Some(event));
        }
    }

    fn pass(&mut self, seconds: f64, event: Option<Event>) {
        self.time += seconds;
        let event = event.filter(|event| !self.page_takes(event));
        self.page.page().begin_frame(self.time);
        self.editor.build(&mut self.page);
        self.page.page().layout(WINDOW.into_page());
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WINDOW)),
            time: Some(self.time),
            events: event.into_iter().collect(),
            ..Default::default()
        };
        let editor = &mut self.editor;
        let mut output = self.context.run_ui(input, |ui| editor.ui(ui));
        output.textures_delta.clear();
    }

    /// Offers `event` to the page, which is above egui, as the shell does; returns whether it keeps it.
    fn page_takes(&mut self, event: &Event) -> bool {
        let page = self.page.page();
        match event {
            Event::PointerMoved(at) => page.pointer_move(at.into_page()),
            Event::PointerButton {
                pos,
                button,
                pressed,
                ..
            } => {
                let button = match button {
                    PointerButton::Secondary => PageButton::Secondary,
                    PointerButton::Middle => PageButton::Middle,
                    _ => PageButton::Primary,
                };
                if *pressed {
                    page.button_press(pos.into_page(), button)
                } else {
                    page.button_release(pos.into_page(), button)
                }
            }
            // egui's wheel moves the content; the page's moves the view.
            Event::MouseWheel {
                delta,
                ..
            } => page.wheel((-*delta).into_page()),
            Event::Zoom(scale) => page.pinch(*scale),
            Event::ModifiersChanged(modifiers) => {
                page.set_modifiers(held(*modifiers));
                false
            }
            Event::Text(text) => page.type_text(text),
            Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } => {
                let name = match key {
                    Key::ArrowDown => "ArrowDown".to_owned(),
                    Key::ArrowLeft => "ArrowLeft".to_owned(),
                    Key::ArrowUp => "ArrowUp".to_owned(),
                    _ if key.name().len() == 1 => key.name().to_lowercase(),
                    _ => key.name().to_owned(),
                };
                page.key(&name, *pressed, held(*modifiers))
            }
            _ => false,
        }
    }

    /// Runs passes until the queued events have taken effect.
    fn run_ok(&mut self) {
        for _ in 0..4 {
            self.step();
        }
    }

    fn event(&mut self, event: Event) {
        self.events.push(event);
    }

    fn hover_at(&mut self, at: Pos2) {
        self.event(Event::PointerMoved(at));
    }

    fn drag_at(&mut self, at: Pos2) {
        press(self, at, PointerButton::Primary, true);
    }

    fn drop_at(&mut self, at: Pos2) {
        press(self, at, PointerButton::Primary, false);
    }

    fn text(&mut self, text: &str) {
        self.event(Event::Text(text.to_owned()));
    }

    fn key_press(&mut self, key: Key) {
        self.key_press_modifiers(Modifiers::NONE, key);
    }

    fn key_press_modifiers(&mut self, modifiers: Modifiers, key: Key) {
        for pressed in [true, false] {
            self.event(Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            });
        }
    }

    /// Where the canvas is.
    fn canvas(&self) -> Rect {
        self.page.rect("graph-canvas").expect("the canvas is on the page")
    }

    /// Whether the quick-add menu offers a node type.
    fn is_offered(&self, node_type: &str) -> bool {
        self.page.rect(&format!("add:{node_type}")).is_some()
    }

    /// Clicks a control of the library or the inspector.
    fn click_control(&mut self, name: &str) {
        let at = self.control(name).center();
        click(self, at);
    }

    /// Where a control of the page is.
    fn control(&mut self, name: &str) -> Rect {
        if !self
            .page
            .covers(self.page.rect(name).unwrap_or_else(|| panic!("no control is called {name}")).center().into_page())
        {
            self.page.page().reveal(name);
            self.step();
        }
        self.page.rect(name).unwrap()
    }

    /// What an element of the page says.
    fn page_text(&mut self, name: &str) -> String {
        self.page.page().text(name).unwrap_or_else(|| panic!("no element is called {name}"))
    }
}

/// egui's modifier keys as the page's: ⌘ is a key of its own there.
fn held(modifiers: Modifiers) -> PageModifiers {
    PageModifiers::NONE
        .with_shift(modifiers.shift)
        .with_alt(modifiers.alt)
        .with_ctrl(modifiers.command && !modifiers.mac_cmd)
        .with_meta(modifiers.mac_cmd)
}

/// egui's points as the page's.
trait IntoPage {
    fn into_page(self) -> joy_core::math::Vec2;
}

impl IntoPage for Vec2 {
    fn into_page(self) -> joy_core::math::Vec2 {
        joy_core::math::Vec2::new(self.x, self.y)
    }
}

impl IntoPage for Pos2 {
    fn into_page(self) -> joy_core::math::Vec2 {
        joy_core::math::Vec2::new(self.x, self.y)
    }
}

/// A small graph: noise and a shape combined, curved, colored, out.
fn sample_graph() -> Graph {
    let registry = registry();
    let mut graph = Graph::new();
    let mut add = |id: &str, x: f64, y: f64| graph.add_node(registry.get(id).unwrap(), (x, y));
    let noise = add("toy.noise", 0.0, 0.0);
    let shape = add("toy.shape", 0.0, 260.0);
    let combine = add("toy.combine", 220.0, 120.0);
    let curve = add("toy.curve", 440.0, 120.0);
    let colorize = add("toy.colorize", 660.0, 0.0);
    let output = add("toy.output", 880.0, 120.0);
    for (from, to, port) in [
        (&noise, &combine, "a"),
        (&shape, &combine, "b"),
        (&combine, &curve, "in"),
        (&curve, &output, "height"),
        (&curve, &colorize, "in"),
        (&colorize, &output, "color"),
    ] {
        graph.connect(&registry, PortRef::new(from, "out"), PortRef::new(to, port)).unwrap();
    }
    graph
}

fn press(harness: &mut Harness, at: Pos2, button: PointerButton, pressed: bool) {
    harness.event(Event::PointerButton {
        pos: at,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    });
}

/// A pointer drag in steps, as a hand would make it.
fn drag(harness: &mut Harness, from: Pos2, to: Pos2) {
    harness.hover_at(from);
    harness.run_ok();
    harness.drag_at(from);
    harness.run_ok();
    for i in 1..=8 {
        harness.hover_at(from + (to - from) * (i as f32 / 8.0));
        harness.step();
    }
    harness.drop_at(to);
    harness.run_ok();
}

fn click(harness: &mut Harness, at: Pos2) {
    harness.hover_at(at);
    harness.run_ok();
    press(harness, at, PointerButton::Primary, true);
    press(harness, at, PointerButton::Primary, false);
    harness.run_ok();
}

fn port(harness: &Harness, node: &str, port: &str, side: PortSide) -> Pos2 {
    let editor = &harness.editor;
    editor.canvas.port_screen_pos(&editor.session, &PortRef::new(node, port), side).unwrap()
}

fn node_rect(harness: &Harness, node: &str) -> egui::Rect {
    harness.editor.canvas.node_screen_rect(node).unwrap()
}

/// Empty canvas: right of the graph, inside the canvas.
fn empty_spot(harness: &Harness) -> Pos2 {
    let rect = harness.canvas();
    pos2(rect.right() - 60.0, rect.bottom() - 60.0)
}

#[test]
fn quick_add_adds_a_node_where_it_opened() {
    let mut harness = editor_harness(Graph::new());
    let at = harness.canvas().center();
    harness.hover_at(at);
    harness.run_ok();
    press(&mut harness, at, PointerButton::Secondary, true);
    press(&mut harness, at, PointerButton::Secondary, false);
    harness.run_ok();
    assert!(harness.editor.canvas.is_quick_add_open());

    // Typing narrows the list; Enter adds the highlighted node.
    harness.text("noise");
    harness.run_ok();
    assert!(harness.is_offered("toy.noise") && !harness.is_offered("toy.combine"));
    harness.key_press(Key::Enter);
    harness.run_ok();
    let editor = &harness.editor;
    assert!(!editor.canvas.is_quick_add_open());
    let node = &editor.session.graph().nodes[0];
    assert_eq!(node.node_type, "toy.noise");
    assert!(editor.session.is_selected(&node.id));
    assert_eq!(editor.session.undo_label(), Some("Add Noise"));
    // It lands where the menu opened.
    let rect = node_rect(&harness, "n1");
    assert!(rect.min.distance(at) < 2.0, "{rect:?} vs {at:?}");

    // Escape closes the menu without adding.
    harness.hover_at(empty_spot(&harness));
    harness.run_ok();
    harness.key_press(Key::Tab);
    harness.run_ok();
    assert!(harness.editor.canvas.is_quick_add_open());
    harness.key_press(Key::Escape);
    harness.run_ok();
    assert!(!harness.editor.canvas.is_quick_add_open());
    assert_eq!(harness.editor.session.graph().nodes.len(), 1);

    // Down and Up move through the rows while the search keeps the keyboard, and Left moves in its text: "e" and then "s" before it.
    harness.key_press(Key::Tab);
    harness.run_ok();
    for text in ["e", "s"] {
        harness.text(text);
        harness.key_press(Key::ArrowLeft);
        harness.run_ok();
    }
    assert!(harness.is_offered("toy.noise") && !harness.is_offered("toy.shape"), "the search is \"se\"");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.text("generate");
    harness.run_ok();
    harness.key_press(Key::ArrowDown);
    harness.key_press(Key::ArrowDown);
    harness.key_press(Key::ArrowUp);
    harness.run_ok();
    harness.key_press(Key::Enter);
    harness.run_ok();
    assert_eq!(harness.editor.session.graph().nodes.last().unwrap().node_type, "toy.shape");
}

#[test]
fn library_clicks_add_and_unique_types_gray_out() {
    let mut harness = editor_harness(Graph::new());
    harness.click_control("node:toy.output");
    harness.run_ok();
    assert_eq!(harness.editor.session.graph().nodes.len(), 1);
    assert_eq!(harness.editor.session.undo_label(), Some("Add Terrain Output"));
    // The output is unique: its row is disabled now.
    harness.click_control("node:toy.output");
    harness.run_ok();
    assert_eq!(harness.editor.session.graph().nodes.len(), 1);

    // Search narrows the library; a dragged row lands where it's dropped.
    harness.click_control("node-search");
    harness.text("perlin");
    harness.run_ok();
    assert!(harness.page.rect("node:toy.combine").is_none());
    let row = harness.control("node:toy.noise").center();
    let target = empty_spot(&harness);
    drag(&mut harness, row, target);
    let editor = &harness.editor;
    assert_eq!(editor.session.graph().nodes.len(), 2);
    assert_eq!(editor.session.graph().nodes[1].node_type, "toy.noise");
}

#[test]
fn wires_connect_between_ports_and_come_off_inputs() {
    let mut graph = Graph::new();
    let registry = registry();
    graph.add_node(registry.get("toy.noise").unwrap(), (0.0, 0.0));
    graph.add_node(registry.get("toy.output").unwrap(), (320.0, 40.0));
    let mut harness = editor_harness(graph);

    let from = port(&harness, "n1", "out", PortSide::Output);
    let to = port(&harness, "n2", "height", PortSide::Input);
    drag(&mut harness, from, to);
    let edge = harness.editor.session.graph().input_edge("n2", "height").cloned();
    assert_eq!(edge.map(|edge| edge.from), Some(PortRef::new("n1", "out")));
    assert_eq!(harness.editor.session.undo_label(), Some("Connect"));

    // Picking the wire up from the input and dropping it where it can't go (on an output) leaves it off.
    let other_output = port(&harness, "n1", "out", PortSide::Output);
    drag(&mut harness, to, other_output);
    assert!(harness.editor.session.graph().input_edge("n2", "height").is_none());
    assert_eq!(harness.editor.session.undo_label(), Some("Disconnect"));

    // Dropping a wire from an output on empty canvas offers nodes that take it, pre-wired.
    let from = port(&harness, "n1", "out", PortSide::Output);
    let spot = from + vec2(220.0, 260.0);
    drag(&mut harness, from, spot);
    assert!(harness.editor.canvas.is_quick_add_open());
    // Only nodes that take a height are offered (Shape has no inputs).
    assert!(harness.is_offered("toy.curve") && !harness.is_offered("toy.shape"));
    harness.text("curve");
    harness.key_press(Key::Enter);
    harness.run_ok();
    let session = &harness.editor.session;
    let curve = session.graph().nodes.last().unwrap();
    assert_eq!(curve.node_type, "toy.curve");
    assert_eq!(session.graph().input_edge(&curve.id, "in").map(|edge| edge.from.node.as_str()), Some("n1"));
    assert_eq!(session.undo_label(), Some("Add Curve"));
}

#[test]
fn parameters_edit_through_the_inspector_with_undo_and_redo() {
    let mut harness = editor_harness(sample_graph());
    let at = node_rect(&harness, "n1").center();
    click(&mut harness, at);
    assert_eq!(harness.editor.session.selected_node().map(|node| node.id.as_str()), Some("n1"));
    assert_eq!(harness.page_text("node-status"), "Built in 4 ms · range 0.000 … 1.000");
    let inspector = harness.page_text("inspector");
    assert!(inspector.contains("Scale") && inspector.contains("≈ 2867 m"), "{inspector}");

    // A typed value is one undo step.
    harness.click_control("param:scale");
    harness.run_ok();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.text("2");
    harness.key_press(Key::Enter);
    harness.run_ok();
    let scale = |harness: &Harness| harness.editor.session.graph().node("n1").unwrap().params["scale"].clone();
    assert_eq!(scale(&harness), ParamValue::Number(2.0));
    assert_eq!(harness.editor.session.undo_label(), Some("Change Noise"));

    // Options show and hide other parameters.
    let at = node_rect(&harness, "n2").center();
    click(&mut harness, at);
    assert!(harness.page.rect("param:rotation").is_none());
    harness.click_control("param:shape");
    harness.click_control("param:shape:ridge");
    assert!(harness.page.rect("param:rotation").is_some());

    // ⌘Z and ⇧⌘Z, with the pointer over the canvas.
    harness.hover_at(empty_spot(&harness));
    harness.run_ok();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run_ok();
    assert!(harness.page.rect("param:rotation").is_none());
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run_ok();
    assert_eq!(scale(&harness), ParamValue::Number(0.35));
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    harness.run_ok();
    assert_eq!(scale(&harness), ParamValue::Number(2.0));
    assert_eq!(harness.editor.session.redo_label(), Some("Change Shape"));
}

#[test]
fn slider_drags_and_node_drags_undo_in_one_step() {
    let mut harness = editor_harness(sample_graph());
    let start = node_rect(&harness, "n4").center();
    drag(&mut harness, start, start + vec2(80.0, 40.0));
    let session = &mut harness.editor.session;
    let moved = session.graph().node("n4").unwrap().position;
    assert_eq!(session.undo_label(), Some("Move nodes"));
    assert!(session.undo());
    assert_eq!(session.graph().node("n4").unwrap().position, GraphPosition::new(440.0, 120.0));
    assert!(session.redo());
    assert_eq!(session.graph().node("n4").unwrap().position, moved);
    assert!(moved.x > 440.0 && moved.y > 120.0);

    // Several slider steps, then the release: one undo step.
    session.select(["n1"], false);
    for value in [0.4, 0.5, 0.6] {
        session.set_param("n1", "roughness", ParamValue::Number(value), false);
    }
    session.set_param("n1", "roughness", ParamValue::Number(0.7), true);
    session.set_param("n1", "roughness", ParamValue::Number(0.2), true);
    assert!(session.undo());
    assert_eq!(session.graph().node("n1").unwrap().params["roughness"], ParamValue::Number(0.7));
    assert!(session.undo());
    assert_eq!(session.graph().node("n1").unwrap().params["roughness"], ParamValue::Number(0.5));
}

#[test]
fn marquee_selects_and_delete_removes_with_undo() {
    let mut harness = editor_harness(sample_graph());
    let first = node_rect(&harness, "n1");
    let second = node_rect(&harness, "n2");
    drag(&mut harness, first.left_top() - Vec2::splat(12.0), second.right_bottom() + Vec2::splat(6.0));
    let selection: Vec<String> = harness.editor.session.selection().iter().cloned().collect();
    assert_eq!(selection, ["n1", "n2"]);

    harness.key_press(Key::Delete);
    harness.run_ok();
    let session = &harness.editor.session;
    assert_eq!(session.graph().nodes.len(), 4);
    assert!(session.graph().input_edge("n3", "a").is_none());
    assert_eq!(session.undo_label(), Some("Delete nodes"));

    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run_ok();
    assert_eq!(harness.editor.session.graph().nodes.len(), 6);
    assert!(harness.editor.session.graph().input_edge("n3", "a").is_some());

    // Clicking empty canvas clears the selection; ⌘A selects everything.
    let at = empty_spot(&harness);
    click(&mut harness, at);
    assert!(harness.editor.session.selection().is_empty());
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.run_ok();
    assert_eq!(harness.editor.session.selection().len(), 6);
    harness.key_press(Key::Escape);
    harness.run_ok();
    assert!(harness.editor.session.selection().is_empty());
}

#[test]
fn copy_paste_and_duplicate_keep_the_wires_between_copies() {
    let mut harness = editor_harness(sample_graph());
    let first = node_rect(&harness, "n3");
    let second = node_rect(&harness, "n4");
    drag(&mut harness, first.left_top() - Vec2::splat(10.0), second.right_bottom() + Vec2::splat(4.0));
    assert_eq!(harness.editor.session.selection().len(), 2);

    harness.key_press_modifiers(Modifiers::COMMAND, Key::C);
    harness.run_ok();
    let spot = empty_spot(&harness) - vec2(200.0, 120.0);
    harness.hover_at(spot);
    harness.run_ok();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::V);
    harness.run_ok();
    let session = &harness.editor.session;
    assert_eq!(session.graph().nodes.len(), 8);
    assert_eq!(session.undo_label(), Some("Paste"));
    let selection: Vec<&str> = session.selection().iter().map(String::as_str).collect();
    assert_eq!(selection, ["n7", "n8"]);
    // The wire between the copies comes along; wires from outside don't.
    assert_eq!(session.graph().input_edge("n8", "in").map(|edge| edge.from.node.as_str()), Some("n7"));
    assert!(session.graph().input_edge("n7", "a").is_none());
    assert!(harness.editor.canvas.node_screen_rect("n7").unwrap().min.distance(spot) < 2.0);

    // ⌘D duplicates, still plugged into the sources; the unique output stays single.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::D);
    harness.run_ok();
    let session = &harness.editor.session;
    assert_eq!(session.graph().nodes.len(), 15);
    assert_eq!(session.graph().nodes.iter().filter(|node| node.node_type == "toy.output").count(), 1);
}

#[test]
fn pins_frames_errors_and_assets() {
    let mut harness = editor_harness(sample_graph());
    // P pins the selected node; the preview follows the pin.
    let at = node_rect(&harness, "n5").center();
    click(&mut harness, at);
    assert_eq!(harness.editor.session.preview_node(), Some("n5"));
    harness.key_press(Key::P);
    harness.run_ok();
    assert_eq!(harness.editor.session.pinned(), Some("n5"));
    let at = empty_spot(&harness);
    click(&mut harness, at);
    assert_eq!(harness.editor.session.preview_node(), Some("n5"));
    harness.key_press(Key::P);
    harness.run_ok();
    assert_eq!(harness.editor.session.preview_node(), Some("n6"));

    // F frames the selection.
    let at = node_rect(&harness, "n1").center();
    click(&mut harness, at);
    harness.key_press(Key::F);
    harness.run_ok();
    assert_eq!(harness.editor.canvas.zoom(), 1.0);
    let canvas = harness.canvas();
    assert!(canvas.contains(node_rect(&harness, "n1").center()));

    // A failing node shows its error in the node and the inspector.
    harness.editor.host.failing = Some("n1".into());
    harness.run_ok();
    assert_eq!(harness.page_text("node-status"), "Connect the In input.");

    // Asset parameters ask the host for a file, which is embedded when it arrives.
    let image = harness.editor.session.add_node("toy.image", GraphPosition::new(0.0, 500.0), &ParamValues::new(), None);
    harness.run_ok();
    harness.click_control("param:image");
    let request = harness.editor.host.requests.pop().expect("the host is asked for a file");
    assert_eq!(request.filter().extensions, ["png"]);
    let file = PickedFile {
        name: "ridge.png".into(),
        mime: "image/png".into(),
        bytes: vec![1, 2, 3, 4],
    };
    assert!(harness.editor.session.embed_file(&request, file));
    harness.run_ok();
    let session = &harness.editor.session;
    let id = session.graph().node(image.as_deref().unwrap()).unwrap().params["image"].as_str().unwrap().to_owned();
    assert!(id.starts_with("image-"));
    assert_eq!(session.document().assets[&id].name, "ridge.png");
    assert!(harness.page_text("inspector").contains("ridge.png"));
}

#[test]
fn nodes_are_drawn_where_wires_and_presses_expect_them() {
    let mut harness = editor_harness(sample_graph());
    harness.editor.host.failing = Some("n4".into());
    harness.run_ok();
    for node in ["n1", "n3", "n4", "n6"] {
        let drawn = harness.page.rect(&format!("graph:{node}")).unwrap();
        let expected = node_rect(&harness, node);
        assert!(drawn.min.distance(expected.min) < 0.5 && drawn.max.distance(expected.max) < 0.5, "{node}: {drawn:?}");
    }
    assert!(harness.page.page().problems().is_empty(), "{:?}", harness.page.page().problems());

    // A press on the page's own panels closes the quick-add menu, as one on the canvas does.
    let at = empty_spot(&harness);
    click(&mut harness, at);
    harness.key_press(Key::Tab);
    harness.run_ok();
    assert!(harness.editor.canvas.is_quick_add_open());
    harness.click_control("node-search");
    assert!(!harness.editor.canvas.is_quick_add_open());
}

#[test]
fn the_view_pans_and_zooms_about_the_pointer() {
    let mut harness = editor_harness(sample_graph());
    let before = node_rect(&harness, "n1");

    // A right-drag pans, and doesn't open quick-add.
    let from = empty_spot(&harness);
    harness.hover_at(from);
    harness.run_ok();
    press(&mut harness, from, PointerButton::Secondary, true);
    for i in 1..=6 {
        harness.hover_at(from - vec2(100.0, 50.0) * (i as f32 / 6.0));
        harness.step();
    }
    press(&mut harness, from - vec2(100.0, 50.0), PointerButton::Secondary, false);
    harness.run_ok();
    let panned = node_rect(&harness, "n1");
    assert!((panned.min - before.min - vec2(-100.0, -50.0)).length() < 1.5, "{before:?} → {panned:?}");
    assert!(!harness.editor.canvas.is_quick_add_open());

    // Scrolling pans too.
    harness.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, 40.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    harness.run_ok();
    let scrolled = node_rect(&harness, "n1");
    assert!(scrolled.min.y > panned.min.y + 10.0, "{panned:?} → {scrolled:?}");

    // Pinch (and Ctrl/⌘-scroll) zooms, keeping the point under the pointer still.
    let zoom = harness.editor.canvas.zoom();
    let pointer = node_rect(&harness, "n3").center();
    harness.hover_at(pointer);
    harness.run_ok();
    harness.event(Event::Zoom(1.25));
    harness.run_ok();
    let zoomed = node_rect(&harness, "n3");
    assert!((harness.editor.canvas.zoom() - zoom * 1.25).abs() < 1e-4);
    assert!(zoomed.center().distance(pointer) < 1.0, "{pointer:?} vs {zoomed:?}");

    // Double-clicking a node pins it.
    let at = node_rect(&harness, "n4").center();
    assert!(harness.canvas().contains(at));
    harness.hover_at(at);
    harness.run_ok();
    for pressed in [true, false, true, false] {
        press(&mut harness, at, PointerButton::Primary, pressed);
        harness.step_after(DOUBLE_CLICK_SECONDS);
    }
    harness.run_ok();
    assert_eq!(harness.editor.session.pinned(), Some("n4"));
}

#[test]
fn a_modifier_drag_pans_even_over_a_node() {
    // ⌘ pans on Apple platforms and Alt elsewhere; the other key leaves a plain left-drag alone, so it moves the node.
    let command = Modifiers::MAC_CMD | Modifiers::COMMAND;
    for (apple, pan, other) in [(true, command, Modifiers::ALT), (false, Modifiers::ALT, command)] {
        let mut harness = editor_harness(sample_graph());
        harness.editor.canvas.pans_with_command = apple;
        let position = |harness: &Harness| harness.editor.session.graph().node("n1").unwrap().position;
        let start = position(&harness);
        let before = node_rect(&harness, "n1");

        harness.event(Event::ModifiersChanged(pan));
        drag(&mut harness, before.center(), before.center() + vec2(80.0, 40.0));
        harness.event(Event::ModifiersChanged(Modifiers::NONE));
        harness.run_ok();
        let panned = node_rect(&harness, "n1");
        assert!((panned.min - before.min - vec2(80.0, 40.0)).length() < 1.5, "{pan:?}: {before:?} → {panned:?}");
        assert_eq!(position(&harness), start, "{pan:?}: panning doesn't move the node");
        assert_eq!(harness.editor.session.undo_label(), None, "{pan:?}: panning isn't an edit");

        harness.event(Event::ModifiersChanged(other));
        drag(&mut harness, panned.center(), panned.center() + vec2(80.0, 40.0));
        harness.event(Event::ModifiersChanged(Modifiers::NONE));
        harness.run_ok();
        assert_ne!(position(&harness), start, "{pan:?}: {other:?}-drag moves the node, it doesn't pan");
    }
}

#[test]
fn ramp_and_curve_editors_change_their_parameters() {
    let mut harness = editor_harness(sample_graph());
    let at = node_rect(&harness, "n5").center();
    click(&mut harness, at);
    let ramp = |harness: &Harness| harness.editor.session.graph().node("n5").unwrap().params["ramp"].clone();

    // Clicking the bar adds a stop with the ramp's color there.
    let bar = harness.control("param:ramp:bar");
    click(&mut harness, bar.left_center() + vec2(bar.width() * 0.2, 0.0));
    let stops = ramp(&harness).as_ramp().unwrap().to_vec();
    assert_eq!(stops.len(), 6);
    assert!((stops[1].position - 0.2).abs() < 0.01, "{stops:?}");
    assert_eq!(harness.editor.session.undo_label(), Some("Change Colorize"));
    harness.click_control("param:ramp:remove");
    assert_eq!(ramp(&harness).as_ramp().unwrap().len(), 5);
    harness.click_control("param:ramp:presets");
    harness.click_control("param:ramp:presets:Lava");
    assert_eq!(ramp(&harness), ParamValue::Ramp(LAVA.to_vec()));

    // The curve: click empty space to add a point, Linear to start over.
    let at = node_rect(&harness, "n4").center();
    click(&mut harness, at);
    let area = harness.control("param:curve:plot");
    click(&mut harness, area.min + vec2(area.width() * 0.5, area.height() * 0.1));
    let curve = |harness: &Harness| harness.editor.session.graph().node("n4").unwrap().params["curve"].clone();
    let points = curve(&harness).as_curve().unwrap().to_vec();
    assert_eq!(points.len(), 5);
    assert!((points[2].x - 0.5).abs() < 0.01 && (points[2].y - 0.9).abs() < 0.01, "{points:?}");
    harness.click_control("param:curve:linear");
    assert_eq!(curve(&harness), ParamValue::Curve(vec![CurvePoint::new(0.0, 0.0), CurvePoint::new(1.0, 1.0)]));
}

// The session on its own.

fn session() -> EditorSession<ToySettings> {
    let document = GraphFile::new(
        &FORMAT,
        ToySettings {
            size: 8192.0,
        },
        sample_graph(),
    );
    EditorSession::new(registry(), document, "toy.output")
}

#[test]
fn sessions_track_dirt_events_and_previews() {
    let mut session = session();
    assert!(!session.is_dirty());
    assert_eq!(session.preview_node(), Some("n6"));
    session.select(["n1"], false);
    assert_eq!(session.preview_node(), Some("n1"));
    session.set_follow_selection(false);
    assert_eq!(session.preview_node(), Some("n6"));
    session.set_follow_selection(true);
    session.select(["n2"], true);
    assert_eq!(session.selection().len(), 2);
    session.select(["n1"], true);
    assert_eq!(session.selection().iter().collect::<Vec<_>>(), ["n2"]);
    session.take_events();

    session.change_settings("Change terrain settings", |settings| settings.size = 4096.0);
    assert!(session.is_dirty());
    assert_eq!(
        session.take_events(),
        [SessionEvent::Changed {
            kind: ChangeKind::Settings,
            label: "Change terrain settings".into()
        }]
    );
    session.undo();
    assert_eq!(session.settings().size, 8192.0);
    assert!(matches!(
        session.take_events()[0],
        SessionEvent::Changed {
            kind: ChangeKind::Settings,
            ..
        }
    ));
    session.mark_saved();
    assert!(!session.is_dirty());

    session.set_metadata("Rename terrain", "name", Some("Ridges".into()));
    assert_eq!(session.document().metadata["name"], "Ridges");
    session.rename_node("n1", "  Base  ");
    assert_eq!(session.graph().node("n1").unwrap().label.as_deref(), Some("Base"));
    session.rename_node("n1", "");
    assert_eq!(session.graph().node("n1").unwrap().label, None);

    // Loading a document starts over.
    let generation = session.generation();
    session.load(
        GraphFile::new(
            &FORMAT,
            ToySettings {
                size: 512.0,
            },
            Graph::new(),
        ),
        Vec::new(),
    );
    assert_eq!(session.generation(), generation + 1);
    assert!(session.undo_label().is_none() && session.selection().is_empty() && !session.is_dirty());
    assert!(session.take_events().iter().any(|event| matches!(event, SessionEvent::Loaded { .. })));
}

#[test]
fn copied_nodes_paste_from_text_in_another_session() {
    let mut first = session();
    first.select(["n4", "n5"], false);
    let text = first.copy_selection().unwrap();
    let mut second = EditorSession::new(
        registry(),
        GraphFile::new(
            &FORMAT,
            ToySettings {
                size: 1.0,
            },
            Graph::new(),
        ),
        "toy.output",
    );
    assert!(!second.paste_text("not nodes", GraphPosition::new(0.0, 0.0)));
    assert!(second.paste_text(&text, GraphPosition::new(100.0, 50.0)));
    let graph = second.graph();
    assert_eq!(graph.nodes.len(), 2);
    assert_eq!(graph.nodes[0].position, GraphPosition::new(100.0, 170.0));
    assert_eq!(graph.input_edge("n2", "in").map(|edge| edge.from.node.as_str()), Some("n1"));
    // The second paste comes from the clipboard the text filled.
    assert!(second.paste(GraphPosition::new(0.0, 0.0)));
    assert_eq!(second.graph().nodes.len(), 4);
}

#[test]
fn dropped_images_become_image_nodes_with_their_asset() {
    let mut session = session();
    let node = session
        .import_image("toy.image", "image", "cliffs.height.png", "", &[9, 8, 7], GraphPosition::new(10.4, 20.6))
        .unwrap();
    let created = session.graph().node(&node).unwrap();
    assert_eq!(created.label.as_deref(), Some("cliffs.height"));
    assert_eq!(created.position, GraphPosition::new(10.0, 21.0));
    let id = created.params["image"].as_str().unwrap();
    assert_eq!(id, asset_id(&io::bytes_to_base64(&[9, 8, 7])));
    assert_eq!(session.document().assets[id].mime, "image/png");
    assert_eq!(session.undo_label(), Some("Import cliffs.height.png"));
    assert!(session.is_selected(&node));
}

#[test]
fn images_dropped_on_the_window_land_in_the_middle_of_the_canvas() {
    let mut harness = editor_harness(Graph::new());
    let folder = std::env::temp_dir().join(format!("joy-graph-drop-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for (name, contents) in [("ridge.png", "pixels"), ("notes.txt", "words")] {
        std::fs::write(folder.join(name), contents).unwrap();
        harness.page.page().drop_file(&folder.join(name));
    }
    harness.page.page().drop_file(&folder.join("missing.png"));
    harness.run_ok();
    std::fs::remove_dir_all(&folder).unwrap();

    let document = harness.editor.session.document();
    assert_eq!(document.graph.nodes.len(), 1, "only the image that can be read becomes a node");
    assert_eq!(document.graph.nodes[0].node_type, "toy.image");
    assert_eq!(document.assets.values().next().unwrap().name, "ridge.png");
    assert!(node_rect(&harness, "n1").contains(harness.canvas().center()));
}
