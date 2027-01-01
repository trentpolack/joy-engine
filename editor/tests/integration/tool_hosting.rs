// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Hosting authoring tools as tabs through `AuthoringTool`, against a small test tool: tools start with the shared
//! renderer, open documents, draw in the tab area, receive phases only while active, re-apply settings when activated,
//! save through the workspace, and fall back to a repair view when they reject a document.

use std::cell::RefCell;
use std::rc::Rc;

use joy_editor::workspace::main::TabContent;
use joy_editor::workspace::tool_bridge::ToolRegistry;
use joy_engine::development::{
    AuthoringTool,
    ToolDocument,
    ToolHosting,
    ToolPreviewState,
};
use joy_engine::egui;
use joy_engine::runtime::{
    App,
    AppResult,
    Frame,
    RenderTarget,
    StartContext,
};

use crate::support::{
    Driver,
    TempFolder,
    editor,
    level_text,
    ui_shell,
};

/// What one test tool instance observed.
#[derive(Debug, Default)]
pub struct StubState {
    pub starts: u32,
    pub activations: u32,
    pub frames: u32,
    pub renders: u32,
    pub uis: u32,
    pub hosting: Option<egui::Rect>,
    pub button: Option<egui::Rect>,
    pub text: String,
    pub saved: String,
    pub opened: Vec<String>,
}

/// A minimal authoring tool: holds the document text and appends to it from a button in its tab area.
pub struct StubTool {
    pub state: Rc<RefCell<StubState>>,
}

impl App for StubTool {
    fn start(&mut self, _context: &mut StartContext<'_>) -> AppResult {
        self.state.borrow_mut().starts += 1;
        Ok(())
    }

    fn simulation(&mut self, _frame: &mut Frame<'_>) -> AppResult {
        self.state.borrow_mut().frames += 1;
        Ok(())
    }

    fn render(&mut self, _frame: &mut Frame<'_>, _target: &mut RenderTarget<'_>) -> AppResult {
        self.state.borrow_mut().renders += 1;
        Ok(())
    }

    fn ui(&mut self, context: &egui::Context, _frame: &mut Frame<'_>) {
        let mut state = self.state.borrow_mut();
        state.uis += 1;
        let Some(area) = state.hosting else {
            return;
        };
        let text = state.text.clone();
        let button = egui::Area::new(egui::Id::new("stub-tool"))
            .fixed_pos(area.min + egui::vec2(20.0, 20.0))
            .show(context, |ui| {
                ui.label(format!("STUB TOOL · {text}"));
                ui.button("Append")
            })
            .inner;
        state.button = Some(button.rect);
        if button.clicked() {
            state.text.push_str(" edited");
        }
    }
}

impl AuthoringTool for StubTool {
    fn tool_name(&self) -> &'static str {
        "STUB TOOL"
    }

    fn document_extensions(&self) -> &'static [&'static str] {
        &["form", "forminst", "joyfx"]
    }

    fn open_document(&mut self, document: ToolDocument) -> Result<(), String> {
        if document.contents.contains("INVALID") {
            return Err("Stub cannot read this document.".to_owned());
        }
        let mut state = self.state.borrow_mut();
        state.opened.push(document.name);
        state.text = document.contents.clone();
        state.saved = document.contents;
        Ok(())
    }

    fn save_document(&mut self, _name: &str) -> Result<String, String> {
        Ok(self.state.borrow().text.clone())
    }

    fn has_unsaved_changes(&self) -> bool {
        let state = self.state.borrow();
        state.text != state.saved
    }

    fn mark_saved(&mut self) {
        let mut state = self.state.borrow_mut();
        state.saved = state.text.clone();
    }

    fn set_hosting(&mut self, hosting: ToolHosting) {
        if let ToolHosting::Hosted {
            area,
        } = hosting
        {
            self.state.borrow_mut().hosting = Some(area);
        }
    }

    fn activated(&mut self, _context: &mut StartContext<'_>) {
        self.state.borrow_mut().activations += 1;
    }
}

/// Every stub instance's shared state, in creation order.
pub type StubInstances = Rc<RefCell<Vec<Rc<RefCell<StubState>>>>>;

