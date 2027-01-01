// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Joy Material Gen documents (.joymat) into Material Lab documents. Each Material Gen node becomes the closest
//! Material Lab node, with Material Gen's own defaults filled in where a file leaves a parameter out (they often differ
//! from Material Lab's) and sizes converted from Material Gen's units (mostly pixels at 512) to fractions of the tile.
//! Material Gen's Material Output, which takes each map on its own wire, becomes a Compose Material feeding a Material
//! Output. Every approximation is reported as one issue, so the editor can tell the artist what changed.

use crate::constants::{
    MATERIAL_FILE,
    node_type,
    port,
};
use crate::document::{
    MaterialDocument,
    metadata,
};
use crate::nodes::LabRegistry;
use crate::nodes::generate::linear_wave;
use crate::nodes::output::output_param;
use crate::settings::MaterialSettings;
use joy_engine::math::deterministic;
use joy_engine::node_graph::js;
use joy_engine::node_graph::{
    Graph,
    GraphFile,
    GraphIssue,
    GraphPosition,
    GraphSettings,
    IssueKind,
    POINT_LIMIT,
    ParamValue,
    ParamValues,
    PortRef,
    RampStop,
};
use serde_json::{
    Map,
    Value,
    json,
};
use std::collections::{
    BTreeMap,
    HashMap,
    HashSet,
};
use std::f64::consts::PI;

/// The Material Gen document wrapper.
pub mod materialgen_file {
    pub const FORMAT: &str = "joy-materialgen";
    pub const VERSION: u32 = 1;
    pub const EXTENSION: &str = ".joymat";
}

/// Material Gen node type ids (the retired Joy Material Gen's `MaterialGenCore/Nodes`).
pub mod materialgen_node {
    pub const UNIFORM_GRAY: &str = "materialgen.uniform.gray";
    pub const UNIFORM_COLOR: &str = "materialgen.uniform.color";
    pub const NOISE: &str = "materialgen.noise";
    pub const CELLS: &str = "materialgen.cells";
    pub const SHAPE: &str = "materialgen.shape";
    pub const GRADIENT: &str = "materialgen.gradient";
    pub const BRICKS: &str = "materialgen.bricks";
    pub const CHECKER: &str = "materialgen.checker";
    pub const SPLATTER: &str = "materialgen.splatter";
    pub const BLEND: &str = "materialgen.blend";
    pub const LEVELS: &str = "materialgen.levels";
    pub const INVERT: &str = "materialgen.invert";
    pub const BLUR: &str = "materialgen.blur";
    pub const TRANSFORM: &str = "materialgen.transform";
    pub const WARP: &str = "materialgen.warp";
    pub const DIRECTIONAL_WARP: &str = "materialgen.directionalWarp";
    pub const HISTOGRAM_SCAN: &str = "materialgen.histogramScan";
    pub const SLOPE_BLUR: &str = "materialgen.slopeBlur";
    pub const NORMAL: &str = "materialgen.normal";
    pub const AMBIENT_OCCLUSION: &str = "materialgen.ao";
    pub const CURVATURE: &str = "materialgen.curvature";
    pub const EDGE_DETECT: &str = "materialgen.edgeDetect";
    pub const GRADIENT_MAP: &str = "materialgen.gradientMap";
    pub const HSL: &str = "materialgen.hsl";
    pub const GRAYSCALE: &str = "materialgen.grayscale";
    pub const SPLIT: &str = "materialgen.split";
    pub const MERGE: &str = "materialgen.merge";
    pub const OUTPUT: &str = "materialgen.output";
}

use materialgen_node as mg;

// Material Gen port ids.
mod mg_port {
    pub const INPUT: &str = "input";
    pub const OUTPUT: &str = "output";
    pub const FOREGROUND: &str = "foreground";
    pub const BACKGROUND: &str = "background";
    pub const MASK: &str = "mask";
    pub const MAP: &str = "map";
    pub const SLOPE: &str = "slope";
    pub const PATTERN: &str = "pattern";
    pub const HEIGHT: &str = "height";
    pub const NORMAL: &str = "normal";
    pub const ID: &str = "id";
    pub const DISTANCE: &str = "distance";
    pub const CELLS: &str = "cells";
}

// Material Lab port ids that `port` doesn't name.
mod lab_port {
    pub const WARP_BY: &str = "by";
    pub const SLOPE: &str = "slope";
    pub const PATTERN: &str = "pattern";
}

// Material Gen's Material Output inputs.
mod mg_channel {
    pub const BASE_COLOR: &str = "baseColor";
    pub const NORMAL: &str = "normal";
    pub const ROUGHNESS: &str = "roughness";
    pub const METALLIC: &str = "metallic";
    pub const HEIGHT: &str = "height";
    pub const AMBIENT_OCCLUSION: &str = "ambientOcclusion";
    pub const EMISSIVE: &str = "emissive";
}

// Material Gen option ids the conversions branch on or fall back to.
mod mg_option {
    pub const PERLIN: &str = "perlin";
    pub const DISTANCE: &str = "f1";
    pub const EUCLIDEAN: &str = "euclidean";
    pub const CIRCLE: &str = "circle";
    pub const STAR: &str = "star";
    pub const LINEAR: &str = "linear";
    pub const RADIAL: &str = "radial";
    pub const ANGULAR: &str = "angular";
    pub const NORMAL_BLEND: &str = "normal";
    pub const LIGHTEN: &str = "max";
    pub const OPENGL: &str = "opengl";
    pub const DIRECTX: &str = "directx";
}

// Material Lab option ids the importer picks to match Material Gen.
mod lab_option {
    pub const FLAT_PROFILE: &str = "flat";
    pub const BEVEL_PROFILE: &str = "bevel";
    pub const ROUND_SPLAT: &str = "round";
    pub const SLOPE_WARP: &str = "slope";
    pub const BLUR_SMEAR: &str = "blur";
    pub const CUSTOM_RAMP: &str = "custom";
}

// Material Gen's settings keys and the defaults it falls back to.
const MG_SIZE: &str = "size";
const MG_SEED: &str = "seed";
const MG_DEFAULT_SIZE: f64 = 512.0;
const MG_MIN_SIZE: f64 = 8.0;
const MG_MAX_SIZE: f64 = 8192.0;

// Material Lab previews no larger than this while editing.
const PREVIEW_LIMIT: f64 = 512.0;

const DEFAULT_NAME: &str = "Imported material";

/// Factors from Material Gen's units to Material Lab's, measured against both apps' kernels.
mod conversion {
    /// Material Gen blur radii are pixels at 512 (they scale with the size); Material Lab's are fractions of the tile.
    pub const BLUR_REFERENCE: f64 = 512.0;
    /// Material Gen warps push 0.001 × intensity per unit of slope; Material Lab's slope mode pushes 0.1 × intensity.
    pub const WARP: f64 = 0.01;
    /// Material Gen shifts 0.01 × intensity where the map is white.
    pub const DIRECTIONAL_WARP: f64 = 0.01;
    /// Material Gen's slope blur walks 0.002 × intensity in all.
    pub const SLOPE_BLUR: f64 = 0.002;
    /// Material Gen's normal intensity 1 makes the height range 1/32 of the tile's width, which is what Material Lab's
    /// relief measures.
    pub const NORMAL_RELIEF: f64 = 1.0 / 32.0;
    /// The intensity Material Gen derives a normal from height with when the output's normal input is empty.
    pub const DERIVED_NORMAL_INTENSITY: f64 = 2.0;
    /// Material Gen's occlusion counts every rise within its radius at full weight, up to a 45° horizon; Material Lab's
    /// is cosine-weighted and fades with distance. A 3× wider reach and a relief of 4 × depth × radius matched Material
    /// Gen's bricks and cobblestones renders best.
    pub const OCCLUSION_REACH: f64 = 3.0;
    pub const OCCLUSION_RELIEF: f64 = 4.0;
    /// Material Gen's built-in splat fades from 0.6 to 1 of its radius; Material Lab's fades over `softness` × half the
    /// stamp.
    pub const SPLAT_SOFTNESS: f64 = 0.4;
    /// Material Lab's curvature reads the height against a Gaussian blur: h - blur ≈ -σ²/2 × Laplacian, with a gain of
    /// 8 per unit of strength.
    pub const CURVATURE_GAIN: f64 = 8.0;
    /// Material Gen's curvature multiplies the Laplacian (in texels) by intensity × size / 64.
    pub const CURVATURE_REFERENCE: f64 = 64.0;
}

