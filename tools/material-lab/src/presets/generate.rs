// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The bundled examples as code: each is a graph built with the app's own graph API and written with its own
//! serializer, so the files in `presets/` are exactly what the editor would save. Every look here is procedural (no
//! images); the parameter values were chosen by eye against renders.
//!
//! `materiallab presets` writes them (or checks them with `--check`), and the tests check that the files in `presets/`
//! still match byte for byte.

use crate::constants::{
    MATERIAL_FILE,
    node_type,
    port,
};
use crate::document::{
    MaterialDocument,
    metadata,
    serialize_material_document,
};
use crate::nodes::LabRegistry;
use crate::script::{
    ScriptKind,
    check_pixel_script,
};
use crate::settings::MaterialSettings;
use joy_engine::node_graph::{
    Graph,
    GraphFile,
    ParamValues,
    PortRef,
    RampStop,
    params,
};

/// One example: its file name in `presets/` (without the extension) and the document's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetFile {
    pub name: &'static str,
    pub text: String,
}

// Nodes placed without a position step this far to the right.
const COLUMN_SPACING: f64 = 200.0;

/// A graph under construction: adds nodes left to right unless told where, and wires them, failing loudly on anything
/// the editor would refuse.
struct GraphBuilder<'a> {
    graph: Graph,
    registry: &'a LabRegistry,
    column: f64,
}

impl<'a> GraphBuilder<'a> {
    fn new(registry: &'a LabRegistry) -> Self {
        GraphBuilder {
            graph: Graph::new(),
            registry,
            column: 0.0,
        }
    }

    /// A node of `node_type` with `values` over its defaults, at `position` or in the next column.
    fn node(&mut self, node_type: &str, values: ParamValues) -> String {
        self.add(node_type, values, None, None)
    }

    fn labeled(&mut self, node_type: &str, values: ParamValues, label: &str) -> String {
        self.add(node_type, values, None, Some(label))
    }

    fn placed(&mut self, node_type: &str, values: ParamValues, position: (f64, f64), label: &str) -> String {
        self.add(node_type, values, Some(position), Some(label))
    }

    fn add(
        &mut self,
        node_type: &str,
        values: ParamValues,
        position: Option<(f64, f64)>,
        label: Option<&str>,
    ) -> String {
        let definition = self.registry.get(node_type).unwrap_or_else(|| panic!("No node type \"{node_type}\"."));
        let at = position.unwrap_or((self.column, 0.0));
        if position.is_none() {
            self.column += COLUMN_SPACING;
        }
        let id = self.graph.add_node_with(definition, at, &values);
        if let Some(label) = label {
            self.graph.node_mut(&id).expect("the node was just added").label = Some(label.to_owned());
        }
        id
    }

    /// Wire `from`'s `from_port` into `to`'s `to_port`.
    fn wire_ports(&mut self, from: &str, from_port: &str, to: &str, to_port: &str) {
        if let Err(error) = self.graph.connect(self.registry, PortRef::new(from, from_port), PortRef::new(to, to_port))
        {
            panic!("Can't connect {from}.{from_port} to {to}.{to_port}: {error}.");
        }
    }

    /// Wire `from`'s output into `to`'s `to_port`.
    fn wire(&mut self, from: &str, to: &str, to_port: &str) {
        self.wire_ports(from, port::OUT, to, to_port);
    }

    /// Wire material nodes one into the next.
    fn chain(&mut self, ids: &[String]) {
        for pair in ids.windows(2) {
            self.wire(&pair[0], &pair[1], port::MATERIAL);
        }
    }
}

fn preset(name: &'static str, title: &str, description: &str, builder: GraphBuilder, tile_size: f64) -> PresetFile {
    let settings = MaterialSettings {
        tile_size,
        ..MaterialSettings::default()
    };
    let mut document: MaterialDocument = GraphFile::new(&MATERIAL_FILE, settings, builder.graph);
    document.metadata.insert(metadata::NAME.to_owned(), title.to_owned());
    document.metadata.insert(metadata::DESCRIPTION.to_owned(), description.to_owned());
    PresetFile {
        name,
        text: serialize_material_document(&document),
    }
}

fn rgb(r: f64, g: f64, b: f64) -> Vec<f64> {
    vec![r, g, b]
}

