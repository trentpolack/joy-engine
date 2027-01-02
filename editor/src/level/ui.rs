// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The level editor's page: the authoring toolbar, the scene outliner, the viewport's overlays (tools, grid, and snap),
//! and the inspector with transforms, the schema-driven component tree, and Advanced Source.
//!
//! The panels are HTML built with the authoring kit's page controls, side by side through its `PanelLayout` (outliner,
//! viewport, inspector, with persisted widths and dividers). The move gizmo lies over the viewport, and its handles are
//! elements, so a press on one drags it instead of orbiting.

use std::collections::HashMap;

use joy_engine::development::page::{
    self,
    Action,
    DialogChoice,
    DraftEvent,
    DraftField,
    EditorPage,
    PageFields,
    PageUi,
    TextField,
    Tone,
    icons,
};
use joy_engine::development::{
    PaneLimits,
    PanelLayout,
    PanelLayoutOptions,
    ScriptEditor,
    ScriptSyntax,
    ViewportActions,
    ViewportInput,
    ViewportShortcut,
    editor_shell::StatusTone,
    lab_values,
    rerolled_seed,
};
use joy_engine::egui::{
    self,
    Key,
    KeyboardShortcut,
    Modifiers,
};
use joy_engine::game_ui::PageEventKind;
use joy_engine::math::Vec2;
use joy_engine::runtime::Storage;
use joy_engine::serde_json::{
    Map,
    Value,
};

use super::constants::{
    DEFAULT_CUSTOM_COMPONENT,
    LevelTool,
};
use super::main::{
    AssetAccess,
    ComponentChoice,
    FieldKey,
    LevelEditor,
    TransformField,
    transform_bounds,
};
use super::property_editor::{
    CustomFieldKind,
    FieldControl,
    PropertyContext,
    PropertyField,
    PropertyGroup,
    PropertyNode,
    PropertyVector,
    add_custom_field,
    append_list_item,
    build_property_tree,
    display_string,
    initial_field_value,
    value_at,
};
use super::viewport::{
    GizmoHandle,
    GizmoLine,
    ViewRegion,
};
use crate::interaction::numeric_controls::{
    NumberBounds,
    display_number,
    format_number,
    json_number,
    parse_number,
    step_number,
};
use crate::interaction::viewport_input::{
    drag_camera,
    orbit_shortcut,
    zoom_camera,
};

/// Grid snap choices in meters offered by the toolbar's Snap menu; zero turns snapping off.
const SNAP_CHOICES: [f32; 6] = [0.0, 0.25, 0.5, 1.0, 2.0, 5.0];
/// Upper reroll bound for a seed without a declared maximum: the nonnegative 31-bit range.
const SEED_FALLBACK_MAXIMUM: f64 = 2_147_483_647.0;
/// Storage key of the level editor's panel widths; stable so saved layouts keep loading.
const PANEL_STORAGE_KEY: &str = "joy-editor-panels-level-v2";
/// The component choice that asks for a name instead of adding a preset.
const CUSTOM_COMPONENT: &str = "custom";
/// What the viewport is called.
const VIEWPORT: &str = "viewport";
/// How wide the gizmo's grips are, in logical pixels: at the tips of its axes, and along them.
const GIZMO_TIP_GRIP: f32 = 18.0;
const GIZMO_SHAFT_GRIP: f32 = 12.0;
/// How far along an axis its second grip is.
const GIZMO_SHAFT_POSITION: f32 = 0.6;
/// What the component source's text area is called.
const COMPONENTS_SOURCE: &str = "components";

/// An inspector edit collected while building and applied afterwards.
#[derive(Clone, Debug, PartialEq)]
enum PropertyAction {
    /// Set the value at a component path.
    Set(Vec<String>, Value),
    /// Remove the property (or component) at a path.
    Remove(Vec<String>),
    /// Open a referenced asset's source.
    Open(String),
}

/// A level dialog awaiting a name.
#[derive(Clone, Debug, PartialEq, Eq)]
enum LevelDialog {
    /// Save As Object: the path beneath `assets/`.
    SaveObject(String),
    /// A custom component's name.
    CustomComponent(String),
}

/// Owns level editor UI state that is not part of the document.
pub struct LevelUi {
    panels: PanelLayout,
    panes: LevelPanes,
}

/// What the panes share, apart from the layout that holds them.
struct LevelPanes {
    dialog: Option<LevelDialog>,
    missing_choice: HashMap<String, String>,
    custom_fields: HashMap<String, (String, CustomFieldKind)>,
    source_editor: ScriptEditor,
    viewport: ViewportInput,
    /// The gizmo handle pressed, and where, until the pointer moves.
    gizmo_press: Option<(GizmoHandle, Vec2)>,
}

impl LevelUi {
    /// Fresh UI state; panel widths persist in `storage`.
    pub fn new(storage: Option<Storage>) -> Self {
        let options = PanelLayoutOptions {
            storage_key: PANEL_STORAGE_KEY.to_owned(),
            left: PaneLimits {
                default_width: 200.0,
                minimum: 160.0,
                maximum: 600.0,
            },
            right: PaneLimits {
                default_width: 310.0,
                minimum: 240.0,
                maximum: 480.0,
            },
            labels: ["Outliner", "Viewport", "Inspector"],
            ..Default::default()
        };
        Self {
            panels: PanelLayout::new(options, storage),
            panes: LevelPanes {
                dialog: None,
                missing_choice: HashMap::new(),
                custom_fields: HashMap::new(),
                source_editor: ScriptEditor::new(ScriptSyntax::json()),
                viewport: ViewportInput::default(),
                gizmo_press: None,
            },
        }
    }