// Angles, counts and channel weights closer than this to the requested value aren't worth a note.
const ANGLE_TOLERANCE: f64 = 0.5;
const COUNT_TOLERANCE: f64 = 0.01;
const WEIGHT_TOLERANCE: f64 = 0.01;

const DEGREES: f64 = PI / 180.0;

// Canvas layout: Material Lab nodes are a little wider than Material Gen's and much taller, so rows spread further
// apart than columns. The Material Output sits OUTPUT_STEP right of the Compose Material node.
const SCALE_X: f64 = 1.1;
const SCALE_Y: f64 = 1.2;
const OUTPUT_STEP: f64 = 240.0;

// The graph core's issue kinds, by what happened during the import.
const APPROXIMATED: IssueKind = IssueKind::ParamCoerced;
const UNSUPPORTED: IssueKind = IssueKind::UnknownType;
const MISSING_PORT: IssueKind = IssueKind::DanglingEdge;
const REFUSED_WIRE: IssueKind = IssueKind::InvalidEdge;
const SECOND_WIRE: IssueKind = IssueKind::DuplicateInput;
const SECOND_NODE: IssueKind = IssueKind::DuplicateNode;
const NO_OUTPUT: IssueKind = IssueKind::MissingInput;

// Material Gen node types whose look depends on random numbers, which Material Lab draws from its own generators.
const RANDOM_TYPES: [&str; 4] = [mg::NOISE, mg::CELLS, mg::BRICKS, mg::SPLATTER];

/// A decoded Material Gen parameter value.
#[derive(Clone, Debug, PartialEq)]
enum MgValue {
    Number(f64),
    Bool(bool),
    Text(String),
    Numbers(Vec<f64>),
    Ramp(Vec<MgStop>),
}

#[derive(Clone, Debug, PartialEq)]
struct MgStop {
    position: f64,
    /// RGBA, 0…1.
    color: Vec<f64>,
}

#[derive(Clone, Debug)]
struct MgNode {
    id: String,
    node_type: String,
    name: String,
    position: GraphPosition,
    params: HashMap<String, MgValue>,
}

#[derive(Clone, Debug)]
struct MgEdge {
    from: PortRef,
    to: PortRef,
}

/// What the importer needs from a `.joymat` file, already validated.
struct MgFile {
    name: String,
    size: f64,
    seed: f64,
    nodes: Vec<MgNode>,
    edges: Vec<MgEdge>,
    /// Node and edge entries left out because they were malformed or repeated.
    malformed: usize,
}

/// Typed reads of a Material Gen node's parameters, with the defaults the caller names (Material Gen's own) and
/// Material Gen's loose reading rules: ints from floats, bools from numbers.
struct MgParams<'a> {
    values: &'a HashMap<String, MgValue>,
}

impl MgParams<'_> {
    fn number(&self, id: &str, fallback: f64) -> f64 {
        match self.values.get(id) {
            Some(MgValue::Number(value)) => *value,
            Some(MgValue::Bool(value)) => f64::from(u8::from(*value)),
            _ => fallback,
        }
    }

    fn int(&self, id: &str, fallback: f64) -> f64 {
        js::round(self.number(id, fallback))
    }

    fn bool(&self, id: &str, fallback: bool) -> bool {
        match self.values.get(id) {
            Some(MgValue::Bool(value)) => *value,
            Some(MgValue::Number(value)) => js::round(*value) != 0.0,
            _ => fallback,
        }
    }

    fn option(&self, id: &str, fallback: &str) -> String {
        match self.values.get(id) {
            Some(MgValue::Text(value)) => value.clone(),
            _ => fallback.to_owned(),
        }
    }

    /// A color or vector: a list of numbers.
    fn numbers(&self, id: &str, fallback: &[f64]) -> Vec<f64> {
        match self.values.get(id) {
            Some(MgValue::Numbers(values)) => values.clone(),
            Some(MgValue::Ramp(stops)) if stops.is_empty() => Vec::new(),
            _ => fallback.to_vec(),
        }
    }

    /// A color ramp, sorted by position as Material Gen reads it.
    fn ramp(&self, id: &str, fallback: &[MgStop]) -> Vec<MgStop> {
        let mut stops = match self.values.get(id) {
            Some(MgValue::Ramp(stops)) => stops.clone(),
            Some(MgValue::Numbers(values)) if values.is_empty() => Vec::new(),
            _ => fallback.to_vec(),
        };
        stops.sort_by(|a, b| (a.position - b.position).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal));
        stops
    }
}

/// What a parameter conversion can see besides the node's own parameters.
struct ConversionContext {
    /// Material Gen's document size, in pixels.
    size: f64,
    /// One sentence per approximation, about this node.
    notes: Vec<String>,
}

type ParamsFn = fn(&MgParams, &mut ConversionContext) -> ParamValues;

/// How one Material Gen node type becomes a Material Lab node.
struct NodeConversion {
    /// Material Gen's title, for messages about unnamed nodes.
    title: &'static str,
    node_type: &'static str,
    /// Material Gen port id to Material Lab port id.
    inputs: &'static [(&'static str, &'static str)],
    outputs: &'static [(&'static str, &'static str)],
    params: ParamsFn,
}

fn port_map(ports: &[(&'static str, &'static str)], id: &str) -> Option<&'static str> {
    ports.iter().find(|(from, _)| *from == id).map(|(_, to)| *to)
}

const NO_PORTS: &[(&str, &str)] = &[];
const SINGLE_INPUT: &[(&str, &str)] = &[(mg_port::INPUT, port::IN)];
const SINGLE_OUTPUT: &[(&str, &str)] = &[(mg_port::OUTPUT, port::OUT)];
const HEIGHT_INPUT: &[(&str, &str)] = &[(mg_port::HEIGHT, port::IN)];
const WARP_INPUTS: &[(&str, &str)] = &[(mg_port::INPUT, port::IN), (mg_port::MAP, lab_port::WARP_BY)];
const CHANNEL_PORTS: &[(&str, &str)] = &[("r", "r"), ("g", "g"), ("b", "b"), ("a", "a")];

// Material Gen noise kinds and the Material Lab styles built the same way.
const NOISE_STYLE: [(&str, &str); 4] =
    [(mg_option::PERLIN, "fbm"), ("value", "value"), ("ridged", "ridged"), ("turbulence", "billow")];

// Material Gen's Uniform Color default (#FF6224).
const DEFAULT_UNIFORM_COLOR: [f64; 4] = [1.0, 0x62 as f64 / 255.0, 0x24 as f64 / 255.0, 1.0];

const LUMINANCE_WEIGHTS: [f64; 3] = [0.2126, 0.7152, 0.0722];

// Grayscale weightings Material Lab offers, as normalized channel weights.
const GRAY_CHANNELS: [(&str, [f64; 3]); 5] = [
    ("luminance", LUMINANCE_WEIGHTS),
    ("average", [1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0]),
    ("red", [1.0, 0.0, 0.0]),
    ("green", [0.0, 1.0, 0.0]),
    ("blue", [0.0, 0.0, 1.0]),
];

