// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Building a document's material at export resolution and encoding the chosen formats.

use super::engine_material::{
    EngineMaterial,
    EngineMaterialProblem,
    MATERIAL_FILE_EXTENSION,
    check_engine_material,
    engine_material_name,
};
use super::form_instance::{
    FORM_INSTANCE_EXTENSION,
    OLD_SWATCH_FORMAT,
    SWATCH_FORMAT,
    create_form_swatch,
};
use super::maps::{
    self,
    EngineMaps,
    ImageEncoding,
    MapLayout,
    MapPixels,
    encode_height_png,
    encode_map_png,
    uniform_value,
};
use super::materialx::{
    MaterialXConstants,
    MaterialXMaps,
    create_materialx,
};
use super::names::slug;
use crate::bake::{
    BakeOptions,
    BakeSettings,
    BakedMaps,
    bake_material,
};
use crate::constants::{
    node_type,
    port,
};
use crate::document::{
    MaterialDocument,
    document_name,
    output_node_id,
    serialize_material_document,
};
use crate::gpu::executor::{
    MaterialExecutor,
    MaterialScene,
};
use crate::gpu::lab_gpu::LabGpu;
use crate::gpu::readback::{
    read_field,
    read_rgba8,
};
use crate::gpu::textures::{
    FieldKind,
    NodeValue,
};
use crate::nodes::LabRegistry;
use joy_engine::node_graph::io::ZipEntry;
use joy_engine::node_graph::{
    EvaluateOptions,
    resolve_params,
};
use std::sync::Arc;

pub use super::maps::{
    BudgetLine,
    EngineBuild,
};

/// What an export can contain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ExportFormat {
    Engine,
    /// The swatch: a FORM instance (`.forminst`).
    FormInstance,
    Maps,
    Materialx,
    Document,
}

impl ExportFormat {
    pub const ALL: [ExportFormat; 5] = [
        ExportFormat::Engine,
        ExportFormat::FormInstance,
        ExportFormat::Maps,
        ExportFormat::Materialx,
        ExportFormat::Document,
    ];

    pub fn id(self) -> &'static str {
        match self {
            ExportFormat::Engine => "engine",
            ExportFormat::FormInstance => SWATCH_FORMAT,
            ExportFormat::Maps => "maps",
            ExportFormat::Materialx => "materialx",
            ExportFormat::Document => "document",
        }
    }

    /// The format an id names; the swatch's old id (`formlab`) still works.
    pub fn from_id(id: &str) -> Option<ExportFormat> {
        if id == OLD_SWATCH_FORMAT {
            return Some(ExportFormat::FormInstance);
        }
        ExportFormat::ALL.into_iter().find(|format| format.id() == id)
    }
}

/// Normal map conventions for the PNG maps. The engine (and glTF, Blender, Unity) read OpenGL; Unreal and some others
/// read DirectX (green flipped). Engine materials and FORM instances are always OpenGL.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NormalFormat {
    #[default]
    OpenGl,
    DirectX,
}

