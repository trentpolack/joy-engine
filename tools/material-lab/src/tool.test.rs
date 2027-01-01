// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The tool's main flows, driven through its real frames on a headless shell with synthetic input. They need a GPU
//! adapter and skip, with a note, without one. `JOY_CAPTURE_DIR` keeps their screenshots.

use super::*;
use crate::constants::{
    node_type,
    port,
};
use crate::workbench::evaluation::MapChannel;
use crate::workbench::export_dialog::{
    ExportOutcome,
    ExportTarget,
};
use crate::workbench::preview_panel::PreviewMode;
use joy_engine::development::FileContents;
use joy_engine::development::graph_editor::PortSide;
use joy_engine::egui::{
    Event,
    Key,
    PointerButton,
    Pos2,
    pos2,
    vec2,
};
use joy_engine::node_graph::io::read_zip;
use joy_engine::node_graph::{
    ParamValue,
    PortRef,
};
use joy_engine::{
    HeadlessOptions,
    HeadlessShell,
};
use serde_json::{
    Value,
    json,
};
use std::time::{
    Duration,
    Instant,
};

const WIDTH: u32 = 1600;
const HEIGHT: u32 = 1000;

/// Texels per side the tests build at, so software adapters stay quick.
const EVALUATION_LIMIT: u32 = 128;

/// How long an edit in the script editor waits before it applies, and then some.
const SCRIPT_PAUSE: Duration = Duration::from_millis(400);

/// How long a build may take on a slow software adapter.
const BUILD_TIMEOUT: Duration = Duration::from_secs(300);

/// Joy Material Gen's Bricks example.
const MATERIALGEN_BRICKS: &str = "tests/fixtures/bricks.joymat";

/// A folder of this test's own, removed when dropped.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("material-lab-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Folder(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A started tool on a headless shell.
struct Harness {
    shell: HeadlessShell,
    tool: MaterialLab,
    /// Accessible egui widgets from the last frame, in the page's slots: name and bounds.
    widgets: Vec<(String, egui::Rect)>,
}

impl Harness {
    /// The tool as it starts, or `None` (with a note) without an adapter.
    fn new(tool: MaterialLab) -> Option<Self> {
        let options = HeadlessOptions {
            width: WIDTH,
            height: HEIGHT,
            ..HeadlessOptions::default()
        };
        let mut harness = Harness {
            shell: HeadlessShell::new_or_skip(options)?,
            tool,
            widgets: Vec::new(),
        };
        harness.tool.editor.evaluation_limit = Some(EVALUATION_LIMIT);
        harness.shell.start(&mut harness.tool).expect("the tool starts");
        harness.shell.ui_context().enable_accesskit();
        harness.settle();
        Some(harness)
    }

    /// The tool showing `example`, keeping nothing between sessions.
    fn showing(example: &str) -> Option<Self> {
        let mut tool = MaterialLab::with_storage(ToolHosting::Standalone, None);
        tool.replace(Replacement::Example(example_named(example)));
        Self::new(tool)
    }