/// Material Gen's Material Output channels as Compose Material inputs, with Material Gen's values for an unwired
/// channel.
fn output_channels() -> [(&'static str, &'static str, ParamValue); 6] {
    [
        (mg_channel::BASE_COLOR, "baseColor", ParamValue::Numbers(vec![0.5, 0.5, 0.5])),
        (mg_channel::HEIGHT, port::HEIGHT, ParamValue::Number(0.5)),
        (mg_channel::ROUGHNESS, "roughness", ParamValue::Number(0.5)),
        (mg_channel::METALLIC, "metallic", ParamValue::Number(0.0)),
        (mg_channel::AMBIENT_OCCLUSION, "occlusion", ParamValue::Number(1.0)),
        (mg_channel::EMISSIVE, "emissive", ParamValue::Numbers(vec![0.0, 0.0, 0.0])),
    ]
}

fn conversion(node_type: &str) -> Option<NodeConversion> {
    let entry = |title, node_type, inputs, outputs, params| NodeConversion {
        title,
        node_type,
        inputs,
        outputs,
        params,
    };
    Some(match node_type {
        mg::UNIFORM_GRAY => entry("Uniform Gray", node_type::UNIFORM_GRAY, NO_PORTS, SINGLE_OUTPUT, |p, _| {
            values([("value", p.number("value", 0.5).into())])
        }),
        mg::UNIFORM_COLOR => {
            entry("Uniform Color", node_type::UNIFORM_COLOR, NO_PORTS, SINGLE_OUTPUT, uniform_color_params)
        }
        mg::NOISE => entry("Noise", node_type::NOISE, NO_PORTS, SINGLE_OUTPUT, noise_params),
        mg::CELLS => entry(
            "Cells",
            node_type::CELLS,
            NO_PORTS,
            &[(mg_port::DISTANCE, port::OUT), (mg_port::CELLS, port::ID)],
            cells_params,
        ),
        mg::SHAPE => entry("Shape", node_type::SHAPE, NO_PORTS, SINGLE_OUTPUT, shape_params),
        mg::GRADIENT => entry("Gradient", node_type::GRADIENT, NO_PORTS, SINGLE_OUTPUT, gradient_params),
        mg::BRICKS => entry(
            "Bricks",
            node_type::BRICKS,
            NO_PORTS,
            &[(mg_port::HEIGHT, port::HEIGHT), (mg_port::ID, port::ID)],
            bricks_params,
        ),
        mg::CHECKER => entry("Checker", node_type::CHECKER, NO_PORTS, SINGLE_OUTPUT, checker_params),
        mg::SPLATTER => entry(
            "Splatter",
            node_type::SPLATTER,
            &[(mg_port::PATTERN, lab_port::PATTERN)],
            SINGLE_OUTPUT,
            splatter_params,
        ),
        mg::BLEND => entry(
            "Blend",
            node_type::BLEND,
            &[(mg_port::BACKGROUND, port::A), (mg_port::FOREGROUND, port::B), (mg_port::MASK, port::MASK)],
            SINGLE_OUTPUT,
            |p, _| {
                values([
                    ("mode", p.option("mode", mg_option::NORMAL_BLEND).into()),
                    ("opacity", p.number("opacity", 1.0).into()),
                ])
            },
        ),
        mg::LEVELS => entry("Levels", node_type::LEVELS, SINGLE_INPUT, SINGLE_OUTPUT, levels_params),
        mg::INVERT => entry("Invert", node_type::INVERT, SINGLE_INPUT, SINGLE_OUTPUT, |_, _| ParamValues::new()),
        mg::BLUR => entry("Blur", node_type::BLUR, SINGLE_INPUT, SINGLE_OUTPUT, |p, _| {
            values([("radius", (p.number("radius", 4.0) / conversion::BLUR_REFERENCE).into())])
        }),
        mg::TRANSFORM => entry("Transform", node_type::TRANSFORM, SINGLE_INPUT, SINGLE_OUTPUT, transform_params),
        mg::WARP => entry("Warp", node_type::WARP, WARP_INPUTS, SINGLE_OUTPUT, |p, _| {
            values([
                ("mode", lab_option::SLOPE_WARP.into()),
                ("intensity", (p.number("intensity", 10.0) * conversion::WARP).into()),
            ])
        }),
        mg::DIRECTIONAL_WARP => {
            entry("Directional Warp", node_type::DIRECTIONAL_WARP, WARP_INPUTS, SINGLE_OUTPUT, |p, _| {
                values([
                    ("angle", p.number("angle", 0.0).into()),
                    ("intensity", (p.number("intensity", 5.0) * conversion::DIRECTIONAL_WARP).into()),
                ])
            })
        }
        mg::HISTOGRAM_SCAN => {
            entry("Histogram Scan", node_type::HISTOGRAM_SCAN, SINGLE_INPUT, SINGLE_OUTPUT, |p, _| {
                values([("position", p.number("position", 0.5).into()), ("contrast", p.number("contrast", 0.5).into())])
            })
        }
        mg::SLOPE_BLUR => entry(
            "Slope Blur",
            node_type::SLOPE_BLUR,
            &[(mg_port::INPUT, port::IN), (mg_port::SLOPE, lab_port::SLOPE)],
            SINGLE_OUTPUT,
            slope_blur_params,
        ),
        mg::NORMAL => {
            entry("Height to Normal", node_type::NORMAL, HEIGHT_INPUT, &[(mg_port::NORMAL, port::OUT)], |p, _| {
                values([
                    ("relief", (normal_intensity(p) * conversion::NORMAL_RELIEF).into()),
                    ("format", p.option("format", mg_option::OPENGL).into()),
                ])
            })
        }
        mg::AMBIENT_OCCLUSION => {
            entry("Ambient Occlusion", node_type::OCCLUSION, HEIGHT_INPUT, SINGLE_OUTPUT, occlusion_params)
        }
        mg::CURVATURE => entry("Curvature", node_type::CURVATURE, HEIGHT_INPUT, SINGLE_OUTPUT, curvature_params),
        mg::EDGE_DETECT => {
            entry("Edge Detect", node_type::EDGE_DETECT, SINGLE_INPUT, SINGLE_OUTPUT, edge_detect_params)
        }
        mg::GRADIENT_MAP => {
            entry("Gradient Map", node_type::GRADIENT_MAP, SINGLE_INPUT, SINGLE_OUTPUT, gradient_map_params)
        }
        mg::HSL => entry("HSL", node_type::HSL, SINGLE_INPUT, SINGLE_OUTPUT, |p, _| {
            values([
                ("hue", p.number("hue", 0.0).into()),
                ("saturation", p.number("saturation", 1.0).into()),
                ("lightness", p.number("lightness", 0.0).into()),
            ])
        }),
        mg::GRAYSCALE => entry("Grayscale", node_type::GRAYSCALE, SINGLE_INPUT, SINGLE_OUTPUT, grayscale_params),
        mg::SPLIT => entry("RGBA Split", node_type::SPLIT_RGBA, SINGLE_INPUT, CHANNEL_PORTS, |_, _| ParamValues::new()),
        // Unwired channels: black, opaque, as in Material Gen.
        mg::MERGE => entry("RGBA Merge", node_type::MERGE_RGBA, CHANNEL_PORTS, SINGLE_OUTPUT, |_, _| {
            values([("r", 0.0.into()), ("g", 0.0.into()), ("b", 0.0.into()), ("a", 1.0.into())])
        }),
        _ => return None,
    })
}

fn values<const N: usize>(entries: [(&str, ParamValue); N]) -> ParamValues {
    entries.into_iter().map(|(id, value)| (id.to_owned(), value)).collect()
}

/// Convert a Joy Material Gen document into a Material Lab document: the new document and one issue per node, wire or
/// setting that couldn't be carried over exactly. Fails when the source isn't a Joy Material Gen document or is from a
/// newer version.
pub fn import_joymat(source: &str, registry: &LabRegistry) -> Result<(MaterialDocument, Vec<GraphIssue>), String> {
    let raw: Value = serde_json::from_str(source)
        .map_err(|_| "Expected a Joy Material Gen document, but the file isn't valid JSON.".to_owned())?;
    import_joymat_value(&raw, registry)
}

