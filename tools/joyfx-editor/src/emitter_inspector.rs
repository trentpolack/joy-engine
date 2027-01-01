// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The EMITTER tab of the compose panel: identity, renderer, blend and lighting modes, softness, timing, the sprite
//! texture for textured renderers, particle light emission, bursts, and child emission. Numbers share drafts, keyboard
//! steps, and property undo with the parameter panel; switches and menus are structural edits.

use joy_engine::development::page::{
    self,
    Action,
    DraftField,
    PageEdit,
    PageFields,
    PageNumber,
    PageUi,
    TextField,
    Tone,
    icons,
};
use joy_engine::particles::{
    MAXIMUM_PARTICLE_SOFTNESS,
    ParticleBlend,
    ParticleBurst,
    ParticleEmitterAsset,
    ParticleLighting,
    ParticleRenderer,
    decode_particle_texture_source,
};

use crate::document::{
    self,
    ChildLink,
};
use crate::session::JoyfxEditor;

/// Most sprite frames, particles per burst, and children per link an emitter accepts.
const MAXIMUM_COUNT: f64 = 4096.0;

/// Names of the number fields that exist only while their section is on, whose drafts go with it.
const TEXTURE_FIELDS: [&str; 4] = ["texture-columns", "texture-rows", "texture-frames", "texture-fps"];
const LIGHT_FIELDS: [&str; 2] = ["light-intensity", "light-range"];
const TRAIL_FIELDS: [&str; 2] = ["trail-interval", "trail-count"];
const DEATH_FIELDS: [&str; 1] = ["death-count"];

/// What the inspector asks its owner to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectorAction {
    /// Choose a PNG for the selected emitter's texture.
    UploadTexture,
}

/// Inspector state that is not document data.
#[derive(Default)]
pub struct EmitterInspector {
    /// A typed ID the document cannot take, and why, for one emitter of one document.
    id_draft: Option<IdDraft>,
}

/// An emitter ID being typed that is not acceptable yet.
struct IdDraft {
    owner: (u64, usize),
    text: String,
    error: String,
}

/// Collected edits from one frame.
#[derive(Default)]
struct Edits {
    property: PageEdit,
    structural: bool,
    renderer: Option<ParticleRenderer>,
    light: Option<bool>,
    children: Vec<(ChildLink, Option<String>)>,
    delete_burst: Option<usize>,
    add_burst: bool,
}

impl Edits {
    fn number(&mut self, edit: PageEdit) {
        self.property = self.property.merge(edit);
    }
}

impl EmitterInspector {
    /// Build the selected emitter's settings and apply edits to `lab`.
    pub fn build(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        lab: &mut JoyfxEditor,
    ) -> Option<InspectorAction> {
        let index = lab.current_emitter();
        let others = lab.asset().emitters.iter().enumerate().filter(|(other, _)| *other != index);
        let others: Vec<String> = others.map(|(_, emitter)| emitter.id.clone()).collect();
        let mut action = None;
        let mut edits = Edits::default();

        grid(ui, "identity", |ui| {
            field(ui, "ID", |ui| self.id_field(ui, fields, lab, index));
            let emitter = &mut lab.asset_mut().emitters[index];
            modes(ui, emitter, &mut edits);
            timing(ui, fields, emitter, &mut edits);
        });
        let emitter = &mut lab.asset_mut().emitters[index];
        ui.class("hint").text("Softness fades particles within this many world units of opaque geometry; 0 keeps hard edges. WebGL 2 always draws hard edges.");
        grid(ui, "switches", |ui| {
            edits.structural |= page::checkbox(ui, "emitter-enabled", "Enabled", &mut emitter.enabled);
            edits.structural |= page::checkbox(ui, "emitter-root", "Root Emitter", &mut emitter.root);
        });

        if emitter.renderer.is_textured() {
            section(ui, "Sprite Texture");
            action = sprite_texture(ui, fields, emitter, &mut edits);
        }
        section(ui, "Particle Light");
        light(ui, fields, emitter, &mut edits);
        section(ui, "Bursts");
        bursts(ui, fields, &mut emitter.bursts, &mut edits);
        section(ui, "Child Emission");
        child_emission(ui, fields, emitter, &others, &mut edits);

        apply(lab, fields, index, edits);
        action
    }