/// A registry with the test tool; `instances` collects every created instance's state (the first is the probe).
pub fn stub_tools() -> (ToolRegistry, StubInstances) {
    let instances: StubInstances = Rc::default();
    let created = instances.clone();
    let mut tools = ToolRegistry::new();
    tools.register(move || {
        let state = Rc::new(RefCell::new(StubState::default()));
        created.borrow_mut().push(state.clone());
        Box::new(StubTool {
            state,
        })
    });
    (tools, instances)
}

fn workspace_with_tools() -> TempFolder {
    let workspace = TempFolder::new("hosting");
    workspace.project("demo", "Demo", &[]);
    workspace.write(
        "projects/demo/assets/tower.forminst",
        "{\"version\": 2, \"name\": \"Tower\", \"source\": \"output(\\\"Tower\\\", box(1, 1, 1))\"}\n",
    );
    workspace.write("projects/demo/assets/spark.joyfx", "{\"name\": \"spark\"}\n");
    workspace.write("projects/demo/assets/broken.forminst", "INVALID\n");
    workspace.write("projects/demo/assets/track.joylevel", &level_text("Track"));
    workspace
}

#[test]
fn hosted_tools_start_open_draw_in_the_tab_and_suspend_while_inactive() {
    let Some(shell) = ui_shell() else {
        return;
    };
    let workspace = workspace_with_tools();
    let (tools, instances) = stub_tools();
    let mut driver = Driver::start(shell, editor(&workspace.root, None, tools, Some("demo")));
    assert_eq!(driver.editor.workspace().tool_names(), ["STUB TOOL"]);

    driver.click("row:assets/tower.forminst");
    let tower = instances.borrow().last().cloned().unwrap();
    {
        let state = tower.borrow();
        assert_eq!(state.starts, 1, "the tool started once with the shared renderer");
        assert_eq!(state.opened, ["tower.forminst"]);
        assert!(state.activations >= 1, "activation re-applies renderer settings");
        assert!(state.frames > 0 && state.renders > 0 && state.uis > 0);
        let area = state.hosting.expect("hosted area");
        let document = driver.editor.view().document_rect;
        assert_eq!(area, document, "the tool draws in the tab area");
        assert!(area.min.x >= 160.0 && area.min.y > 52.0, "the tab area leaves the editor chrome visible");
    }

    driver.click("row:assets/spark.joyfx");
    let spark = instances.borrow().last().cloned().unwrap();
    let suspended = tower.borrow().frames;
    let activations = tower.borrow().activations;
    driver.frames(5);
    assert_eq!(tower.borrow().frames, suspended, "inactive tabs receive no phases");
    assert!(spark.borrow().frames >= 5);

    driver.click("tab:assets/tower.forminst");
    assert!(tower.borrow().activations > activations, "returning to a tab activates it again");
    assert!(tower.borrow().frames > suspended);
    assert_eq!(tower.borrow().starts, 1, "tabs keep their tool and state");
    driver.capture("hosting-stub-tool");
}

#[test]
fn hosted_edits_save_through_the_workspace_and_rejected_documents_open_for_repair() {
    let Some(shell) = ui_shell() else {
        return;
    };
    let workspace = workspace_with_tools();
    let (tools, instances) = stub_tools();
    let mut driver = Driver::start(shell, editor(&workspace.root, None, tools, Some("demo")));
    driver.click("row:assets/tower.forminst");
    let tower = instances.borrow().last().cloned().unwrap();

    // The tool's own button, inside its tab area, receives the click.
    let area = tower.borrow().hosting.unwrap();
    let button = tower.borrow().button.unwrap();
    assert!(area.contains_rect(button), "the tool draws inside its tab area");
    driver.click_at(joy_engine::math::Vec2::new(button.center().x, button.center().y));
    assert!(tower.borrow().text.ends_with(" edited"), "the hosted tool's button receives synthetic clicks");
    assert!(driver.editor.workspace().active_tab().unwrap().dirty());
    driver.press("KeyS", egui::Modifiers::COMMAND);
    assert!(
        workspace.read("projects/demo/assets/tower.forminst").ends_with(" edited"),
        "Save writes the tool's document"
    );
    assert!(!driver.editor.workspace().active_tab().unwrap().dirty(), "Save marks the tool saved");
    assert_eq!(driver.status(), "Saved assets/tower.forminst");

    // A document the tool rejects opens as editable source; saving a fix reopens the tool.
    driver.click("row:assets/broken.forminst");
    assert!(driver.has("repair:assets/broken.forminst"), "{:?}", driver.editor.view().controls.names());
    assert!(driver.status().contains("Stub cannot read this document."));
    {
        let tab = driver.editor.workspace_mut().tab_mut("assets/broken.forminst").unwrap();
        let TabContent::Source(view) = &mut tab.content else { panic!("repair view") };
        view.text = "FIXED\n".to_owned();
        tab.document.edit("FIXED\n");
    }
    driver.press("KeyS", egui::Modifiers::COMMAND);
    driver.frames(2);
    assert_eq!(workspace.read("projects/demo/assets/broken.forminst"), "FIXED\n");
    let tab = driver.editor.workspace().tab("assets/broken.forminst").unwrap();
    assert!(matches!(tab.content, TabContent::Tool(_)), "the repaired document reopens in its tool");
    assert_eq!(instances.borrow().last().unwrap().borrow().text, "FIXED\n");
}