/// [`import_joymat`] for an already-parsed document.
pub fn import_joymat_value(raw: &Value, registry: &LabRegistry) -> Result<(MaterialDocument, Vec<GraphIssue>), String> {
    let file = read_materialgen_file(raw)?;
    let mut importer = JoymatImporter::new(registry, &file);
    importer.run();
    let JoymatImporter {
        graph,
        issues,
        ..
    } = importer;
    let mut document = GraphFile::new(&MATERIAL_FILE, import_settings(&file), graph);
    document.metadata = BTreeMap::from([(metadata::NAME.to_owned(), file.name.clone())]);
    Ok((document, issues))
}

/// Whether parsed JSON is a Material Gen document (by its `format`).
pub fn is_joymat(raw: &Value) -> bool {
    raw.get("format").and_then(Value::as_str) == Some(materialgen_file::FORMAT)
}

struct Imported {
    node: String,
    conversion: NodeConversion,
}

/// Builds the Material Lab graph for one Material Gen file.
struct JoymatImporter<'a> {
    registry: &'a LabRegistry,
    file: &'a MgFile,
    graph: Graph,
    issues: Vec<GraphIssue>,
    origin: GraphPosition,
    sources: HashMap<String, &'a MgNode>,
    imported: HashMap<String, Imported>,
    /// The first wire into each Material Gen input.
    wires_in: HashMap<(String, String), &'a MgEdge>,
}

struct PlannedNormal {
    relief: f64,
    detail: Option<PortRef>,
}

impl<'a> JoymatImporter<'a> {
    fn new(registry: &'a LabRegistry, file: &'a MgFile) -> Self {
        let mut wires_in = HashMap::new();
        for edge in &file.edges {
            wires_in.entry((edge.to.node.clone(), edge.to.port.clone())).or_insert(edge);
        }
        JoymatImporter {
            registry,
            file,
            graph: Graph::new(),
            issues: Vec::new(),
            origin: layout_origin(&file.nodes),
            sources: file.nodes.iter().map(|node| (node.id.clone(), node)).collect(),
            imported: HashMap::new(),
            wires_in,
        }
    }

    fn run(&mut self) {
        let file = self.file;
        if file.malformed > 0 {
            let entries = if file.malformed == 1 { "entry" } else { "entries" };
            self.report(
                MISSING_PORT,
                format!("Skipped {} malformed or repeated {entries} in the Material Gen graph.", file.malformed),
                None,
            );
        }
        for node in &file.nodes {
            if node.node_type != mg::OUTPUT {
                self.import_node(node);
            }
        }
        for edge in &file.edges {
            self.import_edge(edge);
        }
        self.import_output();
        if file.nodes.iter().any(|node| RANDOM_TYPES.contains(&node.node_type.as_str())) {
            self.report(
                APPROXIMATED,
                "Noise, cells, per-brick values and splatter come from Material Lab's own random generators: the same settings and character as in Material Gen, but not the same exact pattern.",
                None,
            );
        }
    }

    fn import_node(&mut self, source: &MgNode) {
        let Some(conversion) = conversion(&source.node_type) else {
            let what =
                if source.name.is_empty() { format!("node {}", source.id) } else { format!("\"{}\"", source.name) };
            self.report(
                UNSUPPORTED,
                format!(
                    "Skipped {what}: Material Lab has no equivalent of Material Gen's \"{}\" node, so it and its connections were left out.",
                    source.node_type
                ),
                None,
            );
            return;
        };
        let mut context = ConversionContext {
            size: self.file.size,
            notes: Vec::new(),
        };
        let params = (conversion.params)(
            &MgParams {
                values: &source.params,
            },
            &mut context,
        );
        let position = self.place(source);
        let name = describe(source, conversion.title);
        let node = self.add(conversion.node_type, position, &params, &source.name, &name, &context.notes);
        self.imported.insert(
            source.id.clone(),
            Imported {
                node,
                conversion,
            },
        );
    }

    fn import_edge(&mut self, edge: &MgEdge) {
        let (Some(from_source), Some(to_source)) =
            (self.sources.get(&edge.from.node).copied(), self.sources.get(&edge.to.node).copied())
        else {
            self.report(MISSING_PORT, "Dropped a connection to a node the Material Gen file doesn't have.", None);
            return;
        };

        // Wires into the output are rebuilt with it; wires touching a skipped node were reported with the node.
        let (Some(from), Some(to)) = (self.imported.get(&edge.from.node), self.imported.get(&edge.to.node)) else {
            return;
        };
        if to_source.node_type == mg::OUTPUT {
            return;
        }
        let description = format!(
            "from {} to {}",
            describe(from_source, from.conversion.title),
            describe(to_source, to.conversion.title)
        );
        let from_port = port_map(from.conversion.outputs, &edge.from.port);
        let to_port = port_map(to.conversion.inputs, &edge.to.port);
        let (from_node, to_node) = (from.node.clone(), to.node.clone());
        let (Some(from_port), Some(to_port)) = (from_port, to_port) else {
            let missing = if from_port.is_some() { &edge.to.port } else { &edge.from.port };
            self.report(
                MISSING_PORT,
                format!("Dropped the connection {description}: Material Gen has no \"{missing}\" port there."),
                Some(&to_node),
            );
            return;
        };
        self.wire(PortRef::new(from_node, from_port), PortRef::new(to_node, to_port), &description);
    }

    /// Replace Material Gen's Material Output (one wire per map) with a Compose Material feeding a Material Output.
    fn import_output(&mut self) {
        let file = self.file;
        let mut outputs = file.nodes.iter().filter(|node| node.node_type == mg::OUTPUT);
        let output = outputs.next();
        for extra in outputs {
            self.report(
                SECOND_NODE,
                format!(
                    "Skipped a second Material Output ({}): a material has one, so the first one's maps were imported.",
                    extra.id
                ),
                None,
            );
        }
        if output.is_none() {
            self.report(
                NO_OUTPUT,
                "The Material Gen document had no Material Output, so the material uses Material Gen's defaults: mid gray, half rough, flat.",
                None,
            );
        }

        let position = match output {
            Some(output) => self.place(output),
            None => self.beside_everything(),
        };
        let fallbacks: ParamValues =
            output_channels().into_iter().map(|(_, port, fallback)| (port.to_owned(), fallback)).collect();
        let compose = self.add(node_type::MATERIAL_COMPOSE, position, &fallbacks, "", "Compose Material", &[]);
        let normal = match output {
            Some(output) => self.plan_normal(output),
            None => PlannedNormal {
                relief: derived_relief(conversion::DERIVED_NORMAL_INTENSITY),
                detail: None,
            },
        };

        // Material Gen has no cavity occlusion: its occlusion is only what's wired.
        let output_params =
            values([(output_param::RELIEF, normal.relief.into()), (output_param::OCCLUSION, 0.0.into())]);
        let label = output.map_or("", |output| output.name.as_str());
        let material = self.add(
            node_type::OUTPUT,
            GraphPosition {
                x: position.x + OUTPUT_STEP,
                y: position.y,
            },
            &output_params,
            label,
            "Material Output",
            &[],
        );
        self.wire(
            PortRef::new(compose.clone(), port::OUT),
            PortRef::new(material.clone(), port::MATERIAL),
            "from Compose Material to Material Output",
        );
        if let Some(detail) = normal.detail {
            self.wire(detail, PortRef::new(material, port::NORMAL), "into the Material Output's Detail Normal");
        }
        if let Some(output) = output {
            self.wire_channels(output, &compose);
        }
    }