    /// The emitter's ID. Every acceptable edit applies as it is typed, so links follow it; one the document refuses stays
    /// in the field with its reason, and leaving the field puts the current ID back.
    fn id_field(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, lab: &mut JoyfxEditor, index: usize) {
        let owner = (lab.generation(), index);
        let draft = self.id_draft.take().filter(|draft| draft.owner == owner);
        let current = lab.asset().emitters[index].id.clone();
        let text = draft.as_ref().map_or(current.as_str(), |draft| draft.text.as_str());
        let error = draft.as_ref().map(|draft| draft.error.as_str());
        let event = DraftField::new("emitter-id", text).error(error).show(ui, fields);
        if let Some(draft) = &draft {
            page::error(ui, "emitter-id:error", &draft.error);
        }

        if let Some(next) = event.changed {
            match document::rename_emitter(lab.asset_mut(), index, &next) {
                Ok(()) => lab.structure_changed(),
                Err(error) => {
                    self.id_draft = Some(IdDraft {
                        owner,
                        text: next,
                        error,
                    });
                }
            }
        } else if !event.commit && !event.revert {
            self.id_draft = draft;
        } else if let Some(draft) = draft.filter(|_| event.commit) {
            lab.show_error(draft.error);
        }
    }
}

/// The sprite sheet: its picture, upload, and how it is cut into frames.
fn sprite_texture(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    emitter: &mut ParticleEmitterAsset,
    edits: &mut Edits,
) -> Option<InspectorAction> {
    let mut action = None;
    ui.class("joyfx-texture").id("texture").element("div", |ui| {
        if let Some(texture) = &emitter.texture {
            // The compiler reports a source that cannot be read; the thumbnail only stays empty.
            let image = fields.image(ui, &texture.source, || decode_particle_texture_source(&texture.source).ok());
            let style = image.map_or_else(String::new, |image| format!("background-image: url({image})"));
            ui.class("joyfx-thumbnail").id("thumbnail").element("div", |ui| {
                ui.style(&style).id("image").element("div", |_| {});
            });
        }
        ui.class("stack").id("upload").element("div", |ui| {
            if Action::new("texture-upload", "Upload PNG").clicked(ui) {
                action = Some(InspectorAction::UploadTexture);
            }
            ui.class("hint").text("PNG · up to 1 MiB · 2048 × 2048 pixels");
        });
    });
    let Some(texture) = &mut emitter.texture else {
        return action;
    };
    grid(ui, "texture-fields", |ui| {
        let counts = [("Columns", &mut texture.columns), ("Rows", &mut texture.rows), ("Frames", &mut texture.frames)];
        for ((label, value), name) in counts.into_iter().zip(TEXTURE_FIELDS) {
            field(ui, label, |ui| edits.number(count(ui, fields, name, value)));
        }
        field(ui, "Frames / s", |ui| {
            let fps = PageNumber::new(TEXTURE_FIELDS[3], &mut texture.fps).minimum(0.0).step(1.0);
            edits.number(fps.show(ui, fields));
        });
    });
    edits.structural |= page::checkbox(ui, "texture-loop", "Loop Animation", &mut texture.looping);
    action
}

/// Renderer, blend, and lighting menus.
fn modes(ui: &mut PageUi<'_>, emitter: &mut ParticleEmitterAsset, edits: &mut Edits) {
    field(ui, "Renderer", |ui| {
        let options = ParticleRenderer::ALL.map(|renderer| (renderer.as_str(), renderer.as_str()));
        let chosen = page::choice(ui, "emitter-renderer", emitter.renderer.as_str(), options);
        edits.renderer = ParticleRenderer::ALL.into_iter().find(|renderer| Some(renderer.as_str()) == chosen);
    });
    field(ui, "Blend", |ui| {
        let options = ParticleBlend::ALL.map(|blend| (blend.as_str(), blend.as_str(), blend_help(blend)));
        let chosen = page::choice_with_tips(ui, "emitter-blend", emitter.blend.as_str(), options);
        if let Some(blend) = ParticleBlend::ALL.into_iter().find(|blend| Some(blend.as_str()) == chosen) {
            emitter.blend = blend;
            edits.structural = true;
        }
    });
    field(ui, "Lighting", |ui| {
        let options =
            ParticleLighting::ALL.map(|lighting| (lighting.as_str(), lighting.as_str(), lighting_help(lighting)));
        let chosen = page::choice_with_tips(ui, "emitter-lighting", emitter.lighting.as_str(), options);
        if let Some(lighting) = ParticleLighting::ALL.into_iter().find(|mode| Some(mode.as_str()) == chosen) {
            emitter.lighting = lighting;
            edits.structural = true;
        }
    });
}