    fn frame(&mut self, events: Vec<Event>) {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let output = self.shell.step_with_ui(&mut self.tool, input).expect("the frame runs");
        let Some(update) = output.accesskit_update else { return };
        self.widgets = update
            .nodes
            .iter()
            .filter_map(|(_, node)| {
                let bounds = node.bounds()?;
                let rect = egui::Rect::from_min_max(
                    pos2(bounds.x0 as f32, bounds.y0 as f32),
                    pos2(bounds.x1 as f32, bounds.y1 as f32),
                );
                // Text reports itself as a value.
                Some((node.label().or_else(|| node.value())?.to_owned(), rect))
            })
            .collect();
    }

    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.frame(Vec::new());
        }
    }

    /// Run frames until evaluation, the preview, and any export are done and drawn.
    fn settle(&mut self) {
        self.frames(1);
        let start = Instant::now();
        while self.tool.editor.is_building() || self.tool.editor.export.is_busy() {
            assert!(start.elapsed() < BUILD_TIMEOUT, "the material didn't finish building");
            std::thread::sleep(Duration::from_millis(20));
            self.frames(1);
        }
        self.frames(2);
    }

    /// Where a page control (by its name) or an egui widget (by its label) is.
    fn rect(&self, name: &str) -> Option<egui::Rect> {
        let on_page = self.tool.page.as_ref().and_then(|page| page.rect(name)).filter(egui::Rect::is_positive);
        on_page.or_else(|| self.widget(name))
    }

    fn widget(&self, name: &str) -> Option<egui::Rect> {
        self.widgets.iter().find(|(label, rect)| label == name && rect.is_positive()).map(|(_, rect)| *rect)
    }

    /// The text of the page element called `name`.
    fn page_text(&mut self, name: &str) -> String {
        let page = self.tool.page.as_mut().expect("a window of its own has a page").page();
        page.text(name).unwrap_or_else(|| panic!("nothing on the page is named {name:?}"))
    }

    fn has(&self, name: &str) -> bool {
        self.rect(name).is_some()
    }

    fn expect_rect(&self, name: &str) -> egui::Rect {
        self.rect(name).unwrap_or_else(|| {
            let names: Vec<_> = self.widgets.iter().map(|(label, _)| label.as_str()).collect();
            panic!("no widget named {name:?}; have {names:?}")
        })
    }

    fn click_named(&mut self, name: &str) {
        self.click(self.expect_rect(name).center(), PointerButton::Primary);
    }

    fn click(&mut self, at: Pos2, button: PointerButton) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![press(at, button, true)]);
        self.frame(vec![press(at, button, false)]);
        self.frames(2);
    }

    /// A pointer drag in steps, as a hand would make it.
    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.frame(vec![Event::PointerMoved(from)]);
        self.frame(vec![press(from, PointerButton::Primary, true)]);
        for step in 1..=8 {
            self.frame(vec![Event::PointerMoved(from + ((to - from) * (step as f32 / 8.0)))]);
        }
        self.frame(vec![press(to, PointerButton::Primary, false)]);
        self.frames(2);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: false,
                modifiers,
            }]);
        }
        self.frames(1);
    }

    fn type_text(&mut self, text: &str) {
        self.frame(vec![Event::Text(text.to_owned())]);
        self.frames(1);
    }

    /// Keep a screenshot of a page without problems, once dialogs have faded in.
    fn capture(&mut self, name: &str) {
        self.frames(12);
        let page = self.tool.page.as_mut().expect("a window of its own has a page").page();
        assert!(page.problems().is_empty(), "{name}: {:?}", page.problems());
        self.shell.save_capture(&format!("material-lab-{name}.png"));
    }

    fn node_of_type(&self, kind: &str) -> String {
        let graph = self.tool.editor.session.graph();
        graph.nodes.iter().find(|node| node.node_type == kind).expect("the node exists").id.clone()
    }

    fn port(&self, node: &str, port: &str, side: PortSide) -> Pos2 {
        let editor = &self.tool.editor;
        editor.canvas.port_screen_pos(&editor.session, &PortRef::new(node, port), side).expect("the port is drawn")
    }

    fn counts(&self) -> (usize, usize) {
        let graph = self.tool.editor.session.graph();
        (graph.nodes.len(), graph.edges.len())
    }

    fn assert_built(&self) {
        let editor = &self.tool.editor;
        assert_eq!(editor.host.gallery.error_count(), 0, "{}", editor.status);
        assert!(editor.status.starts_with("Built "), "{}", editor.status);
        assert_eq!(editor.preview.error(), None);
    }
}

fn press(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn example_named(name: &str) -> &'static Example {
    EXAMPLES.iter().find(|example| example.name() == name).expect("the example exists")
}

