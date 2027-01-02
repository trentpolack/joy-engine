// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The tool's main flows, driven through its page on a headless shell. They need a GPU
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
use joy_engine::game_ui::{
    PageButton,
    PageModifiers,
};
use joy_engine::math::{
    Rect,
    Vec2,
};
use joy_engine::node_graph::io::read_zip;
use joy_engine::node_graph::{
    ParamValue,
    PortRef,
};
use joy_engine::{
    HeadlessOptions,
    PageDriver,
};
use serde_json::{
    Value,
    json,
};
use std::ops::{
    Deref,
    DerefMut,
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

/// The started tool in a window of its own, driven through its page.
struct Harness(PageDriver<MaterialLab>);

impl Deref for Harness {
    type Target = PageDriver<MaterialLab>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for Harness {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl Harness {
    /// The tool as it starts, or `None` (with a note) without an adapter.
    fn new(mut tool: MaterialLab) -> Option<Self> {
        let options = HeadlessOptions {
            width: WIDTH,
            height: HEIGHT,
            ..HeadlessOptions::default()
        };
        tool.editor.evaluation_limit = Some(EVALUATION_LIMIT);
        let mut harness = Harness(PageDriver::start(options, tool)?);
        harness.build();
        Some(harness)
    }

    /// The tool showing `example`, keeping nothing between sessions.
    fn showing(example: &str) -> Option<Self> {
        let mut tool = MaterialLab::with_storage(ToolHosting::Standalone, None);
        tool.replace(Replacement::Example(example_named(example)));
        Self::new(tool)
    }

    /// Run frames until evaluation, the preview, and any export are done and drawn.
    fn build(&mut self) {
        self.frames(1);
        let start = Instant::now();
        while self.app.editor.is_building() || self.app.editor.export.is_busy() {
            assert!(start.elapsed() < BUILD_TIMEOUT, "the material didn't finish building");
            std::thread::sleep(Duration::from_millis(20));
            self.frames(1);
        }
        self.settle();
    }

    /// Where the control called `name` is. Panics when it does not show.
    fn expect_rect(&mut self, name: &str) -> Rect {
        self.rect(name).unwrap_or_else(|| panic!("nothing on the page is named {name:?}"))
    }

    /// Keep a screenshot of a page without problems, once dialogs have faded in.
    fn review(&mut self, name: &str) {
        self.frames(12);
        let problems = self.page().problems();
        assert!(problems.is_empty(), "{name}: {problems:?}");
        self.capture(&format!("material-lab-{name}"));
    }

    fn node_of_type(&self, kind: &str) -> String {
        let graph = self.app.editor.session.graph();
        graph.nodes.iter().find(|node| node.node_type == kind).expect("the node exists").id.clone()
    }

    fn port(&self, node: &str, port: &str, side: PortSide) -> Vec2 {
        let editor = &self.app.editor;
        editor.canvas.port_screen_pos(&editor.session, &PortRef::new(node, port), side).expect("the port is drawn")
    }

    fn counts(&self) -> (usize, usize) {
        let graph = self.app.editor.session.graph();
        (graph.nodes.len(), graph.edges.len())
    }

    fn assert_built(&self) {
        let editor = &self.app.editor;
        assert_eq!(editor.host.gallery.error_count(), 0, "{}", editor.status);
        assert!(editor.status.starts_with("Built "), "{}", editor.status);
        assert_eq!(editor.preview.error(), None);
    }
}

fn example_named(name: &str) -> &'static Example {
    EXAMPLES.iter().find(|example| example.name() == name).expect("the example exists")
}

/// What the export dialog produced, taken before a native save dialog would open.
fn finish_export(harness: &mut Harness) -> ExportOutcome {
    loop {
        if let Some(outcome) = harness.app.editor.export.poll() {
            return outcome;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_first_session_shows_an_example_built_and_lit() {
    let Some(mut harness) = Harness::new(MaterialLab::with_storage(ToolHosting::Standalone, None)) else { return };
    harness.review("workbench");
    harness.assert_built();
    let editor = &harness.app.editor;
    assert_eq!(editor.name(), "Painted Metal");
    assert!(editor.status.ends_with(" at 128²"), "{}", editor.status);
    for node in &editor.session.graph().nodes {
        assert!(editor.host.gallery.has_thumbnail(&node.id), "{} has no thumbnail", node.id);
    }
    for name in ["node-search", "material-name", "follow-selection", "channel:Rough"] {
        assert!(harness.is_shown(name), "{name} is missing");
    }

    // The preview draws under the panels: a lit ball, not the background on its own.
    let view = harness.expect_rect("preview-viewport");
    let corner = Vec2::new(view.min.x + 6.0, view.max.y - 40.0);
    assert_ne!(harness.pixel(corner), harness.pixel(view.center()));

    // An untouched document closes without a question.
    assert!(harness.app.close_requested());
    harness.frames(1);
}

#[test]
fn layers_edit_delete_undo_and_wire_in_through_the_graph() {
    let Some(mut harness) = Harness::showing("Painted Metal") else { return };
    assert_eq!(harness.counts(), (6, 5));

    // Select a layer: the inspector and the preview follow it.
    let rust = harness.node_of_type(node_type::LAYER_RUST);
    let at = harness.app.editor.canvas.node_screen_rect(&rust).unwrap().center();
    harness.click_at(at);
    harness.build();
    assert!(harness.app.editor.session.is_selected(&rust));
    assert!(harness.is_shown("param:amount"));
    assert_eq!(harness.app.editor.session.preview_node(), Some(rust.as_str()));

    // Delete (with the graph focused), then undo.
    harness.press("Delete", PageModifiers::NONE);
    assert_eq!(harness.counts(), (5, 3));
    harness.command("KeyZ");
    assert_eq!(harness.counts(), (6, 5));

    // Quick-add a Wetness layer, then wire it in between Dirt and the output.
    let graph = harness.expect_rect("graph-canvas");
    harness.click_button(graph.min + Vec2::new(60.0, 90.0), PageButton::Secondary);
    assert!(harness.app.editor.canvas.is_quick_add_open());
    harness.review("quick-add");
    harness.type_text("wetness");
    harness.press("Enter", PageModifiers::NONE);
    assert_eq!(harness.counts(), (7, 5));
    let wetness = harness.node_of_type(node_type::LAYER_WETNESS);
    let dirt = harness.node_of_type(node_type::LAYER_DIRT);
    let output = harness.node_of_type(node_type::OUTPUT);
    for (from, to) in [(&dirt, &wetness), (&wetness, &output)] {
        let from = harness.port(from, port::OUT, PortSide::Output);
        let to = harness.port(to, port::MATERIAL, PortSide::Input);
        harness.drag(from, to, PageButton::Primary);
    }
    assert_eq!(harness.counts(), (7, 6), "the output's wire was replaced, not added to");
    let feeding = harness.app.editor.session.graph().input_edge(&output, port::MATERIAL);
    assert_eq!(feeding.map(|edge| edge.from.node.clone()), Some(wetness));
    harness.build();
    harness.assert_built();

    // Edits are unsaved work, so closing asks first, and discarding them closes.
    assert!(!harness.app.close_requested());
    harness.frames(2);
    harness.click("unsaved-cancel");
    assert!(harness.app.editor.session.is_dirty());
    assert!(!harness.app.close_requested());
    harness.frames(2);
    harness.review("unsaved");
    harness.click("unsaved-discard");
    assert!(harness.app.exiting);
}

/// The library and the inspector are on the page, and the graph under it has to hear of their edits, but not of typing.
#[test]
fn page_panels_add_and_edit_nodes_without_typing_into_the_graph() {
    let Some(mut harness) = Harness::showing("Old Brick") else { return };
    let (nodes, edges) = harness.counts();
    let output = harness.node_of_type(node_type::OUTPUT);
    let at = harness.app.editor.canvas.node_screen_rect(&output).unwrap().center();
    harness.click_at(at);
    assert!(harness.app.editor.session.is_selected(&output));

    // Keys typed into a field stay there, though the graph has a selection to delete.
    harness.click("node-search");
    harness.type_text("curves");
    harness.press("Backspace", PageModifiers::NONE);
    harness.press("Delete", PageModifiers::NONE);
    assert_eq!(harness.counts(), (nodes, edges));

    // A node dragged out of the library lands where it is dropped.
    let drop = harness.expect_rect("graph-canvas").min + Vec2::new(120.0, 120.0);
    let row = harness.center(&format!("node:{}", node_type::CURVE));
    harness.drag(row, drop, PageButton::Primary);
    harness.build();
    assert_eq!(harness.counts(), (nodes + 1, edges));
    let curve = harness.node_of_type(node_type::CURVE);
    assert!(harness.app.editor.canvas.node_screen_rect(&curve).unwrap().expand(4.0).contains(drop));

    // A press on its curve adds a point, and undo works from the page too.
    let points = |harness: &Harness| {
        let graph = harness.app.editor.session.graph();
        format!("{:?}", graph.node(&curve).unwrap().params.get("curve"))
    };
    let before = points(&harness);
    let plot = harness.expect_rect("param:curve:plot").center();
    harness.click_at(plot);
    assert_ne!(points(&harness), before);
    harness.command("KeyZ");
    assert_eq!(points(&harness), before);
    harness.review("curve");

    // Nor do keys reach it under a dialog.
    let selected = harness.app.editor.canvas.node_screen_rect(&curve).unwrap().center();
    harness.click_at(selected);
    harness.click("shortcuts");
    harness.hover(selected);
    harness.press("Delete", PageModifiers::NONE);
    assert_eq!(harness.counts(), (nodes + 1, edges));
}

#[test]
fn script_edits_apply_after_checking_and_errors_show() {
    let Some(mut harness) = Harness::showing("FORM Wrangle") else { return };
    let script = harness.node_of_type(node_type::SCRIPT_MATERIAL);
    harness.app.editor.session.select([script.clone()], false);
    harness.build();
    harness.review("script");
    let source = |harness: &Harness| {
        let node = harness.app.editor.session.graph().node(&script).unwrap();
        node.params["script"].as_str().unwrap().to_owned()
    };
    let before = source(&harness);

    // A broken script never reaches the node; a line under the editor says why.
    let editor = harness.expect_rect("script-source");
    harness.click_at(editor.min + Vec2::new(60.0, 30.0));
    harness.press("End", PageModifiers::NONE);
    harness.type_text("\nlet broken = (");
    std::thread::sleep(SCRIPT_PAUSE);
    harness.frames(3);
    assert_eq!(source(&harness), before);
    assert!(harness.text("script-check").contains("Line "), "the diagnostic names the line");

    // Fixing it applies after a pause, as one undo step.
    for _ in 0.."\nlet broken = (".len() {
        harness.press("Backspace", PageModifiers::NONE);
    }
    harness.type_text("\n# tuned");
    std::thread::sleep(SCRIPT_PAUSE);
    harness.frames(3);
    harness.build();
    assert!(source(&harness).contains("# tuned\n"), "{}", source(&harness));
    harness.assert_built();

    // Once the source is at its end, the wheel over it scrolls the inspector around it.
    let source_top = harness.expect_rect("script-source").min.y;
    harness.scroll(editor.min + Vec2::new(60.0, 30.0), Vec2::new(0.0, 400.0));
    harness.frames(10);
    assert!(harness.expect_rect("script-source").min.y < source_top, "the inspector scrolled");

    // The script's own parameters have controls; values never recompile.
    assert!(harness.is_shown("script:stripes"), "the stripes parameter has a control");
    harness.app.editor.session.set_param(&script, "values", ParamValue::from("{\"stripes\":6}"), true);
    harness.build();
    harness.assert_built();
}

#[test]
fn channels_show_flat_and_settings_rebuild() {
    let Some(mut harness) = Harness::showing("Old Brick") else { return };
    harness.click("channel:Rough");
    harness.build();
    harness.review("roughness");
    assert_eq!(harness.app.editor.preview.mode(), PreviewMode::Flat);
    assert_eq!(harness.app.editor.preview.channel(), MapChannel::Roughness);

    // Changing the seed is one undo step and rebuilds every node.
    harness.app.editor.session.change_settings("Change material settings", |settings| settings.seed = 7);
    harness.build();
    let built = format!("Built {} nodes", harness.counts().0);
    assert!(harness.app.editor.status.starts_with(&built), "{}", harness.app.editor.status);
    harness.command("KeyZ");
    harness.build();
    assert_eq!(harness.app.editor.session.settings().seed, 0);
}

#[test]
fn files_open_save_and_recover() {
    let folder = Folder::new("files");
    let storage = || Some(Storage::in_directory(folder.0.join("storage")));
    let Some(mut harness) = Harness::new(MaterialLab::with_storage(ToolHosting::Standalone, storage())) else { return };

    // Saving where a dialog said makes later saves write in place.
    let path = folder.0.join("paint.materiallab");
    harness.app.editor.session.change_settings("Change material settings", |settings| settings.seed = 3);
    std::fs::write(&path, serialize(harness.app.editor.session.document())).unwrap();
    harness.app.saving = Some(serialize(harness.app.editor.session.document()));
    harness.app.take_file(DocumentFile::Saved(path.display().to_string()));
    assert!(!harness.app.editor.session.is_dirty());
    harness.app.editor.session.change_settings("Change material settings", |settings| settings.seed = 4);
    harness.frames(2);
    harness.command("KeyS");
    assert!(!harness.app.editor.session.is_dirty());
    let saved = std::fs::read_to_string(&path).unwrap();
    assert_eq!(saved, serialize(harness.app.editor.session.document()));

    // Unsaved work comes back next session, and only then.
    let fresh = MaterialLab::with_storage(ToolHosting::Standalone, storage());
    assert!(!fresh.editor.session.is_dirty());
    harness.app.editor.session.change_settings("Change material settings", |settings| settings.seed = 5);
    harness.frames(1);
    std::thread::sleep(Duration::from_millis(1100));
    harness.frames(1);
    let recovered = MaterialLab::with_storage(ToolHosting::Standalone, storage());
    assert!(recovered.editor.session.is_dirty());
    assert_eq!(recovered.editor.session.settings().seed, 5);

    // Dropping another document on the window asks about the unsaved one; an import reports what differs and forgets
    // the file it came from, so Save can't write over it.
    let bricks = Path::new(env!("CARGO_MANIFEST_DIR")).join(MATERIALGEN_BRICKS);
    let PageDriver {
        shell,
        app,
    } = &mut harness.0;
    shell.drop_file(app, &bricks);
    harness.frames(2);
    harness.click("unsaved-discard");
    harness.build();
    assert_eq!(harness.app.editor.name(), "Bricks");
    assert_eq!(harness.app.file, None);
    assert!(harness.app.editor.import_report.is_some());
    harness.review("import");
    harness.click("close-import");
    assert!(!harness.app.editor.import_report.is_some());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
}

#[test]
fn exports_pack_files_the_engine_reads_and_join_form_instances() {
    let Some(mut harness) = Harness::showing("Old Brick") else { return };
    harness.app.editor.session.change_settings("Change material settings", |settings| settings.resolution = 256);
    harness.build();

    harness.command("KeyE");
    assert!(harness.is_shown("export-zip") && harness.is_shown("export-instance"));
    harness.app.editor.start_export(ExportTarget::Archive);
    let ExportOutcome::Save(request) = finish_export(&mut harness) else { panic!("the export built no ZIP") };
    assert_eq!(request.suggested_name, "old-brick.zip");
    let FileContents::Binary(archive) = request.contents else { panic!("a ZIP is binary") };
    harness.frames(2);
    harness.review("export");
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
    harness.app.editor.start_export(ExportTarget::Instance(courtyard.clone()));
    harness.build();
    let notice = harness.app.editor.notice.clone().expect("the export finished");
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
            area: Rect::NOTHING,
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
        harness.app.replace(Replacement::Example(example));
        harness.build();
        harness.assert_built();
        harness.review(&format!("example-{}", example.file));
    }
}