    fn wire_channels(&mut self, output: &MgNode, compose: &str) {
        let channels = output_channels();
        for edge in &self.file.edges {
            if edge.to.node != output.id || edge.to.port == mg_channel::NORMAL {
                continue;
            }
            let Some(source) = self.imported.get(&edge.from.node) else { continue };
            let channel = channels.iter().find(|(channel, _, _)| *channel == edge.to.port);
            let from_port = port_map(source.conversion.outputs, &edge.from.port);
            let source_node = source.node.clone();
            match (channel, from_port) {
                (Some((_, port, _)), Some(from_port)) => self.wire(
                    PortRef::new(source_node, from_port),
                    PortRef::new(compose, *port),
                    &format!("into Compose Material's {port}"),
                ),
                _ => {
                    let from = describe(self.sources[&edge.from.node], source.conversion.title);
                    self.report(
                        MISSING_PORT,
                        format!(
                            "Dropped a connection into the Material Output's \"{}\" from {from}: there's no such port.",
                            edge.to.port
                        ),
                        Some(compose),
                    );
                }
            }
        }
    }

    /// Material Lab always derives normals from the height (sized by the output's relief). When Material Gen's normal
    /// is that same derivation, a Height to Normal of the output's own height, only its intensity carries over; any
    /// other normal is laid on top as a detail normal.
    fn plan_normal(&mut self, output: &MgNode) -> PlannedNormal {
        let derived = PlannedNormal {
            relief: derived_relief(conversion::DERIVED_NORMAL_INTENSITY),
            detail: None,
        };
        let Some(edge) = self.wires_in.get(&(output.id.clone(), mg_channel::NORMAL.to_owned())).copied() else {
            return derived;
        };
        let (Some(source), Some(imported)) =
            (self.sources.get(&edge.from.node).copied(), self.imported.get(&edge.from.node))
        else {
            return derived;
        };
        let name = describe(source, imported.conversion.title);
        let imported_node = imported.node.clone();
        let port = port_map(imported.conversion.outputs, &edge.from.port);
        let is_normal_node = source.node_type == mg::NORMAL;
        let params = MgParams {
            values: &source.params,
        };
        let intensity = if is_normal_node { normal_intensity(&params) } else { conversion::DERIVED_NORMAL_INTENSITY };
        let relief = derived_relief(intensity);
        if is_normal_node && self.normal_follows_height(source, output) {
            self.report(
                APPROXIMATED,
                format!(
                    "{name}: Material Lab derives the material's normals from its height, so this node no longer feeds the Material Output; the output's Relief ({}) matches its intensity of {}.",
                    format_number(relief),
                    format_number(intensity)
                ),
                Some(&imported_node),
            );
            if params.option("format", mg_option::OPENGL) == mg_option::DIRECTX {
                self.report(
                    APPROXIMATED,
                    format!(
                        "{name}: the material's normals are now OpenGL (green up); choose DirectX in the Export dialog for Unreal-style maps."
                    ),
                    Some(&imported_node),
                );
            }
            return PlannedNormal {
                relief,
                detail: None,
            };
        }
        let Some(port) = port else { return derived };
        self.report(
            APPROXIMATED,
            format!(
                "{name}: Material Lab derives normals from the height and lays this normal map on top as a detail normal, where Material Gen used it instead. Set the Material Output's Normal strength to 0 to use only this one."
            ),
            Some(&imported_node),
        );
        PlannedNormal {
            relief,
            detail: Some(PortRef::new(imported_node, port)),
        }
    }

    /// Whether a Height to Normal reads exactly the height the output gets.
    fn normal_follows_height(&self, normal: &MgNode, output: &MgNode) -> bool {
        let normal_height = self.wires_in.get(&(normal.id.clone(), mg_port::HEIGHT.to_owned()));
        let output_height = self.wires_in.get(&(output.id.clone(), mg_channel::HEIGHT.to_owned()));
        match (normal_height, output_height) {
            (Some(a), Some(b)) => a.from == b.from,
            _ => false,
        }
    }

    /// Add a node and report its conversion notes, then any parameter Material Lab had to clamp, each as `name:
    /// sentence`.
    fn add(
        &mut self,
        node_type: &str,
        position: GraphPosition,
        params: &ParamValues,
        label: &str,
        name: &str,
        notes: &[String],
    ) -> String {
        let definition = self
            .registry
            .get(node_type)
            .unwrap_or_else(|| panic!("Material Lab's registry has no \"{node_type}\" node."));
        let id = self.graph.add_node_with(definition, position, params);
        if !label.is_empty() {
            self.graph.node_mut(&id).expect("the node was just added").label = Some(label.to_owned());
        }
        for note in notes {
            self.report(APPROXIMATED, format!("{name}: {note}"), Some(&id));
        }
        let stored = self.graph.node(&id).expect("the node was just added").params.clone();
        for (param, requested) in params {
            let current = stored.get(param);
            if current.is_some_and(|current| same_value(requested, current)) {
                continue;
            }
            let title = definition.param(param).map_or(param.as_str(), |spec| spec.title.as_str());
            let change = match (requested, current) {
                (ParamValue::Number(requested), Some(ParamValue::Number(current))) => format!(
                    "{title} {} is outside Material Lab's range, so it became {}.",
                    format_number(*requested),
                    format_number(*current)
                ),
                _ => format!("{title} was adjusted to fit Material Lab."),
            };
            self.report(APPROXIMATED, format!("{name}: {change}"), Some(&id));
        }
        id
    }

    fn wire(&mut self, from: PortRef, to: PortRef, description: &str) {
        if self.graph.input_edge(&to.node, &to.port).is_some() {
            self.report(SECOND_WIRE, format!("Dropped a second connection {description}."), Some(&to.node.clone()));
            return;
        }
        let node = to.node.clone();
        if let Err(error) = self.graph.connect(self.registry, from, to) {
            self.report(REFUSED_WIRE, format!("Dropped the connection {description}: {error}."), Some(&node));
        }
    }

    /// A Material Gen node's canvas position in Material Lab's layout.
    fn place(&self, node: &MgNode) -> GraphPosition {
        GraphPosition {
            x: js::round((node.position.x - self.origin.x) * SCALE_X),
            y: js::round((node.position.y - self.origin.y) * SCALE_Y),
        }
    }

    /// To the right of every imported node, for a material without an output.
    fn beside_everything(&self) -> GraphPosition {
        let right = self.graph.nodes.iter().fold(-OUTPUT_STEP, |furthest, node| js::max(furthest, node.position.x));
        GraphPosition {
            x: right + OUTPUT_STEP,
            y: 0.0,
        }
    }

    fn report(&mut self, kind: IssueKind, message: impl Into<String>, node: Option<&str>) {
        self.issues.push(GraphIssue::new(kind, message, node));
    }
}

// Parameter conversions, one per Material Gen node type that needs more than a copy. Defaults are Material Gen's.

fn uniform_color_params(p: &MgParams, _: &mut ConversionContext) -> ParamValues {
    let color = p.numbers("color", &DEFAULT_UNIFORM_COLOR);
    values([("color", rgb(&color).to_vec().into()), ("alpha", color.get(3).copied().unwrap_or(1.0).into())])
}

fn noise_params(p: &MgParams, _: &mut ConversionContext) -> ParamValues {
    let kind = p.option("kind", mg_option::PERLIN);
    let style = NOISE_STYLE.iter().find(|(id, _)| *id == kind).map_or("fbm", |(_, style)| *style);
    values([
        ("style", style.into()),
        ("scale", p.int("scale", 4.0).into()),
        ("octaves", p.int("octaves", 6.0).into()),
        ("roughness", p.number("roughness", 0.5).into()),
        ("seed", p.int("seed", 0.0).into()),
    ])
}

fn cells_params(p: &MgParams, _: &mut ConversionContext) -> ParamValues {
    values([
        ("mode", p.option("mode", mg_option::DISTANCE).into()),
        ("metric", p.option("metric", mg_option::EUCLIDEAN).into()),
        ("scale", p.int("scale", 8.0).into()),
        ("jitter", p.number("jitter", 0.9).into()),
        ("edgeWidth", p.number("edgeWidth", 0.25).into()),
        ("seed", p.int("seed", 0.0).into()),
    ])
}

