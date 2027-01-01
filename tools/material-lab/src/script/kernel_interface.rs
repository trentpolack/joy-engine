// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! How each kind of script kernel meets the GPU runtime: the textures it binds (in the kernel binding order: reads from
//! binding 2, then writes), how the binding's fields start, and how they're stored at the end.

use super::constants::ScriptKind;
use super::targets::field;
use crate::gpu::kernel::WriteFormat;

/// The generated compute entry point.
pub const SCRIPT_ENTRY: &str = "scriptMain";

/// Material channels a material script reads, in binding order.
pub mod material_channel {
    pub const ALBEDO: &str = "albedo";
    pub const SURFACE: &str = "surface";
    pub const EMISSIVE: &str = "emissive";
}

/// A script kernel's bindings. `reads` names what each read binding holds: an input port id, or a material channel.
#[derive(Clone, Copy, Debug)]
pub struct ScriptKernelLayout {
    pub reads: &'static [&'static str],
    pub writes: &'static [WriteFormat],
}

pub const PIXEL_LAYOUT: ScriptKernelLayout = ScriptKernelLayout {
    reads: &["a", "b", "c", "d"],
    writes: &[WriteFormat::Rgba32Float, WriteFormat::R32Float],
};

pub const MATERIAL_LAYOUT: ScriptKernelLayout = ScriptKernelLayout {
    reads: &[material_channel::ALBEDO, material_channel::SURFACE, material_channel::EMISSIVE, "a", "b"],
    writes: &[WriteFormat::Rgba32Float, WriteFormat::Rgba32Float, WriteFormat::Rgba32Float],
};

/// The binding layout for a script kind.
pub fn script_kernel_layout(kind: ScriptKind) -> ScriptKernelLayout {
    match kind {
        ScriptKind::Pixel => PIXEL_LAYOUT,
        ScriptKind::Material => MATERIAL_LAYOUT,
    }
}

// Half floats overflow to infinity past this.
const HALF_MAX: &str = "65504.0";

/// Builds a script kernel's field declarations from the wrangled input's texel variable.
pub type FieldDeclarations = Box<dyn Fn(&str) -> Vec<String>>;

/// The WGSL a kernel kind needs around the script's own statements.
pub struct KernelInterface {
    /// Texture declarations, from binding 2.
    pub bindings: Vec<String>,
    /// The texture whose size is the dispatch size.
    pub size_texture: String,
    /// Per-texel reads the field initialisers use (e.g. the material's surface).
    pub reads: Vec<String>,
    /// Declarations of every field, given the wrangled input's texel variable.
    pub fields: FieldDeclarations,
    /// Stores of the final field values.
    pub stores: Vec<String>,
}

/// The generated name of the texture behind a read binding.
pub fn texture_name(read: &str) -> String {
    format!("t_{read}")
}

/// The generated name of an input's texel at the current position.
pub fn input_texel_name(input: &str) -> String {
    format!("i_{input}")
}

/// The generated name of a binding field.
pub fn field_name(field: &str) -> String {
    format!("f_{field}")
}

/// The kernel interface for a script kind.
pub fn kernel_interface(kind: ScriptKind) -> KernelInterface {
    let layout = script_kernel_layout(kind);
    let write_names: &[&str] =
        if kind == ScriptKind::Material { &["o_albedo", "o_surface", "o_emissive"] } else { &["o_color", "o_gray"] };
    let mut bindings = Vec::new();
    let mut binding = 2;
    for read in layout.reads {
        bindings.push(format!("@group(0) @binding({binding}) var {}: texture_2d<f32>;", texture_name(read)));
        binding += 1;
    }
    for (index, format) in layout.writes.iter().enumerate() {
        bindings.push(format!(
            "@group(0) @binding({binding}) var {}: texture_storage_2d<{}, write>;",
            write_names[index],
            format.wgsl_name()
        ));
        binding += 1;
    }

    let common = vec![
        format!("let {} = vec3f(uv, 0.0);", field_name(field::UV)),
        format!("let {} = 1.0/f32(size.x);", field_name(field::TEXEL)),
    ];
    if kind == ScriptKind::Material {
        let surface = "m_surface";
        return KernelInterface {
            bindings,
            size_texture: write_names[0].to_owned(),
            reads: vec![format!("let {surface} = sampleWrapped({}, uv);", texture_name(material_channel::SURFACE))],
            fields: Box::new(move |_| {
                let mut lines = common.clone();
                lines.extend([
                    format!(
                        "var {} = sampleWrapped({}, uv);",
                        field_name(field::BASE_COLOR),
                        texture_name(material_channel::ALBEDO)
                    ),
                    format!("var {} = {surface}.x;", field_name(field::HEIGHT)),
                    format!("var {} = {surface}.y;", field_name(field::ROUGHNESS)),
                    format!("var {} = {surface}.z;", field_name(field::METALLIC)),
                    format!("var {} = {surface}.w;", field_name(field::OCCLUSION)),
                    format!(
                        "var {} = sampleWrapped({}, uv);",
                        field_name(field::EMISSIVE),
                        texture_name(material_channel::EMISSIVE)
                    ),
                ]);
                lines
            }),
            // Every channel is clamped to 0…1, which every material node expects.
            stores: vec![
                format!(
                    "textureStore(o_albedo, id.xy, clamp(scriptFinite4({}), vec4f(0.0), vec4f(1.0)));",
                    field_name(field::BASE_COLOR)
                ),
                format!(
                    "let surfaceOut = vec4f({}, {}, {}, {});",
                    field_name(field::HEIGHT),
                    field_name(field::ROUGHNESS),
                    field_name(field::METALLIC),
                    field_name(field::OCCLUSION)
                ),
                "textureStore(o_surface, id.xy, clamp(scriptFinite4(surfaceOut), vec4f(0.0), vec4f(1.0)));".to_owned(),
                format!(
                    "textureStore(o_emissive, id.xy, vec4f(clamp(scriptFinite4({}).rgb, vec3f(0.0), vec3f(1.0)), 1.0));",
                    field_name(field::EMISSIVE)
                ),
            ],
        };
    }
    KernelInterface {
        bindings,
        size_texture: write_names[0].to_owned(),
        reads: Vec::new(),
        fields: Box::new(move |wrangled| {
            let mut lines = common.clone();
            lines.push(format!("var {} = {wrangled};", field_name(field::COLOR)));
            lines.push(format!("var {} = luminance({wrangled}.rgb);", field_name(field::VALUE)));
            lines
        }),
        // Colors may leave 0…1 (other nodes clamp what they need) but stay finite in half floats; non-finite results
        // are written as 0.
        stores: vec![
            format!(
                "textureStore(o_color, id.xy, clamp(scriptFinite4({}), vec4f(-{HALF_MAX}), vec4f({HALF_MAX})));",
                field_name(field::COLOR)
            ),
            format!("textureStore(o_gray, id.xy, vec4f(scriptFinite({}), 0.0, 0.0, 0.0));", field_name(field::VALUE)),
        ],
    }
}