    /// Whether the viewport temporarily fills the editor (viewport-only Maximize).
    pub fn maximized(&self) -> bool {
        self.panels.maximized()
    }

    /// Build the level editor's panes into its tab, reading and creating project content through `access`. The
    /// workspace builds [`build_toolbar`](Self::build_toolbar) in its toolbar, shows
    /// [`status_context`](Self::status_context) in its status bar, and calls [`shortcuts`](Self::shortcuts) once the page
    /// is built.
    pub fn build(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        level: &mut LevelEditor,
        access: &mut dyn AssetAccess,
    ) {
        let mut state = LevelState {
            panes: &mut self.panes,
            level,
            access,
        };
        self.panels.build(
            ui,
            fields,
            &mut state,
            |ui, _, state| outliner(ui, state.level),
            |ui, fields, state| {
                state.panes.viewport(ui, fields, state.level);
                viewport_overlay(ui, fields, state.level);
            },
            |ui, fields, state| state.panes.inspector(ui, fields, state.level, state.access),
        );
        self.panes.dialogs(ui, fields, level, access);
    }

    /// Act on the keys that `page` did not use.
    pub fn shortcuts(&mut self, context: &egui::Context, page: &EditorPage, level: &mut LevelEditor) {
        self.panels.restore_on_escape(context);
        self.panes.shortcuts(context, page.is_typing(), level);
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Toolbar and status
    // -----------------------------------------------------------------------------------------------------------------

    /// The level's authoring actions in the workspace's toolbar: add primitives, place reusable objects, the Select and
    /// Move tools, grid snap, and at the right Focus Viewport and history. Object documents edit one object, so they offer
    /// only the tools.
    pub fn build_toolbar(&mut self, ui: &mut PageUi<'_>, level: &mut LevelEditor, access: &mut dyn AssetAccess) {
        if !level.object_mode() {
            page::menu(ui, "add-primitive", "+ Primitive", |ui| {
                if page::menu_item(ui, "add-box", "Box", "", false) {
                    level.add_primitive(false);
                }
                if page::menu_item(ui, "add-sphere", "Sphere", "", false) {
                    level.add_primitive(true);
                }
                if page::menu_item(ui, "add-light", "Light", "", false) {
                    level.add_light();
                }
                if page::menu_item(ui, "add-empty", "Empty", "", false) {
                    level.add_empty();
                }
            });
            place_asset_menu(ui, level, access);
            ui.class("rule").id("tools-rule").element("span", |_| {});
        }

        if page::toggle(ui, "select-mode", "Select", level.viewport.tool == LevelTool::Select) {
            level.set_tool(LevelTool::Select);
        }
        let moving = Action::new("move-mode", "Move").tone(Tone::Quiet).pressed(level.viewport.tool == LevelTool::Move);
        if moving.tip("Drag a gizmo handle or click the ground to move the selection").clicked(ui) {
            level.set_tool(LevelTool::Move);
        }
        let meters = |spacing: f32| format!("{} m", format_number(f64::from(spacing)));
        let snap = match level.viewport.snap {
            spacing if spacing > 0.0 => format!("Snap {}", meters(spacing)),
            _ => "Snap off".to_owned(),
        };
        page::menu(ui, "snap", &format!("{snap}##snap"), |ui| {
            for choice in SNAP_CHOICES {
                let label = if choice > 0.0 { meters(choice) } else { "Off".to_owned() };
                if page::menu_item(ui, &format!("snap:{choice}"), &label, "", level.viewport.snap == choice) {
                    level.viewport.snap = choice;
                }
            }
        });

        ui.class("spread").id("toolbar-spread").element("div", |_| {});
        page::status(ui, "level-preview-state", "Preview: Current", StatusTone::Good);
        let maximized = self.panels.maximized();
        let label = if maximized { "Restore Panels" } else { "Focus Viewport" };
        if Action::new("focus-viewport", label).pressed(maximized).tip("Show only the viewport").clicked(ui) {
            self.panels.set_maximized(!maximized);
        }
        self.more_menu(ui, level);
    }

    /// History, and what to do with the selection.
    fn more_menu(&mut self, ui: &mut PageUi<'_>, level: &mut LevelEditor) {
        page::more_menu(ui, "more-actions", "More actions", |ui| {
            if level.document().can_undo() && page::menu_item(ui, "undo", "Undo", "⌘Z", false) {
                level.history(false);
            }
            if level.document().can_redo() && page::menu_item(ui, "redo", "Redo", "⇧⌘Z", false) {
                level.history(true);
            }
            if level.object_mode() {
                return;
            }
            if level.selected().is_none() {
                ui.class("hint").text("Select an entity to duplicate, save, or delete it.");
                return;
            }
            if page::menu_item(ui, "duplicate", "Duplicate", "", false) {
                level.duplicate();
            }
            if page::menu_item(ui, "save-object", "Save as Object…", "", false) {
                self.panes.dialog = Some(LevelDialog::SaveObject(level.suggested_object_path()));
            }
            if page::menu_item(ui, "delete", "Delete", "Del", false) {
                level.remove_selected();
            }
        });
    }

    /// The status bar's right side for a level: grid spacing and drawn instances.
    pub fn status_context(&self, level: &LevelEditor) -> String {
        let spacing = level
            .viewport
            .grid_spacing()
            .map_or("Grid off".to_owned(), |spacing| format!("Grid {} m", format_number(spacing)));
        format!("{spacing} · {} instances", level.viewport.instance_count())
    }
}

/// What the panes edit, handed to each in turn.
struct LevelState<'a> {
    panes: &'a mut LevelPanes,
    level: &'a mut LevelEditor,
    access: &'a mut dyn AssetAccess,
}

