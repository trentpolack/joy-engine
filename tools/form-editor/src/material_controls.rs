// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The Materials inspector (UI module): the document palette's base color,
//! emissive, metallic, roughness, normal, ambient occlusion, and alpha policy, with PNG, JPEG, or WebP maps, adding,
//! renaming, and deleting materials, and MaterialX import and export. Scripts select materials with `material(Name)`;
//! edits never touch compiled geometry, and every change is validated against FORM's palette budget before it applies.

use joy_engine::core::{
    decode_base64,
    encode_base64,
    json_number,
};
use joy_engine::development::page::{
    self,
    Action,
    PageColor,
    PageComponents,
    PageEdit,
    PageFields,
    PageNumber,
    PageUi,
    TextField,
    Tone,
};
use joy_engine::form::{
    DOCUMENT_TEXTURE_BYTES,
    default_material,
    read_materials,
};
use joy_engine::rendering::ImageFormat;
use joy_engine::serde_json::{
    Value as Json,
    json,
};

use crate::page_controls::{
    guidance,
    limit_length,
};

/// The palette's fixed first material, which cannot be renamed or deleted.
const DEFAULT_MATERIAL: &str = "Default";

/// Longest material name, in characters.
const NAME_LIMIT: usize = 64;

/// The new material's name field.
const NEW_NAME_CONTROL: &str = "material-new-name";

/// The alpha policy that shows a cutoff.
const MASK_MODE: &str = "MASK";

/// Every alpha policy.
const ALPHA_MODES: [&str; 3] = ["OPAQUE", MASK_MODE, "BLEND"];

/// Largest emissive channel the material editor accepts (linear HDR).
const MAXIMUM_EMISSIVE: f64 = 1000.0;

/// What the author did in the Materials inspector.
#[derive(Clone, Debug, PartialEq)]
pub enum MaterialAction {
    /// Replace the palette with a validated one.
    SetMaterials(Vec<Json>),
    /// Choose an image for a material's texture slot.
    ChooseTexture {
        /// Material name.
        material: String,
        /// Texture slot (`baseColor`, `normal`, …).
        field: &'static str,
    },
    /// Open a MaterialX file to merge.
    ImportMaterialX,
    /// Save the palette as MaterialX.
    ExportMaterialX,
}

/// Inspector state: the selected material, the new-material name, and the status message.
#[derive(Default)]
pub struct MaterialControls {
    /// The selected material's name.
    pub selected: String,
    /// Name typed for Add Material.
    pub new_name: String,
    /// Status or error line.
    pub message: String,
}

impl MaterialControls {
    /// Controls with Default selected.
    pub fn new() -> Self {
        Self {
            selected: DEFAULT_MATERIAL.into(),
            ..Self::default()
        }
    }

    /// Select Default and clear messages (a new document).
    pub fn reset(&mut self) {
        self.selected = DEFAULT_MATERIAL.into();
        self.message.clear();
    }

    /// Build the Materials tab for `materials` (validated, Default first) and return the author's actions.
    pub fn build(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, materials: &[Json]) -> Vec<MaterialAction> {
        let mut actions = Vec::new();
        page::caption(ui, "Materials");
        guidance(ui, "Linear RGB · Select in script with material(Name). Vertex colors multiply base color.");
        if !materials.iter().any(|material| material["name"] == self.selected.as_str()) {
            self.selected = DEFAULT_MATERIAL.into();
        }
        let names = materials.iter().filter_map(|material| material["name"].as_str());
        if let Some(name) = page::choice(ui, "material-select", &self.selected, names.map(|name| (name, name))) {
            self.selected = name.to_owned();
        }
        let Some(index) = materials.iter().position(|material| material["name"] == self.selected.as_str()) else {
            return actions;
        };

        self.name_field(ui, fields, materials, index, &mut actions);
        let mut palette = materials.to_vec();
        let (_, changed) = ui
            .class("form-material")
            .id(&self.selected)
            .element("div", |ui| self.material_fields(ui, fields, &mut palette[index], &mut actions));
        if changed && let Ok(validated) = self.validated(palette) {
            self.message.clear();
            actions.push(MaterialAction::SetMaterials(validated));
        }

        self.palette_actions(ui, materials, &mut actions);
        if !self.message.is_empty() {
            page::label(ui, "form-message", "material-message", &self.message);
        }
        guidance(ui, "GPU metallic/roughness lighting. MaterialX supports constant gltf_pbr inputs only.");
        actions
    }

    /// A validated palette, or an error with the reason in the message line.
    fn validated(&mut self, palette: Vec<Json>) -> Result<Vec<Json>, ()> {
        read_materials(Some(&Json::Array(palette))).map_err(|error| self.message = error.0)
    }