// Tread plate under teal paint, chipped on the edges, rusting and dirty.
fn painted_metal(registry: &LabRegistry) -> PresetFile {
    let mut b = GraphBuilder::new(registry);
    let metal =
        b.node(node_type::SURFACE_METAL, params! { "finish" => "tread", "roughness" => 0.38, "dentScale" => 9.0 });
    let paint = b.labeled(
        node_type::LAYER_COAT,
        params! { "color" => rgb(0.13, 0.36, 0.43), "roughness" => 0.42, "thickness" => 0.03 },
        "Paint",
    );
    let wear = b.node(node_type::LAYER_EDGE_WEAR, params! { "amount" => 0.55 });
    let rust = b.node(node_type::LAYER_RUST, params! { "amount" => 0.33 });
    let dirt = b.node(node_type::LAYER_DIRT, params! { "amount" => 0.4 });
    let output = b.node(node_type::OUTPUT, params! { "relief" => 0.03 });
    b.chain(&[metal, paint, wear, rust, dirt, output]);
    preset(
        "painted-metal",
        "Painted Metal",
        "Tread plate under teal paint, chipped on the edges, rusting and dirty: five nodes, no masks drawn by hand.",
        b,
        1.0,
    )
}

// Weathered brick with dirt in the joints and moss creeping in.
fn old_brick(registry: &LabRegistry) -> PresetFile {
    let mut b = GraphBuilder::new(registry);
    let bricks = b.node(
        node_type::SURFACE_BRICKS,
        params! {
            "rows" => 14.0, "columns" => 4.0, "wear" => 0.65, "unevenness" => 0.6, "variation" => 0.6,
            "mortar" => 0.014, "brickColor" => rgb(0.44, 0.21, 0.15),
        },
    );
    let dirt = b.node(node_type::LAYER_DIRT, params! { "amount" => 0.55, "patches" => 0.35 });
    let moss = b.node(
        node_type::LAYER_MOSS,
        params! {
            "amount" => 0.2, "cavities" => 1.0, "patches" => 0.7, "scale" => 4.0, "colorA" => rgb(0.24, 0.31, 0.12),
        },
    );
    let output = b.node(node_type::OUTPUT, params! { "relief" => 0.035 });
    b.chain(&[bricks, dirt, moss, output]);
    preset(
        "old-brick",
        "Old Brick",
        "Running-bond brick, chipped and uneven, with grime in the joints and moss finding the damp hollows.",
        b,
        2.0,
    )
}

// Rounded setts after rain, puddles pooling between them.
fn wet_cobbles(registry: &LabRegistry) -> PresetFile {
    let mut b = GraphBuilder::new(registry);
    let stone = b.node(
        node_type::SURFACE_STONE,
        params! {
            "style" => "cobbles", "scale" => 7.0, "roundness" => 0.75, "gap" => 0.016, "variation" => 0.5,
            "stoneColor" => rgb(0.46, 0.45, 0.43),
        },
    );
    let dirt =
        b.node(node_type::LAYER_DIRT, params! { "amount" => 0.5, "patches" => 0.3, "colorA" => rgb(0.22, 0.19, 0.15) });
    let wet = b.node(node_type::LAYER_WETNESS, params! { "wetness" => 0.7, "level" => 0.42, "darkening" => 0.75 });
    let output = b.node(node_type::OUTPUT, params! { "relief" => 0.04 });
    b.chain(&[stone, dirt, wet, output]);
    preset(
        "wet-cobbles",
        "Wet Cobbles",
        "Rounded cobbles after the rain: soaked stone darkens and shines, and water pools into mirror-flat puddles in the low joints.",
        b,
        2.0,
    )
}

// Boards with grain and knots, a satin finish, and light scuffs.
fn oak_floor(registry: &LabRegistry) -> PresetFile {
    let mut b = GraphBuilder::new(registry);
    let planks = b.node(
        node_type::SURFACE_PLANKS,
        params! {
            "planks" => 5.0, "segments" => 2.0, "lightColor" => rgb(0.66, 0.47, 0.29),
            "darkColor" => rgb(0.4, 0.26, 0.14), "knots" => 0.3, "finish" => 0.5, "wear" => 0.35,
        },
    );
    let scratches = b.node(
        node_type::LAYER_SCRATCHES,
        params! {
            "density" => 0.4, "depth" => 0.006, "roughness" => 0.55, "brightness" => 0.08, "angle" => 0.0,
            "spread" => 0.9,
        },
    );
    let output = b.node(node_type::OUTPUT, params! { "relief" => 0.015 });
    b.chain(&[planks, scratches, output]);
    preset(
        "oak-floor",
        "Oak Floor",
        "Oak boards with rings, grain and the odd knot under a satin finish, lightly scuffed by use.",
        b,
        2.0,
    )
}