fn shape_params(p: &MgParams, context: &mut ConversionContext) -> ParamValues {
    let shape = p.option("shape", mg_option::CIRCLE);
    let sides = p.int("sides", 6.0).clamp(3.0, 16.0);
    let inner = star_inner(sides);
    if shape == mg_option::STAR {
        context.notes.push(format!(
            "Material Gen's star arms bulge where Material Lab's are straight, so an Inner radius of {} keeps the star's area.",
            format_number(inner)
        ));
    }
    values([
        ("shape", shape.into()),
        ("profile", lab_option::FLAT_PROFILE.into()),
        ("size", p.number("size", 0.6).into()),
        ("softness", p.number("softness", 0.05).into()),
        ("corner", p.number("corner", 0.0).into()),
        ("thickness", p.number("thickness", 0.1).into()),
        ("sides", sides.into()),
        ("inner", inner.into()),
        ("rotation", p.number("rotation", 0.0).into()),
        ("tiling", p.int("tiling", 1.0).into()),
    ])
}

/// Material Lab's star valley depth giving the area of Material Gen's star. Material Gen's edge runs from half the
/// radius (between points) to the full radius linearly in angle, so its arms bulge: over each half-sector of h radians
/// it covers 7/24 × r² × h. Material Lab's straight edges to a valley at inner × r × cos h cover inner × r² × sin 2h /
/// 4.
fn star_inner(sides: f64) -> f64 {
    let half = PI / sides;
    js::min(js::max(7.0 / 6.0 * half / deterministic::sin(2.0 * half), 0.1), 1.0)
}

fn gradient_params(p: &MgParams, context: &mut ConversionContext) -> ParamValues {
    let kind = p.option("kind", mg_option::LINEAR);
    let angle = p.number("angle", 90.0);
    let requested = js::max(1.0, p.int("repeat", 1.0));
    let (repeat, mirror) = gradient_repeats(requested, p.bool("mirror", false), &mut context.notes);

    if kind == mg_option::LINEAR {
        note_linear_snap(angle, repeat, &mut context.notes);
    }
    if kind == mg_option::RADIAL && requested > 1.0 {
        context.notes.push(
            "repeated rings stop at the edge of the circle so the gradient tiles; Material Gen kept them going into the corners."
                .to_owned(),
        );
    }

    // Material Gen's angular sweep ignores the angle: it starts pointing left and turns clockwise, which is Material
    // Lab's sweep from 180°.
    let angle = if kind == mg_option::ANGULAR { 180.0 } else { angle };
    values([
        ("kind", kind.into()),
        ("angle", angle.into()),
        ("repeat", repeat.into()),
        ("mirror", mirror.into()),
        ("offset", 0.0.into()),
        ("tiling", 1.0.into()),
    ])
}

/// Material Gen mirrors over pairs of repeats (a rise, then a fall); Material Lab rises and falls within each repeat. A
/// single mirrored repeat never reaches its fall, so it's a plain ramp.
fn gradient_repeats(requested: f64, mirrored: bool, notes: &mut Vec<String>) -> (f64, bool) {
    if !mirrored || requested == 1.0 {
        return (requested, false);
    }
    let repeat = js::max(1.0, js::round(requested / 2.0));
    if requested % 2.0 == 1.0 {
        notes.push(format!(
            "its {} mirrored repeats became {} rises and falls; Material Lab mirrors within each repeat, so an odd count can't be matched.",
            js::number_to_string(requested),
            js::number_to_string(repeat)
        ));
    }
    (repeat, true)
}

fn note_linear_snap(angle: f64, repeat: f64, notes: &mut Vec<String>) {
    let [wave_x, wave_y] = linear_wave(angle, repeat);
    let snapped = wrap_degrees(deterministic::atan2(-wave_y, wave_x) / DEGREES);
    if angle_between(snapped, angle) > ANGLE_TOLERANCE {
        notes.push(format!("its {}° ramp snaps to {}° so it tiles.", format_number(angle), format_number(snapped)));
    }
}

fn bricks_params(p: &MgParams, _: &mut ConversionContext) -> ParamValues {
    values([
        ("columns", p.int("columns", 4.0).into()),
        ("rows", p.int("rows", 8.0).into()),
        ("offset", p.number("offset", 0.5).into()),
        ("mortar", p.number("mortar", 0.08).into()),
        ("bevel", p.number("bevel", 0.25).into()),
        // Material Gen's bevel is a straight chamfer following the nearest edge.
        ("profile", lab_option::BEVEL_PROFILE.into()),
        ("variation", p.number("variation", 0.2).into()),
        ("seed", p.int("seed", 0.0).into()),
    ])
}

fn checker_params(p: &MgParams, context: &mut ConversionContext) -> ParamValues {
    // Material Gen counts squares; Material Lab counts pairs, so boards tile.
    let squares = js::max(1.0, p.int("tiling", 8.0));
    let pairs = js::max(1.0, js::round(squares / 2.0));
    if squares != pairs * 2.0 {
        context.notes.push(format!(
            "{} squares across became {}: Material Lab boards have an even count so they tile.",
            js::number_to_string(squares),
            js::number_to_string(pairs * 2.0)
        ));
    }
    values([("count", pairs.into()), ("softness", 0.0.into())])
}

fn splatter_params(p: &MgParams, context: &mut ConversionContext) -> ParamValues {
    // Material Gen scatters `count` stamps anywhere, `scale` of the tile wide; Material Lab puts one in each cell of a
    // grid, sized in cells.
    let total = js::max(1.0, p.int("count", 120.0));
    let per_side = js::max(1.0, js::round(total.sqrt()));
    let size = p.number("scale", 0.12) * per_side;
    let number = js::number_to_string;
    context.notes.push(format!(
        "its {} randomly placed blobs became one per cell of a jittered {} × {} grid ({}), {} cells across.",
        number(total),
        number(per_side),
        number(per_side),
        number(per_side * per_side),
        format_number(size)
    ));
    values([
        ("shape", lab_option::ROUND_SPLAT.into()),
        ("count", per_side.into()),
        ("size", size.into()),
        ("sizeVariation", p.number("scaleVariation", 0.5).into()),
        ("rotationVariation", p.number("rotationVariation", 1.0).into()),
        ("valueVariation", p.number("valueVariation", 0.4).into()),
        ("jitter", 1.0.into()),
        ("softness", conversion::SPLAT_SOFTNESS.into()),
        ("blend", p.option("blend", mg_option::LIGHTEN).into()),
        ("seed", p.int("seed", 0.0).into()),
    ])
}

fn levels_params(p: &MgParams, _: &mut ConversionContext) -> ParamValues {
    values([
        ("inLow", p.number("inLow", 0.0).into()),
        ("inHigh", p.number("inHigh", 1.0).into()),
        ("gamma", p.number("gamma", 1.0).into()),
        ("outLow", p.number("outLow", 0.0).into()),
        ("outHigh", p.number("outHigh", 1.0).into()),
    ])
}

fn transform_params(p: &MgParams, context: &mut ConversionContext) -> ParamValues {
    let offset = p.numbers("offset", &[0.0, 0.0]);
    let rotation = wrap_degrees(p.number("rotation", 0.0));

    // Material Gen's scale zooms in (2 shows half the input); Material Lab's Transform only repeats it, a whole number
    // of times so it tiles.
    let scale = js::max(p.number("scale", 1.0), 0.001);
    let repeats = 1.0 / scale;
    let repeat = js::min(js::max(js::round(repeats), 1.0), 16.0);
    if scale > 1.0 + COUNT_TOLERANCE {
        context.notes.push(format!(
            "it zoomed in {}×, which Material Lab's Transform can't (it only repeats), so the input shows at full size.",
            format_number(scale)
        ));
    } else if (repeats - repeat).abs() > COUNT_TOLERANCE {
        context.notes.push(format!(
            "its scale of {} ({} repeats) became {} repeats so it tiles.",
            format_number(scale),
            format_number(repeats),
            js::number_to_string(repeat)
        ));
    }
    note_transform_snap(rotation, repeat, &mut context.notes);
    let x = offset.first().copied().unwrap_or(0.0);
    let y = offset.last().copied().unwrap_or(0.0);
    values([("offset", vec![x, y].into()), ("rotation", rotation.into()), ("scale", repeat.into())])
}