    /// The selected material's name; entering another renames it.
    fn name_field(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        materials: &[Json],
        index: usize,
        actions: &mut Vec<MaterialAction>,
    ) {
        let name = self.selected.clone();
        let control = format!("material-name:{name}");
        let entered =
            TextField::new(&control, &name).label("Material name").enabled(name != DEFAULT_MATERIAL).show(ui, fields);
        limit_length(ui, &control, NAME_LIMIT);
        let Some(next) = entered.map(|entered| entered.trim().to_owned()).filter(|next| *next != name) else {
            return;
        };
        let mut palette = materials.to_vec();
        palette[index]["name"] = json!(next);
        if let Ok(validated) = self.validated(palette) {
            self.message = format!("Renamed {name} to {next}. Update material({name}) in the script.");
            self.selected = next;
            actions.push(MaterialAction::SetMaterials(validated));
        }
    }

    /// Adding, deleting, importing, and exporting materials.
    fn palette_actions(&mut self, ui: &mut PageUi<'_>, materials: &[Json], actions: &mut Vec<MaterialAction>) {
        ui.class("row").id("add").element("div", |ui| {
            TextField::live(NEW_NAME_CONTROL, &mut self.new_name, "NewMaterial", ui);
            limit_length(ui, NEW_NAME_CONTROL, NAME_LIMIT);
            if Action::new("material-add", "Add Material").clicked(ui) {
                let mut material = default_material();
                material["name"] = json!(self.new_name.trim());
                let mut next = materials.to_vec();
                next.push(material);
                if let Ok(validated) = self.validated(next) {
                    self.selected = self.new_name.trim().to_owned();
                    self.new_name.clear();
                    self.message.clear();
                    actions.push(MaterialAction::SetMaterials(validated));
                }
            }
        });
        ui.class("form-button-row").id("files").element("div", |ui| {
            if Action::new("material-import", "Import .mtlx").clicked(ui) {
                actions.push(MaterialAction::ImportMaterialX);
            }
            if Action::new("material-export", "Export .mtlx").clicked(ui) {
                actions.push(MaterialAction::ExportMaterialX);
            }
        });
        let delete = Action::new("material-delete", "Delete Material").tone(Tone::Danger);
        if delete.enabled(self.selected != DEFAULT_MATERIAL).clicked(ui) {
            let removed = self.selected.clone();
            let next: Vec<Json> =
                materials.iter().filter(|material| material["name"] != removed.as_str()).cloned().collect();
            if let Ok(validated) = self.validated(next) {
                self.selected = DEFAULT_MATERIAL.into();
                actions.push(MaterialAction::SetMaterials(validated));
                self.message = format!(
                    "Deleted {removed}. Replace material({removed}) in the script with material() or another material \
                     name."
                );
            }
        }
    }

    /// The selected material's fields; returns whether a value changed.
    fn material_fields(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        material: &mut Json,
        actions: &mut Vec<MaterialAction>,
    ) -> bool {
        // Each material's fields have names of their own, so a draft stays with the material it was typed for.
        let prefix = format!("material:{}", self.selected);
        let mut changed = false;
        for (field, title, channels) in [("baseColor", "Base Color", 4usize), ("emissive", "Emissive", 3usize)] {
            let mut values: Vec<f64> =
                (0..channels).map(|channel| material[field][channel].as_f64().unwrap_or(1.0)).collect();
            // Base color is a reflectance in 0–1; emission is linear light and may exceed one for HDR glow.
            let minimums = vec![0.0; channels];
            let maximums = vec![if field == "emissive" { MAXIMUM_EMISSIVE } else { 1.0 }; channels];
            let mut edit = PageEdit::default();
            property(ui, title, |ui| {
                ui.class("form-texture").element("div", |ui| {
                    let picker = format!("{prefix}:{field}:picker");
                    edit = PageColor::new(&picker, &mut values, &minimums, &maximums).show(ui, fields);
                    changed |= texture_row(ui, fields, &self.selected, material, field, actions);
                });
                if !material["textures"][field].is_null() {
                    guidance(ui, "Color factor × texture");
                }
                let labels = &["R", "G", "B", "A"][..channels];
                let components = PageComponents::new(&format!("{prefix}:{field}"), &mut values, labels)
                    .bounds(&minimums, &maximums)
                    .step(0.01)
                    .without_sliders()
                    .show(ui, fields);
                edit = edit.merge(components);
            });
            if edit.changed {
                material[field] = Json::Array(values.iter().map(|value| json_number(*value)).collect());
                changed = true;
            }
        }
        for (field, title) in [("metallic", "Metallic"), ("roughness", "Roughness")] {
            property(ui, title, |ui| {
                ui.class("form-texture")
                    .element("div", |ui| changed |= texture_row(ui, fields, &self.selected, material, field, actions));
                let mut value = material[field].as_f64().unwrap_or_default();
                let label = if material["textures"][field].is_null() {
                    format!("{title} value")
                } else {
                    format!("{title} factor × texture")
                };
                let edit = PageNumber::new(&format!("{prefix}:{field}"), &mut value)
                    .range(0.0, 1.0)
                    .step(0.01)
                    .label(&label)
                    .show(ui, fields);
                if edit.changed {
                    material[field] = json_number(value);
                    changed = true;
                }
            });
        }
        for (field, title) in [("normal", "Normal"), ("ao", "Ambient Occlusion")] {
            property(ui, title, |ui| {
                ui.class("form-texture")
                    .element("div", |ui| changed |= texture_row(ui, fields, &self.selected, material, field, actions));
            });
        }
        property(ui, "Alpha Mode", |ui| {
            let mode = material["alphaMode"].as_str().unwrap_or(ALPHA_MODES[0]).to_owned();
            if let Some(chosen) = page::choice(ui, "material-alpha-mode", &mode, ALPHA_MODES.map(|mode| (mode, mode))) {
                material["alphaMode"] = json!(chosen);
                changed = true;
            }
            if material["alphaMode"] != MASK_MODE {
                return;
            }
            let mut cutoff = material["alphaCutoff"].as_f64().unwrap_or(0.5);
            let edit = PageNumber::new(&format!("{prefix}:alphaCutoff"), &mut cutoff)
                .range(0.0, 1.0)
                .step(0.01)
                .label("Cutoff")
                .show(ui, fields);
            if edit.changed {
                material["alphaCutoff"] = json_number(cutoff);
                changed = true;
            }
        });
        changed
    }
}