// ---------------------------------------------------------------------------------------------------------------------
// Viewport
// ---------------------------------------------------------------------------------------------------------------------

impl LevelPanes {
    /// The element the level shows through, with the camera, selection, and gizmo over it.
    fn viewport(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, level: &mut LevelEditor) {
        let actions = self.viewport.build(ui, fields, VIEWPORT);
        if let Some(rect) = actions.rect {
            level.viewport.region = ViewRegion {
                origin: Vec2::new(rect.min.x, rect.min.y),
                size: Vec2::new(rect.width(), rect.height()),
            };
            apply_viewport_actions(level, &actions);
            self.gizmo(ui, fields, level);
        }
    }

    /// Draw the move gizmo, and let its handles take drags before the viewport does.
    fn gizmo(&mut self, ui: &mut PageUi<'_>, fields: &PageFields, level: &mut LevelEditor) {
        let lines = level.viewport.gizmo_lines();
        if lines.is_empty() {
            // Its handles went away with the selection, so nothing will let go of them.
            level.viewport.cancel_gizmo();
            return;
        }
        let origin = level.viewport.region.origin;
        ui.class("gizmo").id("gizmo").element("div", |ui| {
            ui.class("gizmo-lines").html(&gizmo_markup(&lines, origin));
            for line in &lines {
                let name = format!("gizmo:{:?}", line.handle);
                for (index, (center, size)) in grips(line).into_iter().enumerate() {
                    // The first grip has the handle's own name.
                    let name = if index == 0 { name.clone() } else { format!("{name}:{index}") };
                    let corner = center - origin - (size * 0.5);
                    ui.style(&format!(
                        "left: {}px; top: {}px; width: {}px; height: {}px",
                        corner.x, corner.y, size.x, size.y
                    ));
                    let (grip, ()) = page::element(ui, "i", "gizmo-grip", &name, |_| {});
                    for event in fields.events_on(ui, grip.node()) {
                        self.drag_gizmo(level, line.handle, &event.kind);
                    }
                }
            }
        });
    }

    fn drag_gizmo(&mut self, level: &mut LevelEditor, handle: GizmoHandle, event: &PageEventKind) {
        match *event {
            PageEventKind::Press {
                x,
                y,
            } => self.gizmo_press = Some((handle, Vec2::new(x, y))),
            PageEventKind::Drag {
                x,
                y,
            } => {
                if let Some((handle, origin)) = self.gizmo_press.take() {
                    level.viewport.begin_gizmo(handle, origin);
                }
                level.viewport.drag_gizmo(Vec2::new(x, y));
            }
            PageEventKind::Release => {
                self.gizmo_press = None;
                if let Some((entity, position)) = level.viewport.end_gizmo() {
                    level.move_entity(&entity, position);
                }
            }
            _ => {}
        }
    }
}

/// Move the camera, and select or place with a click, as the author's gestures ask.
fn apply_viewport_actions(level: &mut LevelEditor, actions: &ViewportActions) {
    if let Some((gesture, delta)) = actions.drag {
        drag_camera(&mut level.viewport.camera, gesture, delta.x, delta.y);
    }
    if actions.zoom != 0.0 {
        zoom_camera(&mut level.viewport.camera, actions.zoom);
    }
    for shortcut in &actions.shortcuts {
        match shortcut {
            ViewportShortcut::Frame => {
                let selected = level.document().selected_id().map(str::to_owned);
                level.viewport.focus(selected.as_deref());
            }
            ViewportShortcut::Reset => level.viewport.reset_camera(),
            other => orbit_shortcut(&mut level.viewport.camera, *other),
        }
    }
    if let Some(position) = actions.click.map(|point| Vec2::new(point.x, point.y)) {
        if level.viewport.tool == LevelTool::Move && level.selected().is_some() {
            if let Some(point) = level.viewport.pick_ground(position) {
                level.move_to_ground(point);
            }
        } else {
            let picked = level.viewport.pick(position);
            level.select(picked.as_deref());
        }
    }
}

/// Where a gizmo handle is gripped: the centers and sizes, in window coordinates.
fn grips(line: &GizmoLine) -> Vec<(Vec2, Vec2)> {
    if line.handle == GizmoHandle::Plane {
        return vec![((line.start + line.end) * 0.5, (line.end - line.start).abs())];
    }
    let shaft = line.start.lerp(line.end, GIZMO_SHAFT_POSITION);
    vec![(line.end, Vec2::splat(GIZMO_TIP_GRIP)), (shaft, Vec2::splat(GIZMO_SHAFT_GRIP))]
}

/// The gizmo's axes and plane square, from the viewport's corner at `origin`. Their classes give them their colors.
fn gizmo_markup(lines: &[GizmoLine], origin: Vec2) -> String {
    let mut markup = "<svg>".to_owned();
    for line in lines {
        let (start, end) = (line.start - origin, line.end - origin);
        let shape = if line.handle == GizmoHandle::Plane {
            let (corner, size) = (start.min(end), (end - start).abs());
            format!("<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>", corner.x, corner.y, size.x, size.y)
        } else {
            format!(
                "<path d=\"M{} {}L{} {}\"/><circle cx=\"{}\" cy=\"{}\" r=\"5\"/>",
                start.x, start.y, end.x, end.y, end.x, end.y
            )
        };
        let class = format!("gizmo-{:?}", line.handle).to_lowercase();
        markup.push_str(&format!("<g class=\"{class}\">{shape}</g>"));
    }
    markup.push_str("</svg>");
    markup
}

// ---------------------------------------------------------------------------------------------------------------------
// Inspector
// ---------------------------------------------------------------------------------------------------------------------

