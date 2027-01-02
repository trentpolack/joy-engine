// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! What Material Lab gives the shared graph editor: category colors, node thumbnails and statuses, tile-length unit
//! hints, ramp presets, file picking, the Image node for dropped pictures, and the script panel that takes the place of
//! a script node's source and values parameters.

use crate::constants::{
    category,
    node_type,
};
use crate::nodes::UNIT_TILE;
use crate::nodes::script::{
    SCRIPT,
    VALUES,
};
use crate::settings::{
    MaterialSettings,
    format_tile_length,
};
use crate::workbench::script_panel::ScriptPanel;
use joy_engine::core::color::Color;
use joy_engine::development::graph_editor::{
    EditorHost,
    FileRequest,
    ImageNode,
    NodeGallery,
    NodeStatus,
    ParamEdit,
    RampPreset,
};
use joy_engine::development::page::{
    PageFields,
    PageUi,
};
use joy_engine::node_graph::{
    GraphNode,
    ParamValues,
    RampStop,
};

/// Category accents for node headers and the library.
pub fn category_color(name: &str) -> Color {
    match name {
        category::SURFACE => Color::from_rgb_hex(0xed6c39),
        category::LAYER => Color::from_rgb_hex(0xff9b70),
        category::MATERIAL => Color::from_rgb_hex(0xf6c443),
        category::SCRIPT => Color::from_rgb_hex(0xb0cf81),
        category::GENERATE => Color::from_rgb_hex(0x87dce3),
        category::PATTERN => Color::from_rgb_hex(0x6fa8ff),
        category::ADJUST => Color::from_rgb_hex(0xa9b4ff),
        category::COLOR => Color::from_rgb_hex(0xc9a7ff),
        category::HEIGHT => Color::from_rgb_hex(0xc4d4e8),
        category::OUTPUT => Color::from_rgb_hex(0xfff3cf),
        _ => Color::from_rgb_hex(0x888888),
    }
}

/// Starting points for color ramps, picked from the ramp control's menu (sRGB, as picked).
const RAMP_PRESETS: &[RampPreset] = &[
    RampPreset {
        name: "Black to white",
        stops: &[RampStop::new(0.0, [0.0, 0.0, 0.0]), RampStop::new(1.0, [1.0, 1.0, 1.0])],
    },
    RampPreset {
        name: "Rust",
        stops: &[
            RampStop::new(0.0, [0.16, 0.07, 0.03]),
            RampStop::new(0.4, [0.42, 0.16, 0.05]),
            RampStop::new(0.75, [0.62, 0.3, 0.1]),
            RampStop::new(1.0, [0.75, 0.48, 0.24]),
        ],
    },
    RampPreset {
        name: "Wood",
        stops: &[
            RampStop::new(0.0, [0.32, 0.18, 0.08]),
            RampStop::new(0.5, [0.55, 0.34, 0.17]),
            RampStop::new(1.0, [0.78, 0.58, 0.36]),
        ],
    },
    RampPreset {
        name: "Stone",
        stops: &[
            RampStop::new(0.0, [0.22, 0.21, 0.2]),
            RampStop::new(0.6, [0.48, 0.46, 0.43]),
            RampStop::new(1.0, [0.7, 0.68, 0.64]),
        ],
    },
    RampPreset {
        name: "Moss",
        stops: &[
            RampStop::new(0.0, [0.1, 0.14, 0.05]),
            RampStop::new(0.6, [0.25, 0.36, 0.11]),
            RampStop::new(1.0, [0.5, 0.58, 0.24]),
        ],
    },
    RampPreset {
        name: "Copper patina",
        stops: &[
            RampStop::new(0.0, [0.45, 0.24, 0.12]),
            RampStop::new(0.55, [0.55, 0.42, 0.28]),
            RampStop::new(0.75, [0.33, 0.6, 0.52]),
            RampStop::new(1.0, [0.55, 0.78, 0.7]),
        ],
    },
    RampPreset {
        name: "Lava",
        stops: &[
            RampStop::new(0.0, [0.05, 0.03, 0.03]),
            RampStop::new(0.55, [0.45, 0.06, 0.02]),
            RampStop::new(0.85, [0.98, 0.42, 0.06]),
            RampStop::new(1.0, [1.0, 0.86, 0.45]),
        ],
    },
];

/// Whether a node type keeps a FORM script in its parameters.
pub fn is_script_node(node_type: &str) -> bool {
    node_type == node_type::SCRIPT_PIXEL || node_type == node_type::SCRIPT_MATERIAL
}

/// Node statuses and thumbnails from the evaluator, and the script panel.
pub struct LabHost {
    pub gallery: NodeGallery,
    pub script: ScriptPanel,
    /// The asset parameter that asked for a file this frame, for the editor to open a dialog for.
    pub requested: Option<FileRequest>,
}

impl LabHost {
    /// A host with nothing built yet.
    pub fn new() -> Self {
        LabHost {
            gallery: NodeGallery::default(),
            script: ScriptPanel::new(),
            requested: None,
        }
    }
}

impl EditorHost<MaterialSettings> for LabHost {
    fn category_color(&self, category: &str) -> Color {
        category_color(category)
    }

    fn node_status(&self, node: &str) -> Option<&NodeStatus> {
        self.gallery.status(node)
    }

    fn unit_hint(&self, unit: &str, value: f64, settings: &MaterialSettings) -> String {
        match unit {
            UNIT_TILE => format!("≈ {}", format_tile_length(value, settings.tile_size)),
            "°" | "%" => unit.to_owned(),
            _ => String::new(),
        }
    }

    fn ramp_presets(&self) -> &[RampPreset] {
        RAMP_PRESETS
    }

    fn request_file(&mut self, request: FileRequest) {
        self.requested = Some(request);
    }

    fn image_node(&self) -> Option<ImageNode> {
        Some(ImageNode {
            node_type: node_type::IMAGE.into(),
            param: "image".into(),
        })
    }

    fn preview_name(&self) -> &str {
        "preview"
    }

    fn hides_param(&self, node_type: &str, param: &str) -> bool {
        is_script_node(node_type) && (param == SCRIPT || param == VALUES)
    }

    fn inspector_extras(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        node: &GraphNode,
        values: &ParamValues,
    ) -> Vec<(String, ParamEdit)> {
        if !is_script_node(&node.node_type) {
            return Vec::new();
        }
        self.script.build(ui, fields, node, values)
    }
}