/// Choose or Replace, Clear, and a thumbnail (or "Not Set") for one texture slot of the material called `name`; returns
/// whether it was cleared.
fn texture_row(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    name: &str,
    material: &mut Json,
    field: &'static str,
    actions: &mut Vec<MaterialAction>,
) -> bool {
    let source = material["textures"][field].as_str();
    let label = if source.is_some() { "Replace Texture" } else { "Choose Texture" };
    if Action::new(&format!("texture:{field}:choose"), label).clicked(ui) {
        actions.push(MaterialAction::ChooseTexture {
            material: name.to_owned(),
            field,
        });
    }
    let clear = Action::new(&format!("texture:{field}:clear"), "Clear").enabled(source.is_some()).clicked(ui);
    let embedded = |source: &str| source.split_once(',').and_then(|(_, encoded)| decode_base64(encoded));
    match source.map(|source| fields.image(ui, source, || embedded(source))) {
        Some(Some(image)) => {
            let (preview, ()) = ui
                .class("form-thumbnail")
                .id("thumbnail")
                .style(&format!("background-image: url(\"{image}\")"))
                .element("div", |_| {});
            ui.tooltip(&preview, &format!("{field} texture preview"));
        }
        Some(None) => {
            ui.class("form-texture-state error-text").text("Unreadable");
        }
        None => {
            ui.class("form-texture-state").text("Not Set");
        }
    }
    if clear {
        material["textures"][field] = Json::Null;
    }
    clear
}

/// One material property under its title.
fn property(ui: &mut PageUi<'_>, title: &str, build: impl FnOnce(&mut PageUi<'_>)) {
    ui.class("form-setting").id(title).element("section", |ui| {
        ui.class("form-parameter-title").text(title);
        build(ui);
    });
}

/// Turn an opened image file into an embedded data URL, refusing unsupported formats and files over the per-map
/// budget.
pub fn image_data_url(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() > DOCUMENT_TEXTURE_BYTES {
        return Err("Textures must be 4 MB or smaller.".into());
    }
    let format = ImageFormat::sniff(bytes).ok_or("Textures must be PNG, JPEG, or WebP images.")?;
    Ok(format!("data:{};base64,{}", format.media_type(), encode_base64(bytes)))
}

/// A palette with one material's texture slot set, validated against FORM's budgets.
pub fn with_texture(
    materials: &[Json],
    material: &str,
    field: &str,
    source: Option<String>,
) -> Result<Vec<Json>, String> {
    let mut next = materials.to_vec();
    let entry = next.iter_mut().find(|entry| entry["name"] == material).ok_or("The material no longer exists.")?;
    entry["textures"][field] = source.map_or(Json::Null, Json::String);
    read_materials(Some(&Json::Array(next))).map_err(|error| error.0)
}

/// Merge imported MaterialX materials: matching names update their factors and keep their maps.
pub fn merge_materialx(materials: &[Json], imported: Vec<Json>) -> Result<Vec<Json>, String> {
    let mut merged = materials.to_vec();
    for mut material in imported {
        match merged.iter_mut().find(|existing| existing["name"] == material["name"]) {
            Some(existing) => {
                material["textures"] = existing["textures"].clone();
                *existing = material;
            }
            None => merged.push(material),
        }
    }
    read_materials(Some(&Json::Array(merged))).map_err(|error| error.0)
}