/// What the export dialog produced, taken before a native save dialog would open.
fn finish_export(harness: &mut Harness) -> ExportOutcome {
    loop {
        if let Some(outcome) = harness.tool.editor.export.poll() {
            return outcome;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_first_session_shows_an_example_built_and_lit() {
    let Some(mut harness) = Harness::new(MaterialLab::with_storage(ToolHosting::Standalone, None)) else { return };
    harness.capture("workbench");
    harness.assert_built();
    let editor = &harness.tool.editor;
    assert_eq!(editor.name(), "Painted Metal");
    assert!(editor.status.ends_with(" at 128²"), "{}", editor.status);
    for node in &editor.session.graph().nodes {
        assert!(editor.host.gallery.has_thumbnail(&node.id), "{} has no thumbnail", node.id);
    }
    for name in ["node-search", "material-name", "follow-selection", "channel:Rough"] {
        assert!(harness.has(name), "{name} is missing");
    }

    // The preview draws under the panels: a lit ball, not the background on its own.
    let pixels = harness.shell.capture().unwrap();
    let view = harness.expect_rect("preview-slot");
    let at = |point: Pos2| {
        let index = ((point.y as u32 * WIDTH + point.x as u32) * 4) as usize;
        [pixels[index], pixels[index + 1], pixels[index + 2]]
    };
    assert_ne!(at(view.left_bottom() + vec2(6.0, -40.0)), at(view.center()));

    // An untouched document closes without a question.
    assert!(harness.tool.close_requested());
    harness.frames(1);
}

#[test]
fn layers_edit_delete_undo_and_wire_in_through_the_graph() {
    let Some(mut harness) = Harness::showing("Painted Metal") else { return };
    assert_eq!(harness.counts(), (6, 5));

    // Select a layer: the inspector and the preview follow it.
    let rust = harness.node_of_type(node_type::LAYER_RUST);
    let at = harness.tool.editor.canvas.node_screen_rect(&rust).unwrap().center();
    harness.click(at, PointerButton::Primary);
    harness.settle();
    assert!(harness.tool.editor.session.is_selected(&rust));
    assert!(harness.has("param:amount"));
    assert_eq!(harness.tool.editor.session.preview_node(), Some(rust.as_str()));

    // Delete (with the graph focused), then undo.
    harness.key(Key::Delete, Modifiers::NONE);
    assert_eq!(harness.counts(), (5, 3));
    harness.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(harness.counts(), (6, 5));

    // Quick-add a Wetness layer, then wire it in between Dirt and the output.
    let graph = harness.expect_rect("Graph");
    harness.click(graph.left_top() + vec2(60.0, 90.0), PointerButton::Secondary);
    assert!(harness.tool.editor.canvas.is_quick_add_open());
    harness.type_text("wetness");
    harness.key(Key::Enter, Modifiers::NONE);
    assert_eq!(harness.counts(), (7, 5));
    let wetness = harness.node_of_type(node_type::LAYER_WETNESS);
    let dirt = harness.node_of_type(node_type::LAYER_DIRT);
    let output = harness.node_of_type(node_type::OUTPUT);
    for (from, to) in [(&dirt, &wetness), (&wetness, &output)] {
        let from = harness.port(from, port::OUT, PortSide::Output);
        let to = harness.port(to, port::MATERIAL, PortSide::Input);
        harness.drag(from, to);
    }
    assert_eq!(harness.counts(), (7, 6), "the output's wire was replaced, not added to");
    let feeding = harness.tool.editor.session.graph().input_edge(&output, port::MATERIAL);
    assert_eq!(feeding.map(|edge| edge.from.node.clone()), Some(wetness));
    harness.settle();
    harness.assert_built();

    // Edits are unsaved work, so closing asks first, and discarding them closes.
    assert!(!harness.tool.close_requested());
    harness.frames(2);
    harness.click_named("unsaved-cancel");
    assert!(harness.tool.editor.session.is_dirty());
    assert!(!harness.tool.close_requested());
    harness.frames(2);
    harness.capture("unsaved");
    harness.click_named("unsaved-discard");
    assert!(harness.tool.exiting);
}

/// The library and the inspector are on the page, and the graph under it has to hear of their edits, but not of typing.
#[test]
fn page_panels_add_and_edit_nodes_without_typing_into_the_graph() {
    let Some(mut harness) = Harness::showing("Old Brick") else { return };
    let (nodes, edges) = harness.counts();
    let output = harness.node_of_type(node_type::OUTPUT);
    let at = harness.tool.editor.canvas.node_screen_rect(&output).unwrap().center();
    harness.click(at, PointerButton::Primary);
    assert!(harness.tool.editor.session.is_selected(&output));

    // Keys typed into a field stay there, though the graph has a selection to delete.
    harness.click_named("node-search");
    harness.type_text("curves");
    harness.key(Key::Backspace, Modifiers::NONE);
    harness.key(Key::Delete, Modifiers::NONE);
    assert_eq!(harness.counts(), (nodes, edges));

    // A node dragged out of the library lands where it is dropped.
    let drop = harness.expect_rect("Graph").left_top() + vec2(120.0, 120.0);
    harness.drag(harness.expect_rect(&format!("node:{}", node_type::CURVE)).center(), drop);
    harness.settle();
    assert_eq!(harness.counts(), (nodes + 1, edges));
    let curve = harness.node_of_type(node_type::CURVE);
    assert!(harness.tool.editor.canvas.node_screen_rect(&curve).unwrap().expand(4.0).contains(drop));

    // A press on its curve adds a point, and undo works from the page too.
    let points = |harness: &Harness| {
        let graph = harness.tool.editor.session.graph();
        format!("{:?}", graph.node(&curve).unwrap().params.get("curve"))
    };
    let before = points(&harness);
    let plot = harness.expect_rect("param:curve:plot").center();
    harness.click(plot, PointerButton::Primary);
    assert_ne!(points(&harness), before);
    harness.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(points(&harness), before);
    harness.capture("curve");
}

#[test]
fn script_edits_apply_after_checking_and_errors_show() {
    let Some(mut harness) = Harness::showing("FORM Wrangle") else { return };
    let script = harness.node_of_type(node_type::SCRIPT_MATERIAL);
    harness.tool.editor.session.select([script.clone()], false);
    harness.settle();
    harness.capture("script");
    let source = |harness: &Harness| {
        let node = harness.tool.editor.session.graph().node(&script).unwrap();
        node.params["script"].as_str().unwrap().to_owned()
    };
    let before = source(&harness);

    // A broken script never reaches the node; a line under the editor says why.
    let editor = harness.expect_rect(&before);
    harness.click(editor.left_top() + vec2(60.0, 30.0), PointerButton::Primary);
    harness.key(Key::End, Modifiers::NONE);
    harness.type_text("\nlet broken = (");
    std::thread::sleep(SCRIPT_PAUSE);
    harness.frames(3);
    assert_eq!(source(&harness), before);
    assert!(harness.page_text("script-check").contains("Line "), "the diagnostic names the line");

    // Fixing it applies after a pause, as one undo step.
    for _ in 0.."\nlet broken = (".len() {
        harness.key(Key::Backspace, Modifiers::NONE);
    }
    harness.type_text("\n# tuned");
    std::thread::sleep(SCRIPT_PAUSE);
    harness.frames(3);
    harness.settle();
    assert!(source(&harness).contains("# tuned\n"), "{}", source(&harness));
    harness.assert_built();

    // The source is drawn under the page; once it is at its end, the wheel over it scrolls the inspector around it.
    let source_top = harness.expect_rect("script-source").top();
    harness.frame(vec![
        Event::PointerMoved(editor.left_top() + vec2(60.0, 30.0)),
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -400.0),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        },
    ]);
    harness.frames(10);
    assert!(harness.expect_rect("script-source").top() < source_top, "the inspector scrolled");

    // The script's own parameters have controls; values never recompile.
    assert!(harness.has("script:stripes"), "the stripes parameter has a control");
    harness.tool.editor.session.set_param(&script, "values", ParamValue::from("{\"stripes\":6}"), true);
    harness.settle();
    harness.assert_built();
}

#[test]
fn channels_show_flat_and_settings_rebuild() {
    let Some(mut harness) = Harness::showing("Old Brick") else { return };
    harness.click_named("channel:Rough");
    harness.settle();
    harness.capture("roughness");
    assert_eq!(harness.tool.editor.preview.mode(), PreviewMode::Flat);
    assert_eq!(harness.tool.editor.preview.channel(), MapChannel::Roughness);

    // Changing the seed is one undo step and rebuilds every node.
    harness.tool.editor.session.change_settings("Change material settings", |settings| settings.seed = 7);
    harness.settle();
    let built = format!("Built {} nodes", harness.counts().0);
    assert!(harness.tool.editor.status.starts_with(&built), "{}", harness.tool.editor.status);
    harness.key(Key::Z, Modifiers::COMMAND);
    harness.settle();
    assert_eq!(harness.tool.editor.session.settings().seed, 0);
}

#[test]
fn files_open_save_and_recover() {
    let folder = Folder::new("files");
    let storage = || Some(Storage::in_directory(folder.0.join("storage")));
    let Some(mut harness) = Harness::new(MaterialLab::with_storage(ToolHosting::Standalone, storage())) else { return };

    // Saving where a dialog said makes later saves write in place.
    let path = folder.0.join("paint.materiallab");
    harness.tool.editor.session.change_settings("Change material settings", |settings| settings.seed = 3);
    std::fs::write(&path, serialize(harness.tool.editor.session.document())).unwrap();
    harness.tool.saving = Some(serialize(harness.tool.editor.session.document()));
    harness.tool.take_file(DocumentFile::Saved(path.display().to_string()));
    assert!(!harness.tool.editor.session.is_dirty());
    harness.tool.editor.session.change_settings("Change material settings", |settings| settings.seed = 4);
    harness.frames(2);
    harness.key(Key::S, Modifiers::COMMAND);
    assert!(!harness.tool.editor.session.is_dirty());
    let saved = std::fs::read_to_string(&path).unwrap();
    assert_eq!(saved, serialize(harness.tool.editor.session.document()));

    // Unsaved work comes back next session, and only then.
    let fresh = MaterialLab::with_storage(ToolHosting::Standalone, storage());
    assert!(!fresh.editor.session.is_dirty());
    harness.tool.editor.session.change_settings("Change material settings", |settings| settings.seed = 5);
    harness.frames(1);
    std::thread::sleep(Duration::from_millis(1100));
    harness.frames(1);
    let recovered = MaterialLab::with_storage(ToolHosting::Standalone, storage());
    assert!(recovered.editor.session.is_dirty());
    assert_eq!(recovered.editor.session.settings().seed, 5);

    // Opening another document asks about the unsaved one; an import reports what differs and forgets the file it
    // came from, so Save can't write over it.
    harness.tool.request(Replacement::Open(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(MATERIALGEN_BRICKS)));
    harness.frames(2);
    harness.click_named("unsaved-discard");
    harness.settle();
    assert_eq!(harness.tool.editor.name(), "Bricks");
    assert_eq!(harness.tool.file, None);
    assert!(harness.tool.editor.import_report.is_some());
    harness.capture("import");
    harness.click_named("close-import");
    assert!(!harness.tool.editor.import_report.is_some());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
}

#[test]
fn exports_pack_files_the_engine_reads_and_join_form_instances() {
    let Some(mut harness) = Harness::showing("Old Brick") else { return };
    harness.tool.editor.session.change_settings("Change material settings", |settings| settings.resolution = 256);
    harness.settle();

    harness.key(Key::E, Modifiers::COMMAND);
    assert!(harness.has("export-zip") && harness.has("export-instance"));
    harness.tool.editor.start_export(ExportTarget::Archive);
    let ExportOutcome::Save(request) = finish_export(&mut harness) else { panic!("the export built no ZIP") };
    assert_eq!(request.suggested_name, "old-brick.zip");
    let FileContents::Binary(archive) = request.contents else { panic!("a ZIP is binary") };
    harness.frames(2);
    harness.capture("export");
    let entries = read_zip(&archive).unwrap();
    let entry = |name: &str| entries.iter().find(|entry| entry.name == name).unwrap_or_else(|| panic!("no {name}"));
    entry("old-brick/old-brick.material.json");
    entry("old-brick/maps/old-brick_height.png");
    let swatch = std::str::from_utf8(&entry("old-brick/old-brick.forminst").data).unwrap();
    compile_instance(swatch);

    // Adding to an instance keeps what it had, and gives its script the material.
    let folder = Folder::new("instance");
    let courtyard = folder.0.join("courtyard.forminst");
    std::fs::write(&courtyard, json!({"version": 2, "name": "Courtyard", "source": ""}).to_string()).unwrap();
    harness.tool.editor.start_export(ExportTarget::Instance(courtyard.clone()));
    harness.settle();
    let notice = harness.tool.editor.notice.clone().expect("the export finished");
    assert!(!notice.warning && notice.text.starts_with("Added Old_Brick to courtyard.forminst"), "{}", notice.text);
    let text = std::fs::read_to_string(&courtyard).unwrap();
    compile_instance(&text);
    let document: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(document["name"], "Courtyard");
    assert_eq!(document["materials"][1]["name"], "Old_Brick");
}

/// Compile a FORM instance's text as the engine would.
fn compile_instance(text: &str) {
    joy_engine::form::FormInstance::read(text).expect("the text is a FORM instance");
    let document: Value = serde_json::from_str(text).unwrap();
    let overrides = document.get("overrides").cloned().unwrap_or_else(|| json!({}));
    let source = document["source"].as_str().unwrap();
    let compiled = joy_engine::form::compile(source, &overrides, Some(&document["materials"]));
    assert!(compiled.is_ok(), "FORM rejects the instance: {:?}", compiled.err());
}

#[test]
fn a_hosted_tool_refuses_what_it_could_not_save_back() {
    let mut tool = MaterialLab::with_storage(
        ToolHosting::Hosted {
            area: egui::Rect::NOTHING,
        },
        None,
    );
    let before = tool.save_document("new.materiallab").unwrap();
    let joymat = include_str!("../tests/fixtures/bricks.joymat");
    for (name, contents) in [("bricks.materiallab", joymat), ("broken.materiallab", "{")] {
        let document = ToolDocument {
            name: name.into(),
            contents: contents.into(),
            path: name.into(),
        };
        assert!(tool.open_document(document).is_err(), "{name} opened");
    }
    assert_eq!(tool.save_document("new.materiallab").unwrap(), before, "the open document stays");
    assert!(!tool.has_unsaved_changes());
}

/// Every example builds without errors; with a capture folder, each leaves a picture.
#[test]
fn every_example_builds() {
    let Some(mut harness) = Harness::new(MaterialLab::with_storage(ToolHosting::Standalone, None)) else { return };
    for example in &EXAMPLES {
        harness.tool.replace(Replacement::Example(example));
        harness.settle();
        harness.assert_built();
        harness.capture(&format!("example-{}", example.file));
    }
}