// Glazed square tiles, crazed and slightly tilted, with grimy grout.
fn bathroom_tiles(registry: &LabRegistry) -> PresetFile {
    let mut b = GraphBuilder::new(registry);
    let tiles = b.node(
        node_type::SURFACE_TILES,
        params! {
            "columns" => 8.0, "rows" => 8.0, "tileColor" => rgb(0.82, 0.88, 0.88),
            "groutColor" => rgb(0.5, 0.49, 0.46), "glaze" => 0.08, "crazing" => 0.3, "tilt" => 0.5,
        },
    );
    let dirt = b.node(
        node_type::LAYER_DIRT,
        params! {
            "amount" => 0.35, "cavities" => 1.0, "patches" => 0.25, "colorA" => rgb(0.36, 0.32, 0.25),
            "colorB" => rgb(0.24, 0.21, 0.16),
        },
    );
    let output = b.node(node_type::OUTPUT, params! { "relief" => 0.012 });
    b.chain(&[tiles, dirt, output]);
    preset(
        "bathroom-tiles",
        "Bathroom Tiles",
        "Pale glazed tiles, each sitting a little off true, with fine crazing in the glaze and grime in the grout.",
        b,
        1.0,
    )
}

// A brushed sheet with smudges and fine scratches.
fn brushed_steel(registry: &LabRegistry) -> PresetFile {
    let mut b = GraphBuilder::new(registry);
    let metal = b.node(
        node_type::SURFACE_METAL,
        params! { "finish" => "brushed", "brushing" => 0.8, "roughness" => 0.28, "dents" => 0.2, "smudges" => 0.5 },
    );
    let scratches =
        b.node(node_type::LAYER_SCRATCHES, params! { "density" => 0.6, "depth" => 0.004, "roughness" => 0.15 });
    let output = b.node(node_type::OUTPUT, params! { "relief" => 0.008 });
    b.chain(&[metal, scratches, output]);
    preset(
        "brushed-steel",
        "Brushed Steel",
        "Stainless sheet brushed in one direction, with fingerprints, smudges and fine scratches across the grain.",
        b,
        1.0,
    )
}

// A painted render with a coarse trowelled texture and stains.
fn stucco(registry: &LabRegistry) -> PresetFile {
    let mut b = GraphBuilder::new(registry);
    let plaster = b.node(
        node_type::SURFACE_PLASTER,
        params! {
            "style" => "stucco", "color" => rgb(0.82, 0.76, 0.64), "stainColor" => rgb(0.5, 0.44, 0.35),
            "bumps" => 0.7, "stains" => 0.3, "cracks" => 0.15,
        },
    );
    let output = b.node(node_type::OUTPUT, params! { "relief" => 0.03 });
    b.chain(&[plaster, output]);
    preset(
        "stucco",
        "Stucco",
        "Warm painted stucco with a trowelled texture, a few hairline cracks and rain stains: one surface node.",
        b,
        2.0,
    )
}

// Indigo twill.
fn denim(registry: &LabRegistry) -> PresetFile {
    let mut b = GraphBuilder::new(registry);
    let fabric = b.node(
        node_type::SURFACE_FABRIC,
        params! {
            "weave" => "twill", "warpColor" => rgb(0.12, 0.2, 0.38), "weftColor" => rgb(0.7, 0.71, 0.7),
            "threads" => 40.0, "fuzz" => 0.5,
        },
    );
    let output = b.node(node_type::OUTPUT, params! { "relief" => 0.006 });
    b.chain(&[fabric, output]);
    preset(
        "denim",
        "Denim",
        "Indigo warp over a pale weft in a twill weave, with a little fuzz: the threads come through in the normals.",
        b,
        0.25,
    )
}