/// Material Lab's Transform turns by the nearest whole-number lattice vector to the requested rotation and repeat (see
/// its node), so most angles move a little and change the repeat count with them.
fn note_transform_snap(rotation: f64, repeat: f64, notes: &mut Vec<String>) {
    let mut across = js::round(repeat * deterministic::cos(rotation * DEGREES));
    let down = js::round(repeat * deterministic::sin(rotation * DEGREES));
    if across == 0.0 && down == 0.0 {
        across = 1.0;
    }
    let angle = wrap_degrees(deterministic::atan2(down, across) / DEGREES);
    let repeats = js::hypot(&[across, down]);
    let turned = angle_between(angle, rotation) > ANGLE_TOLERANCE;
    let rescaled = (repeats - repeat).abs() > COUNT_TOLERANCE;
    if !turned && !rescaled {
        return;
    }
    let mut changes = Vec::new();
    if turned {
        changes.push(format!("snaps to {}°", format_number(angle)));
    }
    if rescaled {
        changes.push(format!("repeats the input {} times", format_number(repeats)));
    }
    notes.push(format!(
        "its {}° turn {}, the nearest that stays seamless.",
        format_number(rotation),
        changes.join(" and ")
    ));
}

fn slope_blur_params(p: &MgParams, _: &mut ConversionContext) -> ParamValues {
    // Material Gen takes `samples` steps of 1/samples of the walk starting at the texel itself, so its last sample
    // falls one step short of the end.
    let samples = js::max(2.0, p.int("samples", 12.0));
    let intensity = p.number("intensity", 8.0) * conversion::SLOPE_BLUR * (samples - 1.0) / samples;
    values([("mode", lab_option::BLUR_SMEAR.into()), ("intensity", intensity.into()), ("samples", samples.into())])
}

fn normal_intensity(p: &MgParams) -> f64 {
    p.number("intensity", conversion::DERIVED_NORMAL_INTENSITY)
}

fn derived_relief(intensity: f64) -> f64 {
    intensity * conversion::NORMAL_RELIEF
}

fn occlusion_params(p: &MgParams, context: &mut ConversionContext) -> ParamValues {
    let radius = p.number("radius", 0.03);
    let depth = p.number("depth", 1.5);
    let reach = radius * conversion::OCCLUSION_REACH;
    let relief = depth * radius * conversion::OCCLUSION_RELIEF;
    context.notes.push(format!(
        "Material Lab's occlusion is physically based and fades with distance, so its radius ({}) and relief ({}) were chosen to look like Material Gen's; the shading still differs a little.",
        format_number(reach),
        format_number(relief)
    ));
    values([("relief", relief.into()), ("radius", reach.into()), ("strength", 1.0.into())])
}

fn curvature_params(p: &MgParams, context: &mut ConversionContext) -> ParamValues {
    // Material Gen reads the Laplacian one texel away at the document's size, so its result changes with resolution. A
    // one-texel blur at that size matches it there: σ²/2 × gain × strength = intensity / (64 × size), with σ in tile
    // widths.
    let intensity = p.number("intensity", 1.0);
    let size = context.size;
    let radius = js::max(1.0 / size, 0.0005);
    let strength =
        2.0 * intensity / (conversion::CURVATURE_GAIN * conversion::CURVATURE_REFERENCE * size * radius * radius);
    context.notes.push(format!(
        "Material Gen's curvature changed with resolution; this one matches it at {} px and stays the same at every size.",
        js::number_to_string(size)
    ));
    values([("radius", radius.into()), ("strength", strength.into())])
}

fn edge_detect_params(_: &MgParams, context: &mut ConversionContext) -> ParamValues {
    context.notes.push(
        "Material Lab's Edge Detect outlines where the input crosses a threshold rather than measuring how fast it changes, so it starts from its defaults; adjust Threshold and Width."
            .to_owned(),
    );
    ParamValues::new()
}

fn gradient_map_params(p: &MgParams, context: &mut ConversionContext) -> ParamValues {
    // Material Gen's Gradient Map ramp when the file has none (#172338 to #F4F0E6).
    let default_ramp = [
        MgStop {
            position: 0.0,
            color: vec![0x17 as f64 / 255.0, 0x23 as f64 / 255.0, 0x38 as f64 / 255.0, 1.0],
        },
        MgStop {
            position: 1.0,
            color: vec![0xf4 as f64 / 255.0, 0xf0 as f64 / 255.0, 0xe6 as f64 / 255.0, 1.0],
        },
    ];
    let stops = p.ramp("ramp", &default_ramp);
    if stops.iter().any(|stop| stop.color.get(3).copied().unwrap_or(1.0) < 1.0) {
        context.notes.push("its ramp's transparency was dropped; Material Lab ramps are opaque.".to_owned());
    }
    let mut ramp: Vec<RampStop> =
        stops.iter().map(|stop| RampStop::new(js::min(js::max(stop.position, 0.0), 1.0), rgb(&stop.color))).collect();

    // A ramp needs two stops; Material Gen paints one stop flat and none black.
    if ramp.is_empty() {
        ramp.push(RampStop::new(0.0, [0.0, 0.0, 0.0]));
    }
    if ramp.len() == 1 {
        ramp.push(RampStop::new(1.0, ramp[0].color));
        ramp[0].position = 0.0;
    }
    if ramp.len() > POINT_LIMIT {
        context.notes.push(format!("its ramp keeps its first {POINT_LIMIT} of {} stops.", ramp.len()));
    }
    ramp.truncate(POINT_LIMIT);
    values([("preset", lab_option::CUSTOM_RAMP.into()), ("ramp", ramp.into())])
}

fn grayscale_params(p: &MgParams, context: &mut ConversionContext) -> ParamValues {
    let weights: Vec<f64> = p.numbers("weights", &LUMINANCE_WEIGHTS).into_iter().take(3).collect();
    let total = js::max(weights.iter().sum::<f64>(), 0.0001);
    let normalized: Vec<f64> = weights.iter().map(|weight| weight / total).collect();
    let mut best = GRAY_CHANNELS[0].0;
    let mut best_distance = f64::INFINITY;
    for (id, choice) in GRAY_CHANNELS {
        let differences: Vec<f64> = choice
            .iter()
            .enumerate()
            .map(|(index, weight)| weight - normalized.get(index).copied().unwrap_or(0.0))
            .collect();
        let distance = js::hypot(&differences);
        if distance < best_distance {
            best = id;
            best_distance = distance;
        }
    }
    if best_distance > WEIGHT_TOLERANCE {
        context.notes.push(format!("its custom channel weights became the closest Material Lab choice, {best}."));
    }
    values([("channel", best.into())])
}

// Reading the file.

/// JavaScript's `String.prototype.trim` (which also strips the BOM).
fn js_trim(text: &str) -> &str {
    text.trim_matches(|character: char| character.is_whitespace() || character == '\u{feff}')
}