#[test]
fn formats_without_a_tool_open_as_editable_source() {
    let Some(shell) = ui_shell() else {
        return;
    };
    let workspace = workspace_with_tools();
    let mut driver = Driver::start(shell, editor(&workspace.root, None, ToolRegistry::new(), Some("demo")));
    driver.click("row:assets/spark.joyfx");
    let tab = driver.editor.workspace().active_tab().unwrap();
    assert!(
        matches!(&tab.content, TabContent::Source(view) if view.message.as_deref().is_some_and(|message| message.contains("No tool for .joyfx")))
    );
    assert!(driver.has("repair:assets/spark.joyfx"));
}

#[test]
fn form_editor_opens_form_documents_as_a_hosted_tab() {
    let Some(shell) = ui_shell() else {
        return;
    };
    let workspace = TempFolder::new("form-editor");
    workspace.project("demo", "Demo", &[]);
    let script = "project meta(name=\"Pillar\")\nparam height = 2 meta(min=0.5, max=5, step=0.1)\noutput(\"Pillar\", translate(box(1, height, 1), vector(0, height*0.5, 0)))\n";
    workspace.write("projects/demo/assets/pillar.form", script);
    let mut tools = ToolRegistry::new();
    tools.register(|| {
        Box::new(form_editor::FormEditor::with_storage(
            ToolHosting::Hosted {
                area: egui::Rect::NOTHING,
            },
            None,
        ))
    });
    let mut driver = Driver::start(shell, editor(&workspace.root, None, tools, Some("demo")));
    assert_eq!(driver.editor.workspace().tool_names(), ["FORM EDITOR"]);

    driver.click("row:assets/pillar.form");
    driver.frames(10);
    let document = driver.editor.view().document_rect;
    let tab = driver.editor.workspace().active_tab().unwrap();
    let TabContent::Tool(tool) = &tab.content else {
        panic!("FORM EDITOR tab, found a repair view: {}", driver.status())
    };
    assert_eq!(tool.tool_name(), "FORM EDITOR");
    assert!(tool.started());
    assert_eq!(tool.area(), Some(document), "FORM EDITOR draws in the tab area");
    assert!(!tab.dirty(), "opening a document leaves it clean");
    driver.capture("form-editor-tab");

    // Saving writes FORM EDITOR's own serialization of the document back through the workspace.
    driver.press("KeyS", egui::Modifiers::COMMAND);
    assert!(
        workspace
            .read("projects/demo/assets/pillar.form")
            .contains("output(\"Pillar\", translate(box(1, height, 1), vector(0, height*0.5, 0)))")
    );
    driver.click("close:assets/pillar.form");
    assert!(driver.editor.workspace().tabs().is_empty());
}