// Built from low-level nodes rather than a surface, the way a Joy Material Gen graph would be, with glowing cracks.
fn lava_rock(registry: &LabRegistry) -> PresetFile {
    let mut b = GraphBuilder::new(registry);
    let rock = b.placed(
        node_type::NOISE,
        params! { "style" => "ridged", "scale" => 4.0, "octaves" => 6.0, "roughness" => 0.55 },
        (0.0, 0.0),
        "Rock",
    );
    let cracks = b.placed(
        node_type::CELLS,
        params! { "mode" => "cracks", "scale" => 5.0, "jitter" => 1.0, "edgeWidth" => 0.07, "softness" => 0.5 },
        (0.0, 240.0),
        "Cracks",
    );
    let height =
        b.placed(node_type::BLEND, params! { "mode" => "subtract", "opacity" => 0.8 }, (260.0, 0.0), "Carve cracks");
    b.wire(&rock, &height, port::A);
    b.wire(&cracks, &height, port::B);
    let color = b.placed(
        node_type::GRADIENT_MAP,
        params! { "ramp" => vec![
            RampStop::new(0.0, [0.05, 0.045, 0.045]),
            RampStop::new(0.6, [0.16, 0.14, 0.13]),
            RampStop::new(1.0, [0.32, 0.29, 0.26]),
        ] },
        (520.0, -160.0),
        "Basalt",
    );
    b.wire(&height, &color, port::IN);
    let glow = b.placed(
        node_type::GRADIENT_MAP,
        params! { "ramp" => vec![
            RampStop::new(0.0, [0.0, 0.0, 0.0]),
            RampStop::new(0.35, [0.45, 0.03, 0.0]),
            RampStop::new(0.75, [1.0, 0.32, 0.02]),
            RampStop::new(1.0, [1.0, 0.8, 0.35]),
        ] },
        (520.0, 240.0),
        "Glow",
    );
    b.wire(&cracks, &glow, port::IN);
    let roughness =
        b.placed(node_type::LEVELS, params! { "outLow" => 0.62, "outHigh" => 0.95 }, (520.0, 40.0), "Roughness");
    b.wire(&rock, &roughness, port::IN);
    let compose = b.add(node_type::MATERIAL_COMPOSE, params! { "emission" => 1.0 }, Some((800.0, 0.0)), None);
    b.wire(&color, &compose, "baseColor");
    b.wire(&height, &compose, port::HEIGHT);
    b.wire(&roughness, &compose, "roughness");
    b.wire(&glow, &compose, "emissive");
    let output = b.add(node_type::OUTPUT, params! { "relief" => 0.04 }, Some((1060.0, 0.0)), None);
    b.wire(&compose, &output, port::MATERIAL);
    preset(
        "lava-rock",
        "Lava Rock",
        "Ridged basalt split by glowing cracks, built from noise, cells, blends and gradient maps the way a Joy Material Gen graph would be.",
        b,
        2.0,
    )
}

/// FORM Wrangle's Material Script.
pub const HAZARD_SCRIPT: &str = "# Hazard stripes, painted on with FORM-style script.
param stripes = 4 meta(min=1, max=16, step=1)
param yellow = rgba(0.86, 0.6, 0.06, 1)
param black = rgba(0.04, 0.04, 0.04, 1)
param flaking = 0.3 meta(min=0, max=1, step=0.01)

wrangle pixels in material as p {
  # Whole stripe counts keep the diagonal bands seamless across the tile.
  let band = fract((p.uv.x + p.uv.y)*stripes)
  let paint = mix(black, yellow, step(0.5, band))
  # Paint flakes away where tileable noise is high, showing the metal.
  let bare = smoothstep(1 - flaking, 1.05 - flaking, fbm(p.uv, 10, 5)*0.5 + 0.5)
  p.baseColor = mix(paint, p.baseColor, bare)
  p.metallic = mix(0, p.metallic, bare)
  p.roughness = mix(0.5, p.roughness, bare)
  p.height = p.height + (1 - bare)*0.012
}
";

// Hazard stripes painted onto tread plate by a Material Script, then worn by the usual layers.
fn form_wrangle(registry: &LabRegistry) -> PresetFile {
    if let Err(error) = check_pixel_script(HAZARD_SCRIPT, ScriptKind::Material) {
        panic!(
            "The hazard stripes script doesn't compile: line {}, column {}: {}",
            error.line, error.column, error.message
        );
    }
    let mut b = GraphBuilder::new(registry);
    let metal = b.node(node_type::SURFACE_METAL, params! { "finish" => "tread", "roughness" => 0.4, "dents" => 0.4 });
    // More flaking than the script's default, so the metal shows through.
    let stripes = b.labeled(
        node_type::SCRIPT_MATERIAL,
        params! { "script" => HAZARD_SCRIPT, "values" => r#"{"flaking":0.45}"# },
        "Hazard Stripes",
    );
    let wear = b.node(node_type::LAYER_EDGE_WEAR, params! { "amount" => 0.6 });
    let dirt = b.node(node_type::LAYER_DIRT, params! { "amount" => 0.45 });
    let output = b.node(node_type::OUTPUT, params! { "relief" => 0.03 });
    b.chain(&[metal, stripes, wear, dirt, output]);
    preset(
        "form-wrangle",
        "FORM Wrangle",
        "A Material Script node painting hazard stripes with FORM syntax (param, let, wrangle), between a surface and the usual wear layers.",
        b,
        1.0,
    )
}

/// Every bundled example, in the order the editor lists them.
pub fn create_presets(registry: &LabRegistry) -> Vec<PresetFile> {
    let builders: [fn(&LabRegistry) -> PresetFile; 10] = [
        painted_metal,
        old_brick,
        wet_cobbles,
        oak_floor,
        bathroom_tiles,
        brushed_steel,
        stucco,
        denim,
        lava_rock,
        form_wrangle,
    ];
    builders.iter().map(|build| build(registry)).collect()
}