impl LevelPanes {
    fn inspector(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        level: &mut LevelEditor,
        access: &mut dyn AssetAccess,
    ) {
        let selected = level.selected().cloned();
        let title = if selected.is_some() { "Inspector" } else { "Level settings" };
        page::panel_heading(ui, None, title, |_| {});
        page::element(ui, "div", "inspector scroll", "inspector", |ui| {
            let Some(selected) = selected else {
                ui.class("stack").id("level-settings").element("div", |ui| level_settings(ui, fields, level));
                return;
            };
            // Fields of one entity are never another's.
            ui.class("stack").id(("entity", &selected.id)).element("div", |ui| {
                let resolved = level.resolve(&selected);
                for (key, label, value, hint) in [
                    (FieldKey::EntityName, "Name", resolved.name.clone(), ""),
                    (FieldKey::EntityType, "Type", resolved.kind.clone(), ""),
                    (FieldKey::EntityTags, "Tags", resolved.tags.join(", "), "comma, separated"),
                ] {
                    field_row(ui, label, |ui| text_field(ui, fields, level, &format!("{key:?}"), key, &value, hint));
                }
                if let Some(template) = &selected.template {
                    let groups = selected.overrides.as_ref().map_or(0, |overrides| overrides.len());
                    linked_object(ui, level, template, groups);
                }
                transform_fields(ui, fields, level);

                ui.class("inspector-heading").text("Components");
                self.component_menu(ui, level, access);
                self.properties(ui, fields, level, access);
                self.advanced_source(ui, fields, level);
            });
        });
    }

    fn advanced_source(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, level: &mut LevelEditor) {
        page::collapsible(ui, "advanced-source", "Advanced Source", false, |ui| {
            ui.class("hint").text("Optional component source and repair view.");
            ui.class("component-source").id("component-source").element("div", |ui| {
                self.source_editor.show(ui, fields, COMPONENTS_SOURCE, &mut level.components_source);
            });
            if Action::new("apply-components", "Apply Source").tone(Tone::Accent).clicked(ui) {
                match level.apply_components() {
                    Ok(()) => level.set_status("Components applied."),
                    Err(error) => level.set_status(error),
                }
            }
        });
    }

    fn component_menu(&mut self, ui: &mut PageUi<'_>, level: &mut LevelEditor, access: &mut dyn AssetAccess) {
        let current = match &level.component_choice {
            ComponentChoice::Custom => CUSTOM_COMPONENT.to_owned(),
            ComponentChoice::Preset(id) => id.clone(),
        };
        let mut options: Vec<(String, String)> = Vec::new();
        for schema in level.schemas().list() {
            let presets = schema.presets.iter();
            options
                .extend(presets.map(|preset| (preset.id.clone(), format!("{} · {}", schema.category, preset.label))));
        }
        options.push((CUSTOM_COMPONENT.to_owned(), "Custom Properties".to_owned()));

        ui.class("property-value").id("component-menu").element("div", |ui| {
            let options = options.iter().map(|(id, label)| (id.as_str(), label.as_str()));
            match page::choice(ui, "component-kind", &current, options) {
                Some(CUSTOM_COMPONENT) => level.component_choice = ComponentChoice::Custom,
                Some(preset) => level.component_choice = ComponentChoice::Preset(preset.to_owned()),
                None => {}
            }
            if !Action::new("add-component", "+ Add").tone(Tone::Primary).clicked(ui) {
                return;
            }
            if level.component_choice == ComponentChoice::Custom {
                self.dialog = Some(LevelDialog::CustomComponent(DEFAULT_CUSTOM_COMPONENT.to_owned()));
            } else {
                let choice = level.component_choice.clone();
                let catalog = access.catalog().to_vec();
                level.add_component(&choice, None, &catalog);
            }
        });
    }

    fn properties(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        level: &mut LevelEditor,
        access: &mut dyn AssetAccess,
    ) {
        let components = level.display_components();
        let issues = level.selected_issues();
        let metadata = level.parameter_metadata().clone();
        let catalog = access.catalog().to_vec();
        let nodes = {
            let context = PropertyContext {
                schemas: level.schemas(),
                issues: &issues,
                metadata: &metadata,
                assets: &catalog,
            };
            build_property_tree(&components, &context)
        };
        let mut actions = Vec::new();
        for node in &nodes {
            self.node(ui, fields, node, level, &components, &mut actions);
        }
        for action in actions {
            let result = match action {
                PropertyAction::Set(path, value) => level.change_property(&path, Some(value)),
                PropertyAction::Remove(path) => level.change_property(&path, None),
                PropertyAction::Open(path) => {
                    level.open_source(&path);
                    Ok(())
                }
            };
            if let Err(error) = result {
                level.set_status(error);
            }
        }
    }

    fn node(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        node: &PropertyNode,
        level: &mut LevelEditor,
        components: &Map<String, Value>,
        actions: &mut Vec<PropertyAction>,
    ) {
        match node {
            PropertyNode::Note(text) => {
                ui.class("hint").id(text).text(text);
            }
            PropertyNode::Group(group) => self.group(ui, fields, group, level, components, actions),
            PropertyNode::Field(field) => property_field(ui, fields, field, level, actions),
            PropertyNode::Vector(vector) => property_vector(ui, fields, vector, level, actions),
        }
    }