/// Duration, rate, lifetime, and softness.
fn timing(ui: &mut PageUi<'_>, fields: &mut PageFields, emitter: &mut ParticleEmitterAsset, edits: &mut Edits) {
    field(ui, "Duration (s)", |ui| {
        let duration = PageNumber::new("emitter-duration", &mut emitter.duration).range(0.0, 30.0);
        edits.number(duration.without_slider().show(ui, fields));
    });
    field(ui, "Rate / s", |ui| {
        let rate = PageNumber::new("emitter-rate", &mut emitter.rate).range(0.0, 2000.0).step(1.0);
        edits.number(rate.without_slider().show(ui, fields));
    });
    field(ui, "Lifetime (s)", |ui| {
        let lifetime = PageNumber::new("emitter-lifetime", &mut emitter.lifetime).range(0.01, 30.0);
        edits.number(lifetime.without_slider().show(ui, fields));
    });
    field(ui, "Softness", |ui| {
        let softness = PageNumber::new("emitter-softness", &mut emitter.softness);
        let softness = softness.range(0.0, MAXIMUM_PARTICLE_SOFTNESS).step(0.1);
        edits.number(softness.without_slider().show(ui, fields));
    });
}

/// The light each particle carries.
fn light(ui: &mut PageUi<'_>, fields: &mut PageFields, emitter: &mut ParticleEmitterAsset, edits: &mut Edits) {
    let mut emits = emitter.light.is_some();
    if page::checkbox(ui, "light-enabled", "Emit Light", &mut emits) {
        edits.light = Some(emits);
    }
    ui.class("hint")
        .text("Each particle inherits its RGB color and alpha. Scripts can animate lightIntensity and lightRange.");
    let Some(light) = &mut emitter.light else {
        return;
    };
    grid(ui, "light-fields", |ui| {
        field(ui, "Intensity", |ui| {
            let intensity = PageNumber::new("light-intensity", &mut light.intensity).range(0.0, 1000.0).step(0.1);
            edits.number(intensity.without_slider().show(ui, fields));
        });
        field(ui, "Range", |ui| {
            let range = PageNumber::new("light-range", &mut light.range).range(0.01, 10000.0).step(1.0);
            edits.number(range.without_slider().show(ui, fields));
        });
    });
    // Off by default: every shadowed light renders six depth faces, so reserve it for a few lights.
    edits.structural |= page::checkbox(ui, "light-shadows", "Cast Shadows", &mut light.casts_shadow);
}

/// One row per burst: when, and how many particles.
fn bursts(ui: &mut PageUi<'_>, fields: &mut PageFields, bursts: &mut [ParticleBurst], edits: &mut Edits) {
    if !bursts.is_empty() {
        ui.class("joyfx-burst").id("burst-headings").element("div", |ui| {
            ui.class("field-label").text("Time (s)");
            ui.class("field-label").text("Count");
        });
    }
    for (index, burst) in bursts.iter_mut().enumerate() {
        ui.class("joyfx-burst").id(("burst", index)).element("div", |ui| {
            let time = PageNumber::new(&format!("burst-time:{index}"), &mut burst.time).minimum(0.0).show(ui, fields);
            edits.number(time);
            edits.number(count(ui, fields, &format!("burst-count:{index}"), &mut burst.count));
            let name = format!("burst-delete:{index}");
            if Action::new(&name, "").icon(icons::CLOSE).tone(Tone::Quiet).tip("Delete burst").clicked(ui) {
                edits.delete_burst = Some(index);
            }
        });
    }
    ui.class("joyfx-add-burst");
    edits.add_burst = Action::new("burst-add", "+ Add Burst").clicked(ui);
}

/// The emitters that trail behind and follow the death of each particle.
fn child_emission(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    emitter: &mut ParticleEmitterAsset,
    others: &[String],
    edits: &mut Edits,
) {
    grid(ui, "trail", |ui| {
        ui.class("wide");
        field(ui, "Trail Target", |ui| {
            let target = emitter.trail.as_ref().map(|trail| trail.emitter.as_str());
            edits.children.extend(target_menu(ui, "trail-target", target, others).map(|next| (ChildLink::Trail, next)));
        });
        field(ui, "Interval", |ui| match &mut emitter.trail {
            Some(trail) => {
                edits.number(PageNumber::new(TRAIL_FIELDS[0], &mut trail.interval).minimum(0.001).show(ui, fields));
            }
            None => disabled_number(ui, fields, TRAIL_FIELDS[0], "0.1"),
        });
        field(ui, "Trail Count", |ui| match &mut emitter.trail {
            Some(trail) => edits.number(count(ui, fields, TRAIL_FIELDS[1], &mut trail.count)),
            None => disabled_number(ui, fields, TRAIL_FIELDS[1], "1"),
        });
        field(ui, "Death Target", |ui| {
            let target = emitter.death.as_ref().map(|death| death.emitter.as_str());
            edits.children.extend(target_menu(ui, "death-target", target, others).map(|next| (ChildLink::Death, next)));
        });
        field(ui, "Death Count", |ui| match &mut emitter.death {
            Some(death) => edits.number(count(ui, fields, DEATH_FIELDS[0], &mut death.count)),
            None => disabled_number(ui, fields, DEATH_FIELDS[0], "1"),
        });
    });
}