/// The parts of a `.joymat` file the importer uses, validated.
fn read_materialgen_file(raw: &Value) -> Result<MgFile, String> {
    let Some(record) =
        raw.as_object().filter(|record| record.get("format").and_then(Value::as_str) == Some(materialgen_file::FORMAT))
    else {
        let found = match raw.get("format").and_then(Value::as_str) {
            Some(format) if raw.is_object() => format!("a \"{format}\" document"),
            _ => "something else".to_owned(),
        };
        return Err(format!("Expected a Joy Material Gen document (\"{}\"), found {found}.", materialgen_file::FORMAT));
    };
    let version = record.get("version").and_then(Value::as_f64).unwrap_or(0.0);
    if version > f64::from(materialgen_file::VERSION) {
        return Err(format!(
            "This Material Gen document is version {}; Material Lab imports up to version {}.",
            js::number_to_string(version),
            materialgen_file::VERSION
        ));
    }

    let empty = Map::new();
    let object = |key: &str| record.get(key).and_then(Value::as_object).unwrap_or(&empty);
    let (settings, metadata, graph) = (object("settings"), object("metadata"), object("graph"));
    let size = setting_number(settings.get(MG_SIZE), MG_DEFAULT_SIZE);
    let (nodes, bad_nodes) = read_nodes(graph.get("nodes"));
    let (edges, bad_edges) = read_edges(graph.get("edges"));
    let name = match metadata.get("name").and_then(Value::as_str) {
        Some(name) if !js_trim(name).is_empty() => name.to_owned(),
        _ => DEFAULT_NAME.to_owned(),
    };
    Ok(MgFile {
        name,
        size: js::min(js::max(js::round(size), MG_MIN_SIZE), MG_MAX_SIZE),
        seed: js::max(0.0, js::round(setting_number(settings.get(MG_SEED), 0.0))),
        nodes,
        edges,
        malformed: bad_nodes + bad_edges,
    })
}

fn read_nodes(raw: Option<&Value>) -> (Vec<MgNode>, usize) {
    let mut valid = Vec::new();
    let mut ids = HashSet::new();
    let mut malformed = 0;
    for entry in raw.and_then(Value::as_array).into_iter().flatten() {
        match read_node(entry) {
            Some(node) if ids.insert(node.id.clone()) => valid.push(node),
            _ => malformed += 1,
        }
    }
    (valid, malformed)
}

fn read_node(entry: &Value) -> Option<MgNode> {
    let record = entry.as_object()?;
    let id = record.get("id")?.as_str().filter(|id| !id.is_empty())?;
    let node_type = record.get("type")?.as_str()?;
    let empty = Map::new();
    let position = record.get("position").and_then(Value::as_object).unwrap_or(&empty);
    let params = record
        .get("params")
        .and_then(Value::as_object)
        .unwrap_or(&empty)
        .iter()
        .filter_map(|(id, value)| decode_value(value).map(|value| (id.clone(), value)))
        .collect();
    Some(MgNode {
        id: id.to_owned(),
        node_type: node_type.to_owned(),
        name: record.get("name").and_then(Value::as_str).map_or_else(String::new, |name| js_trim(name).to_owned()),
        position: GraphPosition {
            x: finite_or(position.get("x"), 0.0),
            y: finite_or(position.get("y"), 0.0),
        },
        params,
    })
}

fn read_edges(raw: Option<&Value>) -> (Vec<MgEdge>, usize) {
    let mut valid = Vec::new();
    let mut malformed = 0;
    for entry in raw.and_then(Value::as_array).into_iter().flatten() {
        let from = entry.as_object().and_then(|record| read_port_ref(record.get("from")));
        let to = entry.as_object().and_then(|record| read_port_ref(record.get("to")));
        match (from, to) {
            (Some(from), Some(to)) => valid.push(MgEdge {
                from,
                to,
            }),
            _ => malformed += 1,
        }
    }
    (valid, malformed)
}

fn read_port_ref(raw: Option<&Value>) -> Option<PortRef> {
    let record = raw?.as_object()?;
    Some(PortRef::new(record.get("node")?.as_str()?, record.get("port")?.as_str()?))
}

/// A value from its one-key tagged form ({"float": 0.5}, {"color": [r, g, b, a]}), or `None` when it's malformed.
fn decode_value(raw: &Value) -> Option<MgValue> {
    let (tag, value) = raw.as_object()?.iter().next()?;
    match tag.as_str() {
        "float" | "int" => value.as_f64().filter(|value| value.is_finite()).map(MgValue::Number),
        "bool" => value.as_bool().map(MgValue::Bool),
        "string" | "option" => value.as_str().map(|text| MgValue::Text(text.to_owned())),
        "color" | "vector" => finite_numbers(value).map(MgValue::Numbers),
        "ramp" => decode_ramp(value).map(MgValue::Ramp),
        _ => None,
    }
}

fn decode_ramp(raw: &Value) -> Option<Vec<MgStop>> {
    let mut stops = Vec::new();
    for entry in raw.as_array()? {
        let Some(record) = entry.as_object() else { continue };
        let color = record.get("color").and_then(finite_numbers);
        let position = record.get("position").and_then(Value::as_f64).filter(|position| position.is_finite());
        if let (Some(position), Some(color)) = (position, color)
            && color.len() >= 3
        {
            stops.push(MgStop {
                position,
                color,
            });
        }
    }
    Some(stops)
}

fn setting_number(raw: Option<&Value>, fallback: f64) -> f64 {
    match raw.and_then(decode_value) {
        Some(MgValue::Number(value)) => value,
        _ => fallback,
    }
}

/// Material Lab settings from Material Gen's: the export resolution nearest Material Gen's size, and a preview no
/// larger than Material Lab's usual.
fn import_settings(file: &MgFile) -> MaterialSettings {
    MaterialSettings::read(&json!({
        "resolution": file.size,
        "previewResolution": js::min(file.size, PREVIEW_LIMIT),
        "seed": file.seed,
    }))
}

// Small helpers.

/// The top-left corner of the Material Gen layout, so the import starts at (0, 0).
fn layout_origin(nodes: &[MgNode]) -> GraphPosition {
    if nodes.is_empty() {
        return GraphPosition {
            x: 0.0,
            y: 0.0,
        };
    }
    GraphPosition {
        x: nodes.iter().fold(f64::INFINITY, |least, node| js::min(least, node.position.x)),
        y: nodes.iter().fold(f64::INFINITY, |least, node| js::min(least, node.position.y)),
    }
}

/// How messages name a node: its type's title, and its label when it has one.
fn describe(node: &MgNode, title: &str) -> String {
    if node.name.is_empty() { title.to_owned() } else { format!("{title} \"{}\"", node.name) }
}

fn rgb(color: &[f64]) -> [f64; 3] {
    [0, 1, 2].map(|index| color.get(index).copied().unwrap_or(0.0))
}

fn wrap_degrees(angle: f64) -> f64 {
    ((angle % 360.0) + 360.0) % 360.0
}

fn angle_between(a: f64, b: f64) -> f64 {
    let difference = (wrap_degrees(a) - wrap_degrees(b)).abs();
    js::min(difference, 360.0 - difference)
}

/// A number for a message: three significant figures, no trailing zeros.
fn format_number(value: f64) -> String {
    js::number_to_string(js::to_precision(value, 3))
}

/// Whether two parameter values are equal, allowing for float rounding.
fn same_value(a: &ParamValue, b: &ParamValue) -> bool {
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * js::max(1.0, a.abs());
    let close_all = |a: &[f64], b: &[f64]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| close(*a, *b));
    match (a, b) {
        (ParamValue::Number(a), ParamValue::Number(b)) => close(*a, *b),
        (ParamValue::Numbers(a), ParamValue::Numbers(b)) => close_all(a, b),
        (ParamValue::Ramp(a), ParamValue::Ramp(b)) => {
            a.len() == b.len()
                && a.iter().zip(b).all(|(a, b)| close(a.position, b.position) && close_all(&a.color, &b.color))
        }
        (ParamValue::Curve(a), ParamValue::Curve(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| close(a.x, b.x) && close(a.y, b.y))
        }
        _ => a == b,
    }
}

fn finite_numbers(raw: &Value) -> Option<Vec<f64>> {
    raw.as_array()?.iter().map(|entry| entry.as_f64().filter(|value| value.is_finite())).collect()
}

fn finite_or(raw: Option<&Value>, fallback: f64) -> f64 {
    raw.and_then(Value::as_f64).filter(|value| value.is_finite()).unwrap_or(fallback)
}

#[cfg(test)]
#[path = "joymat.test.rs"]
mod tests;