impl NormalFormat {
    pub fn id(self) -> &'static str {
        match self {
            NormalFormat::OpenGl => "opengl",
            NormalFormat::DirectX => "directx",
        }
    }

    pub fn from_id(id: &str) -> Option<NormalFormat> {
        [NormalFormat::OpenGl, NormalFormat::DirectX].into_iter().find(|format| format.id() == id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExportOptions {
    pub resolution: u32,
    pub formats: Vec<ExportFormat>,
    pub encoding: ImageEncoding,
    pub normal_format: NormalFormat,
}

impl ExportOptions {
    fn has(&self, format: ExportFormat) -> bool {
        self.formats.contains(&format)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExportResult {
    /// The ZIP's top-level folder.
    pub folder: String,
    pub entries: Vec<ZipEntry>,
    pub engine_material: Option<EngineMaterial>,
    pub budget: Vec<BudgetLine>,
    pub problems: Vec<EngineMaterialProblem>,
    pub notes: Vec<String>,
}

// Map file names: {slug}_{suffix}.png, the pattern Joy Material Gen used.
mod map_suffix {
    pub const BASE_COLOR: &str = "basecolor";
    pub const NORMAL: &str = "normal";
    pub const ROUGHNESS: &str = "roughness";
    pub const METALLIC: &str = "metallic";
    pub const OCCLUSION: &str = "ao";
    pub const HEIGHT: &str = "height";
    pub const EMISSIVE: &str = "emissive";
    pub const ORM: &str = "orm";
}

/// The baked maps on the CPU.
#[derive(Clone, Debug, PartialEq)]
pub struct BakedPixels {
    pub base_color: MapPixels,
    pub normal: MapPixels,
    pub orm: MapPixels,
    pub emissive: MapPixels,
    pub height: Vec<f32>,
}

/// Build a document's material at the export resolution and encode the chosen formats. Evaluation runs without caching,
/// so only the Material Output (and its detail normal) stay in memory. `on_progress` gets status text while working.
pub fn build_export(
    gpu: &Arc<LabGpu>,
    registry: &Arc<LabRegistry>,
    document: &MaterialDocument,
    options: &ExportOptions,
    on_progress: &mut dyn FnMut(&str),
) -> Result<ExportResult, String> {
    let output_id = output_node_id(document).ok_or("Add a Material Output node to export.")?.to_owned();
    let output_node = document.graph.node(&output_id).expect("the output node exists");
    let normal_edge = document.graph.input_edge(&output_id, port::NORMAL).cloned();
    let mut targets = vec![output_id.clone()];
    if let Some(edge) = &normal_edge {
        targets.push(edge.from.node.clone());
    }

    // Build.
    on_progress(&format!("Building at {}²…", options.resolution));
    let mut executor = MaterialExecutor::new(Arc::clone(gpu), Arc::clone(registry), false);
    let scene = MaterialScene::of_document(document, options.resolution);
    executor.evaluate(
        &scene,
        EvaluateOptions {
            targets: Some(&targets),
            ..Default::default()
        },
    );
    let result = executor.result(&output_id);
    match result {
        None => return Err("The Material Output can't build: not evaluated".into()),
        Some(result) => {
            if let Some(error) = &result.error {
                return Err(format!("The Material Output can't build: {error}"));
            }
        }
    }
    let Some(NodeValue::Material(material)) = executor.value(&output_id, None).cloned() else {
        return Err("The Material Output has no material.".into());
    };
    let detail_normal = normal_edge
        .as_ref()
        .and_then(|edge| executor.value(&edge.from.node, Some(&edge.from.port)))
        .and_then(|value| value.as_field())
        .filter(|field| field.kind() == FieldKind::Color)
        .cloned();

    on_progress("Baking normals and occlusion…");
    let definition = registry.get(node_type::OUTPUT).expect("the registry has the output node");
    let settings = BakeSettings::from_params(&resolve_params(&definition.params, &output_node.params));
    let maps = bake_material(BakeOptions {
        gpu,
        frame_uniform: executor.current_frame_uniform().expect("the executor evaluated a frame"),
        empty_uniform: executor.empty_uniform(),
        material: &material,
        detail_normal: detail_normal.as_ref(),
        settings,
        size: Some(options.resolution),
    })?;

    on_progress("Reading maps back…");
    let pixels = read_maps(gpu, &maps)?;
    let name = document_name(document);
    encode_export(document, name, &pixels, &maps, options, on_progress)
}

/// The baked maps on the CPU.
pub fn read_maps(gpu: &LabGpu, maps: &BakedMaps) -> Result<BakedPixels, String> {
    let size = maps.size;
    let read = |texture: &joy_engine::compute::wgpu::Texture| -> Result<MapPixels, String> {
        Ok(MapPixels {
            size,
            rgba: read_rgba8(gpu, texture, 0, size, size)?,
        })
    };
    Ok(BakedPixels {
        base_color: read(&maps.base_color)?,
        normal: read(&maps.normal)?,
        orm: read(&maps.orm)?,
        emissive: read(&maps.emissive)?,
        height: read_field(gpu, &maps.height)?.data,
    })
}

/// Encode baked pixels into the chosen formats (everything after the GPU).
pub fn encode_export(
    document: &MaterialDocument,
    name: &str,
    pixels: &BakedPixels,
    maps: &BakedMaps,
    options: &ExportOptions,
    on_progress: &mut dyn FnMut(&str),
) -> Result<ExportResult, String> {
    let folder = slug(name);
    let mut entries = Vec::new();
    let mut notes = Vec::new();
    let mut add = |path: &str, data: Vec<u8>| entries.push(ZipEntry::new(format!("{folder}/{path}"), data));

    // The engine material: needed for itself and for the swatch.
    let mut engine_material = None;
    let mut budget = Vec::new();
    let mut problems = Vec::new();
    if options.has(ExportFormat::Engine) || options.has(ExportFormat::FormInstance) {
        on_progress("Encoding the engine material…");
        let built = build_engine_material(name, pixels, &maps.settings, options.encoding)?;
        problems = check_engine_material(&built.material);
        notes.extend(built.notes);
        budget = built.budget;
        if options.has(ExportFormat::Engine) {
            add(&format!("{folder}{MATERIAL_FILE_EXTENSION}"), built.material.to_file_text().into_bytes());
        }
        if options.has(ExportFormat::FormInstance) {
            let swatch = create_form_swatch(name, &built.material, document.settings.tile_size, "Material Lab");
            add(&format!("{folder}{FORM_INSTANCE_EXTENSION}"), swatch.to_text().into_bytes());
        }
        engine_material = Some(built.material);
    }

    // PNG maps (and MaterialX, which points at them).
    let file = |suffix: &str| format!("maps/{folder}_{suffix}.png");
    if options.has(ExportFormat::Maps) || options.has(ExportFormat::Materialx) {
        on_progress("Encoding PNG maps…");
        let has_alpha = uniform_value(&pixels.base_color, &[3]).is_none_or(|value| value[0] != 1.0);
        let normal = if options.normal_format == NormalFormat::DirectX {
            flip_green(&pixels.normal)
        } else {
            pixels.normal.clone()
        };
        let base_layout = if has_alpha { MapLayout::Rgba } else { MapLayout::Rgb };
        add(&file(map_suffix::BASE_COLOR), encode_map_png(&pixels.base_color, base_layout));
        add(&file(map_suffix::NORMAL), encode_map_png(&normal, MapLayout::Rgb));
        add(&file(map_suffix::ROUGHNESS), encode_map_png(&pixels.orm, MapLayout::Green));
        add(&file(map_suffix::METALLIC), encode_map_png(&pixels.orm, MapLayout::Blue));
        add(&file(map_suffix::OCCLUSION), encode_map_png(&pixels.orm, MapLayout::Red));
        add(&file(map_suffix::ORM), encode_map_png(&pixels.orm, MapLayout::Rgb));
        add(&file(map_suffix::EMISSIVE), encode_map_png(&pixels.emissive, MapLayout::Rgb));
        add(&file(map_suffix::HEIGHT), encode_height_png(maps.size, &pixels.height));
        if options.normal_format == NormalFormat::DirectX {
            notes.push(
                "The PNG normal map uses the DirectX convention (green flipped); engine and FORM instance exports stay OpenGL."
                    .to_owned(),
            );
        }
    }
    if options.has(ExportFormat::Materialx) {
        let emissive_uniform = uniform_value(&pixels.emissive, &[0, 1, 2]);
        let alpha = uniform_value(&pixels.base_color, &[3]).map_or(1.0, |value| value[0]);
        let black = emissive_uniform.is_some_and(|value| value.iter().all(|channel| *channel == 0.0));
        let materialx = create_materialx(
            &engine_material_name(name),
            &MaterialXMaps {
                base_color: Some(file(map_suffix::BASE_COLOR)),
                normal: Some(file(map_suffix::NORMAL)),
                orm: Some(file(map_suffix::ORM)),
                emissive: (!black).then(|| file(map_suffix::EMISSIVE)),
            },
            &MaterialXConstants {
                base_color: [1.0; 3],
                metallic: 1.0,
                roughness: 1.0,
                emissive: [0.0; 3],
                alpha,
            },
        );
        add(&format!("{folder}.mtlx"), materialx.into_bytes());
    }
    if options.has(ExportFormat::Document) {
        add(&format!("{folder}.materiallab"), serialize_material_document(document).into_bytes());
    }
    add("README.txt", readme(name, &folder, options, maps.size, engine_material.as_ref()).into_bytes());
    Ok(ExportResult {
        folder,
        entries,
        engine_material,
        budget,
        problems,
        notes,
    })
}

/// The engine material for baked maps (see [`crate::export::maps::build_engine_material`]): channels that are the same
/// everywhere become factors instead of textures.
pub fn build_engine_material(
    name: &str,
    pixels: &BakedPixels,
    settings: &BakeSettings,
    encoding: ImageEncoding,
) -> Result<EngineBuild, String> {
    let maps = EngineMaps {
        base_color: &pixels.base_color,
        normal: &pixels.normal,
        orm: &pixels.orm,
        emissive: &pixels.emissive,
    };
    maps::build_engine_material(name, &maps, settings.alpha_mode, settings.alpha_cutoff, encoding)
}

fn flip_green(map: &MapPixels) -> MapPixels {
    let mut rgba = map.rgba.clone();
    for texel in rgba.as_chunks_mut::<4>().0 {
        texel[1] = 255 - texel[1];
    }
    MapPixels {
        size: map.size,
        rgba,
    }
}

fn readme(name: &str, folder: &str, options: &ExportOptions, size: u32, material: Option<&EngineMaterial>) -> String {
    let mut lines = vec![format!("{name} — exported from Material Lab at {size} × {size}."), String::new()];
    if let Some(material) = material.filter(|_| options.has(ExportFormat::FormInstance)) {
        lines.push(format!("{folder}{FORM_INSTANCE_EXTENSION}"));
        lines.push(format!(
            "  Open in FORM EDITOR or Joy Editor: the material \"{}\" on a sphere and a ground tile.",
            material.name
        ));
        lines.push(format!(
            "  In a FORM script, material(geometry, \"{}\") gives geometry the material.",
            material.name
        ));
        lines.push(String::new());
    }
    if material.is_some() && options.has(ExportFormat::Engine) {
        lines.push(format!("{folder}.material.json"));
        lines.push("  A joy-engine material record with its maps embedded: an entry for a .forminst".into());
        lines.push("  instance's \"materials\" (materiallab --add-to puts it in one), or for the engine's".into());
        lines.push("  form::read_materials.".into());
        lines.push(String::new());
    }
    if options.has(ExportFormat::Maps) {
        lines.push("maps/".into());
        lines.push("  basecolor (sRGB, alpha = opacity), normal (tangent space), roughness, metallic, ao,".into());
        lines.push(
            "  orm (occlusion, roughness, metallic packed as glTF reads them), height (16-bit), emissive.".into(),
        );
        lines.push(String::new());
    }
    if options.has(ExportFormat::Materialx) {
        lines.push(format!("{folder}.mtlx"));
        lines.push("  MaterialX 1.39 gltf_pbr material reading the PNG maps, for DCC tools.".into());
        lines.push(String::new());
    }
    if options.has(ExportFormat::Document) {
        lines.push(format!("{folder}.materiallab"));
        lines.push("  The editable node graph; open it in Material Lab.".into());
        lines.push(String::new());
    }
    lines.join("\n")
}