/// Record property edits, then apply structural ones through the document.
fn apply(lab: &mut JoyfxEditor, fields: &mut PageFields, index: usize, edits: Edits) {
    lab.property_edited(edits.property);

    let mut structural = edits.structural;
    let mut discard = |names: &[&str]| names.iter().for_each(|name| fields.discard(name));
    if let Some(renderer) = edits.renderer {
        document::set_renderer(&mut lab.asset_mut().emitters[index], renderer);
        discard(&TEXTURE_FIELDS);
        structural = true;
    }
    if let Some(enabled) = edits.light {
        document::set_light_enabled(&mut lab.asset_mut().emitters[index], enabled);
        discard(&LIGHT_FIELDS);
        structural = true;
    }
    for (link, target) in edits.children {
        document::set_child_target(&mut lab.asset_mut().emitters[index], link, target.as_deref());
        discard(if link == ChildLink::Trail { &TRAIL_FIELDS } else { &DEATH_FIELDS });
        structural = true;
    }
    // Rows are named by position, so a draft must be repaired before positions move.
    if (edits.add_burst || edits.delete_burst.is_some()) && lab.require_valid_drafts().is_ok() {
        let emitter = &mut lab.asset_mut().emitters[index];
        if let Some(burst) = edits.delete_burst {
            emitter.bursts.remove(burst);
        }
        if edits.add_burst {
            document::add_burst(emitter);
        }
        structural = true;
    }
    if structural {
        lab.structure_changed();
    }
}

/// What a blend mode does, for its menu entry.
fn blend_help(blend: ParticleBlend) -> &'static str {
    match blend {
        ParticleBlend::Alpha => "Straight alpha: the color covers what is behind by its alpha.",
        ParticleBlend::Additive => "Additive: color times alpha adds light and never darkens; drawn unsorted.",
        ParticleBlend::Premultiplied => "Premultiplied: alpha sets how much is hidden, color how much light is added.",
    }
}

/// What a lighting mode does, for its menu entry.
fn lighting_help(lighting: ParticleLighting) -> &'static str {
    match lighting {
        ParticleLighting::Unlit => "Unlit: the color shows as authored, for fire, sparks, and other light sources.",
        ParticleLighting::Lit => "Lit: ambient, sun, and point lights shade the color, for smoke, dust, and debris.",
    }
}

/// Two columns of labeled fields.
fn grid(ui: &mut PageUi<'_>, id: &str, contents: impl FnOnce(&mut PageUi<'_>)) {
    ui.class("joyfx-fields").id(id).element("div", contents);
}

/// A control with its label above it. Classes given to `ui` before this call are kept.
fn field(ui: &mut PageUi<'_>, label: &str, contents: impl FnOnce(&mut PageUi<'_>)) {
    ui.class("joyfx-field").id(label).element("div", |ui| {
        ui.class("field-label").text(label);
        contents(ui);
    });
}

/// A small section title.
fn section(ui: &mut PageUi<'_>, title: &str) {
    ui.class("joyfx-section").id(title).element("h3", |ui| ui.text(title));
}

/// A whole-number field of at least one for a `u32` document value.
fn count(ui: &mut PageUi<'_>, fields: &mut PageFields, name: &str, value: &mut u32) -> PageEdit {
    let mut number = f64::from(*value);
    let field = PageNumber::new(name, &mut number).range(1.0, MAXIMUM_COUNT).integer().without_slider();
    let edit = field.show(ui, fields);
    if edit.changed {
        *value = number as u32;
    }
    edit
}

/// The value a field would show when its link is off.
fn disabled_number(ui: &mut PageUi<'_>, fields: &mut PageFields, name: &str, text: &str) {
    TextField::new(name, text).enabled(false).show(ui, fields);
}

/// A child-target menu: `None` or another emitter's ID. Returns the new choice when it changed.
fn target_menu(ui: &mut PageUi<'_>, name: &str, current: Option<&str>, others: &[String]) -> Option<Option<String>> {
    let options = others.iter().map(|other| (other.as_str(), other.as_str()));
    let chosen = page::choice(ui, name, current.unwrap_or_default(), std::iter::once(("", "None")).chain(options))?;
    Some((!chosen.is_empty()).then(|| chosen.to_owned()))
}