#[test]
fn joyfx_editor_opens_effects_as_a_hosted_tab_beside_form_editor() {
    let Some(shell) = ui_shell() else {
        return;
    };
    let workspace = TempFolder::new("joyfx-editor");
    workspace.project("demo", "Demo", &[]);
    workspace.write("projects/demo/assets/spark.joyfx", &crate::level_editor::spark_effect());
    workspace
        .write("projects/demo/assets/pillar.form", "output(\"Pillar\", translate(box(1, 1, 1), vector(0, 0.5, 0)))\n");
    let mut tools = ToolRegistry::new();
    tools.register(|| {
        Box::new(form_editor::FormEditor::with_storage(
            ToolHosting::Hosted {
                area: egui::Rect::NOTHING,
            },
            None,
        ))
    });
    tools.register(|| Box::new(joyfx_editor::JoyfxEditorTool::with_storage(None)));
    let mut driver = Driver::start(shell, editor(&workspace.root, None, tools, Some("demo")));
    assert_eq!(driver.editor.workspace().tool_names(), ["FORM EDITOR", "JOYFX EDITOR"]);

    driver.click("row:assets/spark.joyfx");
    driver.frames(10);
    let document = driver.editor.view().document_rect;
    {
        let tab = driver.editor.workspace().active_tab().unwrap();
        let TabContent::Tool(tool) = &tab.content else {
            panic!("JOYFX EDITOR tab, found a repair view: {}", driver.status())
        };
        assert_eq!(tool.tool_name(), "JOYFX EDITOR");
        assert!(tool.started() && tool.area() == Some(document), "JOYFX EDITOR draws in the tab area");
        assert!(!tab.dirty(), "opening an effect leaves it clean");
    }
    // The tool's Apply/Live controls and preview state sit in the host toolbar.
    assert!(driver.editor.control("tool-preview-state").is_some(), "JOYFX EDITOR reports its preview state");
    driver.capture("joyfx-editor-tab");

    // Both tool editors keep their own tabs; switching suspends one and resumes the other.
    driver.click("row:assets/pillar.form");
    driver.frames(4);
    assert_eq!(driver.editor.workspace().tabs().len(), 2);
    driver.click("tab:assets/spark.joyfx");
    driver.frames(2);
    let tab = driver.editor.workspace().active_tab().unwrap();
    assert!(matches!(&tab.content, TabContent::Tool(tool) if tool.tool_name() == "JOYFX EDITOR"));
    driver.press("KeyS", egui::Modifiers::COMMAND);
    let saved = workspace.read("projects/demo/assets/spark.joyfx");
    assert!(joy_engine::particles::parse_particle_effect(&saved).is_ok(), "JOYFX EDITOR saves a valid effect: {saved}");
}

#[test]
fn material_lab_edits_and_saves_materials_as_a_hosted_tab() {
    let Some(shell) = ui_shell() else {
        return;
    };
    let workspace = TempFolder::new("material-lab");
    workspace.project("demo", "Demo", &[]);
    let original = material_lab::starter_document_text("Slab");
    workspace.write("projects/demo/assets/slab.materiallab", &original);
    let mut tools = ToolRegistry::new();
    tools.register(|| {
        Box::new(material_lab::MaterialLab::with_storage(
            ToolHosting::Hosted {
                area: egui::Rect::NOTHING,
            },
            None,
        ))
    });
    let mut driver = Driver::start(shell, editor(&workspace.root, None, tools, Some("demo")));

    // Opening a material builds it in the tab and leaves it clean.
    driver.click("row:assets/slab.materiallab");
    let preview_state = |driver: &Driver| {
        let tab = driver.editor.workspace().active_tab().unwrap();
        let TabContent::Tool(tool) = &tab.content else {
            panic!("MATERIAL LAB tab, found a repair view: {}", driver.status())
        };
        assert_eq!(tool.tool_name(), "MATERIAL LAB");
        tool.preview_state()
    };
    let start = std::time::Instant::now();
    while preview_state(&driver) != Some(ToolPreviewState::Current) {
        assert!(start.elapsed() < std::time::Duration::from_secs(120), "the material didn't finish building");
        std::thread::sleep(std::time::Duration::from_millis(20));
        driver.frames(1);
    }
    driver.frames(4);
    assert!(!driver.editor.workspace().active_tab().unwrap().dirty(), "opening a material leaves it clean");
    driver.capture("material-lab-tab");

    // An edit reaches the host, and Save writes what the tool has.
    let document = driver.editor.view().document_rect;
    driver.click_at(joy_engine::math::Vec2::new(document.left() + 300.0, document.bottom() - 90.0));
    driver.press("KeyA", egui::Modifiers::COMMAND);
    driver.press("Delete", egui::Modifiers::NONE);
    assert!(driver.editor.workspace().active_tab().unwrap().dirty(), "the edit reaches the host");
    driver.press("KeyS", egui::Modifiers::COMMAND);
    assert!(!driver.editor.workspace().active_tab().unwrap().dirty(), "{}", driver.status());
    let saved = workspace.read("projects/demo/assets/slab.materiallab");
    assert!(saved != original && saved.contains("\"name\": \"Slab\""), "{saved}");
}