    fn group(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        group: &PropertyGroup,
        level: &mut LevelEditor,
        components: &Map<String, Value>,
        actions: &mut Vec<PropertyAction>,
    ) {
        let key = group.path.join(".");
        ui.class(if group.component { "property-group component" } else { "property-group" });
        if !group.issues.is_empty() {
            ui.class("issue");
        }
        ui.id(("group", &key)).element("div", |ui| {
            page::collapsible(ui, &format!("group:{key}"), &group.label, group.open, |ui| {
                for text in [&group.type_name, &group.description].into_iter().flatten() {
                    ui.class("hint").id(text).text(text);
                }
                for (index, issue) in group.issues.iter().enumerate() {
                    page::error(ui, &format!("issue:{key}:{index}"), issue);
                }
                for child in &group.children {
                    self.node(ui, fields, child, level, components, actions);
                }
                self.missing_fields(ui, group, &key, level, actions);

                let current = value_at(&Value::Object(components.clone()), &group.path).cloned().unwrap_or(Value::Null);
                let removed = removable_row(ui, &key, |ui| {
                    if !group.list {
                        self.custom_field(ui, group, &key, &current, level, actions);
                    } else if Action::new(&format!("add-item:{key}"), "+ Item").clicked(ui)
                        && let Some(next) = append_list_item(&current)
                    {
                        actions.push(PropertyAction::Set(group.path.clone(), next));
                    }
                });
                if removed {
                    actions.push(PropertyAction::Remove(group.path.clone()));
                }
            });
        });
    }

    /// Add a field the component's schema knows and the component leaves out, at its runtime default.
    fn missing_fields(
        &mut self,
        ui: &mut PageUi<'_>,
        group: &PropertyGroup,
        key: &str,
        level: &LevelEditor,
        actions: &mut Vec<PropertyAction>,
    ) {
        let Some((first, _)) = group.missing_fields.first() else {
            return;
        };
        let choice = self.missing_choice.entry(key.to_owned()).or_insert_with(|| first.clone());
        if !group.missing_fields.iter().any(|(name, _)| name == choice) {
            *choice = first.clone();
        }
        ui.class("property-value").id(("missing", key)).element("div", |ui| {
            let options = group.missing_fields.iter().map(|(name, label)| (name.as_str(), label.as_str()));
            if let Some(next) = page::choice(ui, &format!("missing:{key}"), &choice.clone(), options) {
                *choice = next.to_owned();
            }
            if !Action::new(&format!("add-field:{key}"), "+ Field").clicked(ui) {
                return;
            }
            let beneath = group.path[1..].iter().map(String::as_str);
            let beneath: Vec<&str> = beneath.chain(std::iter::once(choice.as_str())).collect();
            if let Some(schema) = level.schemas().field(&group.path[0], &beneath) {
                let mut path = group.path.clone();
                path.push(choice.clone());
                actions.push(PropertyAction::Set(path, initial_field_value(schema)));
            }
        });
    }

    /// Add a field of the author's own.
    fn custom_field(
        &mut self,
        ui: &mut PageUi<'_>,
        group: &PropertyGroup,
        key: &str,
        current: &Value,
        level: &mut LevelEditor,
        actions: &mut Vec<PropertyAction>,
    ) {
        let (name, kind) =
            self.custom_fields.entry(key.to_owned()).or_insert_with(|| (String::new(), CustomFieldKind::Number));
        let submitted = TextField::live(&format!("custom-name:{key}"), name, "Field", ui);
        let kinds = CustomFieldKind::ALL.map(|kind| (kind.label(), kind.label()));
        if let Some(chosen) = page::choice(ui, &format!("custom-kind:{key}"), kind.label(), kinds)
            && let Some(chosen) = CustomFieldKind::ALL.into_iter().find(|kind| kind.label() == chosen)
        {
            *kind = chosen;
        }
        if Action::new(&format!("add-custom:{key}"), "+ Add").clicked(ui) || submitted {
            match add_custom_field(current, name, *kind) {
                Ok(next) => {
                    actions.push(PropertyAction::Set(group.path.clone(), next));
                    name.clear();
                }
                Err(error) => level.set_status(error),
            }
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Dialogs and shortcuts
    // -----------------------------------------------------------------------------------------------------------------

    fn dialogs(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        level: &mut LevelEditor,
        access: &mut dyn AssetAccess,
    ) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let (title, prompt) = match &dialog {
            LevelDialog::SaveObject(_) => ("Save as object", "Reusable object path beneath assets/:"),
            LevelDialog::CustomComponent(_) => ("Custom component", "Component name:"),
        };
        let mut open = true;
        let choice = page::dialog(ui, "level-dialog", title, &mut open, |ui| {
            ui.class("prompt").text(prompt);
            if ui.document().element_by_id("level-dialog-field").is_none() {
                fields.request_focus("level-dialog-field");
            }
            let (LevelDialog::SaveObject(text) | LevelDialog::CustomComponent(text)) = &mut dialog;
            let submitted = TextField::live("level-dialog-field", text, "", ui);
            let choice = page::dialog_actions(ui, "level-dialog", "OK", Tone::Primary);
            if submitted { Some(DialogChoice::Confirmed) } else { choice }
        });
        match choice.flatten() {
            Some(DialogChoice::Confirmed) => match dialog {
                LevelDialog::SaveObject(path) => {
                    if let Err(error) = level.save_object(&path, access) {
                        level.set_status(error);
                    }
                }
                LevelDialog::CustomComponent(name) => {
                    let catalog = access.catalog().to_vec();
                    level.add_component(&ComponentChoice::Custom, Some(&name), &catalog);
                }
            },
            Some(DialogChoice::Cancelled) => {}
            None => self.dialog = open.then_some(dialog),
        }
    }

    fn shortcuts(&mut self, context: &egui::Context, typing: bool, level: &mut LevelEditor) {
        if self.dialog.is_some() || typing || context.text_edit_focused() {
            return;
        }
        let undo = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
        let redo = KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
        if context.input_mut(|input| input.consume_shortcut(&redo)) {
            level.history(true);
        } else if context.input_mut(|input| input.consume_shortcut(&undo)) {
            level.history(false);
        }
        let delete = context.input_mut(|input| {
            input.consume_key(Modifiers::NONE, Key::Delete) || input.consume_key(Modifiers::NONE, Key::Backspace)
        });
        if delete && !level.object_mode() {
            level.remove_selected();
        }
        if context.input(|input| input.key_pressed(Key::Escape)) && level.viewport.dragging() {
            level.viewport.cancel_gizmo();
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Outliner and overlays
// ---------------------------------------------------------------------------------------------------------------------

/// Place Asset…: instance a reusable object from the project at the scene origin.
fn place_asset_menu(ui: &mut PageUi<'_>, level: &mut LevelEditor, access: &mut dyn AssetAccess) {
    let objects = access.catalog().iter().filter(|asset| asset.kind == "joyobject");
    let objects: Vec<String> = objects.map(|asset| asset.path.clone()).collect();
    page::menu(ui, "place-asset", "Place Asset…", |ui| {
        if objects.is_empty() {
            ui.class("hint").text("No reusable objects yet. Save a selection as an object first.");
        }
        for path in &objects {
            let label = path.strip_prefix("assets/").unwrap_or(path);
            if page::menu_item(ui, &format!("place:{path}"), label, "", false) {
                level.instance_choice = Some(path.clone());
                if let Err(error) = level.add_instance(path, access) {
                    level.set_status(error);
                }
            }
        }
    });
}

fn outliner(ui: &mut PageUi<'_>, level: &mut LevelEditor) {
    let total = level.document().level().entities.len();
    let filtered = level.filtered_entities().len();
    let count =
        if level.filter.trim().is_empty() { entity_count_label(total) } else { format!("{filtered} of {total}") };
    page::panel_heading(ui, None, "Scene", |ui| page::label(ui, "hint", "entity-count", &count));

    page::element(ui, "div", "outliner panel spread", "outliner", |ui| {
        ui.class("row").id("scene-filter-row").element("div", |ui| {
            TextField::live("scene-filter", &mut level.filter, "Filter scene…", ui);
        });
        let entities = level.filtered_entities().into_iter();
        let rows: Vec<(String, String, String)> =
            entities.map(|entity| (entity.id.clone(), entity.name.clone(), level.resolve(entity).kind)).collect();
        let selected = level.document().selected_id().map(str::to_owned);
        let mut choose = None;
        page::element(ui, "div", "scroll", "entities", |ui| {
            for (id, name, kind) in &rows {
                let active = selected.as_deref() == Some(id.as_str());
                let classes = if active { "entity-row selected" } else { "entity-row" };
                let (row, ()) = page::element(ui, "button", classes, &format!("entity:{id}"), |ui| {
                    ui.class("entity-name").text(if name.is_empty() { kind } else { name });
                    if !name.is_empty() {
                        ui.class("entity-kind").text(kind);
                    }
                });
                if row.clicked() {
                    choose = Some(id.clone());
                }
            }
        });
        if let Some(id) = choose {
            level.select(Some(&id));
        }
        ui.class("hint").text(if total == 0 {
            "Scene settings can exist before any visible objects are placed."
        } else {
            "Select an entity to edit its transform and components."
        });
    });
}

/// Controls and hints over the viewport.
fn viewport_overlay(ui: &mut PageUi<'_>, fields: &mut PageFields, level: &mut LevelEditor) {
    ui.class("viewport-bar").id("viewport-bar").element("div", |ui| {
        let frame = Action::new("focus", "Frame").shortcut("F").tip("Frame the selection, or the whole scene");
        if frame.clicked(ui) {
            let selected = level.document().selected_id().map(str::to_owned);
            level.viewport.focus(selected.as_deref());
        }
        page::popover(ui, fields, Action::new("view-settings", "View Settings"), |ui, _| {
            ui.class("view-settings stack").id("view-settings-panel").element("div", |ui| {
                page::caption(ui, "Viewport");
                page::checkbox(ui, "grid-toggle", "Editor grid", &mut level.viewport.show_grid);
                ui.class("hint").text("Minor lines follow 1, 2, or 5 meters; major lines mark five divisions.");
                if Action::new("reset-camera", "Reset Camera").shortcut("0").clicked(ui) {
                    level.viewport.reset_camera();
                }
            });
        });
    });
    ui.class("viewport-hints").id("viewport-hints").element("div", |ui| {
        ui.text("Drag orbit · Shift drag pan · Scroll zoom");
        ui.class("viewport-axes").text("Y ↑   X →   Z ↙");
    });
}

// ---------------------------------------------------------------------------------------------------------------------
// Inspector sections
// ---------------------------------------------------------------------------------------------------------------------

/// The inspector with nothing selected: the level document, its scene, and viewport-only previews.
fn level_settings(ui: &mut PageUi<'_>, fields: &mut PageFields, level: &mut LevelEditor) {
    ui.class("inspector-heading").text("Document");
    let name = level.document().level().name.clone();
    field_row(ui, "Level name", |ui| {
        text_field(ui, fields, level, "level-name", FieldKey::LevelName, &name, "");
    });
    ui.class("hint").text("Y-up · World units in meters");

    ui.class("inspector-heading").text("Scene");
    let entities = entity_count_label(level.document().level().entities.len());
    ui.class("hint").text(format!("{entities}. Authored scene settings are saved in this level."));

    ui.class("inspector-heading").text("Viewport only");
    page::scene_effects(ui, &mut level.viewport.effects);
    ui.class("hint").text("Preview enablement does not change the saved scene.");
}

/// A placed object's link to its source.
fn linked_object(ui: &mut PageUi<'_>, level: &mut LevelEditor, template: &str, override_groups: usize) {
    ui.class("linked-object").id("linked-object").element("div", |ui| {
        page::caption(ui, "Linked object");
        ui.class("code").text(template);
        ui.class("hint").text(format!("{override_groups} override groups"));
        ui.class("wrap").element("div", |ui| {
            if Action::new("edit-object", "Edit Source").tone(Tone::Accent).clicked(ui) {
                level.open_source(template);
            }
            if Action::new("reset-overrides", "Reset Overrides").clicked(ui) {
                level.reset_overrides();
            }
            if Action::new("detach-object", "Detach").clicked(ui) {
                level.detach();
            }
        });
    });
}

fn transform_fields(ui: &mut PageUi<'_>, fields: &mut PageFields, level: &mut LevelEditor) {
    ui.class("inspector-heading").id("transform-heading").element("h3", |ui| {
        ui.text("Transform");
        ui.class("hint").text("world space");
    });
    for field in TransformField::ALL {
        let name = transform_name(field);
        ui.class("property").id(name).element("div", |ui| {
            ui.class("property-label").text(field.label());
            ui.class("channels").element("div", |ui| {
                for (axis, label) in ["X", "Y", "Z"].into_iter().enumerate() {
                    let current = level.transform_value(field, axis).map(f64::from).unwrap_or(0.0);
                    let edit = NumberEdit {
                        name: &format!("{name}-{axis}"),
                        key: FieldKey::Transform(field, axis),
                        text: display_number(current),
                        value: current,
                        bounds: transform_bounds(field),
                    };
                    channel(ui, label, |ui| edit.show(ui, fields, level));
                }
            });
        });
    }
}

fn property_field(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    field: &PropertyField,
    level: &mut LevelEditor,
    actions: &mut Vec<PropertyAction>,
) {
    let key = field.path.join(".");
    let name = format!("property:{key}");
    let notes = PropertyNotes {
        label: &field.label,
        issue: field.issue.as_deref(),
        inactive: field.inactive.as_deref(),
        description: field.description.as_deref(),
    };
    let set = |value: Value| PropertyAction::Set(field.path.clone(), value);
    let removed = property(ui, &key, notes, |ui| match &field.control {
        FieldControl::Boolean => {
            let mut checked = field.value.as_bool().unwrap_or(false);
            if page::checkbox(ui, &name, "On", &mut checked) {
                actions.push(set(Value::Bool(checked)));
            }
        }
        FieldControl::Choice(choices) => {
            let options = choices.iter().map(|choice| (choice.as_str(), choice.as_str()));
            if let Some(chosen) = page::choice(ui, &name, &display_string(&field.value), options) {
                actions.push(set(Value::from(chosen)));
            }
        }
        FieldControl::Asset(options) => {
            let current = field.value.as_str().unwrap_or_default();
            let options = options.iter().map(|(value, label)| (value.as_str(), label.as_str()));
            if let Some(chosen) = page::choice(ui, &name, current, options) {
                actions.push(set(Value::from(chosen)));
            }
            let edit = format!("edit-source:{key}");
            if Action::new(&edit, "Edit Source").enabled(!current.is_empty()).clicked(ui) {
                actions.push(PropertyAction::Open(current.to_owned()));
            }
        }
        FieldControl::Indexed(options) => {
            let last = options.len().saturating_sub(1);
            let current = (field.value.as_f64().unwrap_or(0.0).round().max(0.0) as usize).min(last);
            let indices: Vec<String> = (0..options.len()).map(|index| index.to_string()).collect();
            let choices = indices.iter().map(String::as_str).zip(options.iter().map(String::as_str));
            let chosen = page::choice(ui, &name, &current.to_string(), choices);
            if let Some(chosen) = chosen.and_then(|chosen| chosen.parse::<usize>().ok()) {
                actions.push(set(Value::from(chosen)));
            }
        }
        FieldControl::Number(bounds) | FieldControl::Seed(bounds) => {
            let current = field.value.as_f64().unwrap_or(0.0);
            let edit = NumberEdit {
                name: &name,
                key: FieldKey::Property(field.path.clone()),
                text: format_number(current),
                value: current,
                bounds: *bounds,
            };
            edit.show(ui, fields, level);
            if !matches!(field.control, FieldControl::Seed(_)) {
                return;
            }
            let reroll = format!("reroll:{key}");
            if Action::new(&reroll, "").icon(icons::REFRESH).tip("Reroll the seed").clicked(ui) {
                let maximum = bounds.max.unwrap_or(SEED_FALLBACK_MAXIMUM);
                let next = rerolled_seed(current, bounds.min.unwrap_or(0.0), maximum);
                actions.push(set(json_number(next)));
            }
        }
        FieldControl::Text {
            placeholder,
        } => {
            let current = field.value.as_str().unwrap_or_default();
            let hint = placeholder.as_deref().unwrap_or_default();
            text_field(ui, fields, level, &name, FieldKey::Property(field.path.clone()), current, hint);
        }
    });
    if removed {
        actions.push(PropertyAction::Remove(field.path.clone()));
    }
}

fn property_vector(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    vector: &PropertyVector,
    level: &mut LevelEditor,
    actions: &mut Vec<PropertyAction>,
) {
    let key = vector.path.join(".");
    let notes = PropertyNotes {
        label: &vector.label,
        issue: vector.issue.as_deref(),
        inactive: vector.inactive.as_deref(),
        description: vector.description.as_deref(),
    };
    let removed = property(ui, &key, notes, |ui| {
        ui.class("channels").element("div", |ui| {
            for (index, (label, value)) in vector.channels.iter().zip(&vector.values).enumerate() {
                let edit = NumberEdit {
                    name: &format!("property:{key}.{index}"),
                    key: FieldKey::PropertyChannel(vector.path.clone(), index),
                    text: format_number(*value),
                    value: *value,
                    bounds: vector.bounds,
                };
                channel(ui, label, |ui| edit.show(ui, fields, level));
            }
        });
    });
    if vector.color {
        let [red, green, blue, _] = lab_values::display_color(&vector.values).to_array();
        ui.style(&format!("background: rgb({red}, {green}, {blue})"));
        ui.class("color-strip").id(("color", &key)).element("div", |_| {});
    }
    if removed {
        actions.push(PropertyAction::Remove(vector.path.clone()));
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Rows and fields
// ---------------------------------------------------------------------------------------------------------------------

/// What a property's label says about it.
#[derive(Clone, Copy)]
struct PropertyNotes<'a> {
    label: &'a str,
    issue: Option<&'a str>,
    inactive: Option<&'a str>,
    description: Option<&'a str>,
}

/// A property's label over its control and remove button; returns whether it was removed.
fn property(ui: &mut PageUi<'_>, key: &str, notes: PropertyNotes<'_>, build: impl FnOnce(&mut PageUi<'_>)) -> bool {
    ui.class("property");
    if notes.issue.is_some() {
        ui.class("issue");
    }
    if notes.inactive.is_some() {
        ui.class("inactive");
    }
    let (_, removed) = ui.id(("property", key)).element("div", |ui| {
        let label = ui.class("property-label").text(notes.label);
        if let Some(tip) = notes.issue.or(notes.inactive).or(notes.description) {
            ui.tooltip(&label, tip);
        }
        removable_row(ui, key, build)
    });
    removed
}

/// A row with a remove button (`remove:<key>`) after its contents. Returns whether the button was pressed.
fn removable_row(ui: &mut PageUi<'_>, key: &str, build: impl FnOnce(&mut PageUi<'_>)) -> bool {
    let (_, removed) = ui.class("property-row").id(("row", key)).element("div", |ui| {
        ui.class("property-value").element("div", build);
        let name = format!("remove:{key}");
        let tip = format!("Remove {key}");
        ui.class("remove");
        Action::new(&name, "").icon(icons::CLOSE).tone(Tone::Quiet).tip(&tip).clicked(ui)
    });
    removed
}

/// A muted label beside its control.
fn field_row(ui: &mut PageUi<'_>, label: &str, build: impl FnOnce(&mut PageUi<'_>)) {
    ui.class("field-row").id(("field-row", label)).element("div", |ui| {
        ui.class("field-label").text(label);
        build(ui);
    });
}

/// One component of a vector: its letter and its field.
fn channel(ui: &mut PageUi<'_>, label: &str, build: impl FnOnce(&mut PageUi<'_>)) {
    ui.class("channel").id(("channel", label)).element("div", |ui| {
        ui.class("channel-label").text(label);
        build(ui);
    });
}

/// A text field whose draft the level's document model keeps.
fn text_field(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    level: &mut LevelEditor,
    name: &str,
    key: FieldKey,
    value: &str,
    hint: &str,
) {
    let draft = level.drafts().get(&key).cloned();
    let text = draft.as_ref().map_or(value, |draft| draft.text.as_str());
    let error = draft.as_ref().and_then(|draft| draft.error.as_deref());
    let event = DraftField::new(name, text).hint(hint).error(error).show(ui, fields);
    if let Some(text) = &event.changed {
        level.drafts_mut().set(key.clone(), text.clone());
    }
    finish_draft(level, &key, &event);
}

/// A numeric field whose draft the level's document model keeps.
struct NumberEdit<'a> {
    name: &'a str,
    key: FieldKey,
    /// The value as shown, which may be rounded.
    text: String,
    value: f64,
    bounds: NumberBounds,
}

impl NumberEdit<'_> {
    fn show(self, ui: &mut PageUi<'_>, fields: &mut PageFields, level: &mut LevelEditor) {
        let draft = level.drafts().get(&self.key).cloned();
        let text = draft.as_ref().map_or(self.text.as_str(), |draft| draft.text.as_str());
        let error = draft.as_ref().and_then(|draft| draft.error.as_deref());
        let event = DraftField::new(self.name, text).numeric().error(error).show(ui, fields);
        if let Some(text) = &event.changed {
            level.drafts_mut().set_number(self.key.clone(), text.clone(), self.bounds);
        }
        if let Some((direction, scale)) = event.step {
            let base = parse_number(text, &self.bounds).unwrap_or(self.value);
            let next = step_number(base, &self.bounds, direction, scale);
            level.drafts_mut().set_number(self.key.clone(), format_number(next), self.bounds);
            let _ = level.commit_draft(&self.key);
        }
        finish_draft(level, &self.key, &event);
    }
}

/// Discard or commit a field's draft as the author asked. A rejected draft stays, with its message, until repaired.
fn finish_draft(level: &mut LevelEditor, key: &FieldKey, event: &DraftEvent) {
    if event.revert {
        level.drafts_mut().discard(key);
    } else if event.commit {
        let _ = level.commit_draft(key);
    }
}

/// The control name of a transform field (`position`, `rotation`, `scale`).
fn transform_name(field: TransformField) -> &'static str {
    match field {
        TransformField::Position => "position",
        TransformField::Rotation => "rotation",
        TransformField::Scale => "scale",
    }
}

/// `1 entity` or `N entities`.
fn entity_count_label(count: usize) -> String {
    if count == 1 { "1 entity".to_owned() } else { format!("{count} entities") }
}
