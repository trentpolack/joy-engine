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
use joy_engine::egui::{
    Color32,
    Id,
};
use joy_engine::node_graph::{
    GraphNode,
    ParamValues,
    RampStop,
};

/// Category accents for node headers and the library.
pub fn category_color(name: &str) -> Color32 {
    match name {
        category::SURFACE => Color32::from_rgb(0xed, 0x6c, 0x39),
        category::LAYER => Color32::from_rgb(0xff, 0x9b, 0x70),
        category::MATERIAL => Color32::from_rgb(0xf6, 0xc4, 0x43),
        category::SCRIPT => Color32::from_rgb(0xb0, 0xcf, 0x81),
        category::GENERATE => Color32::from_rgb(0x87, 0xdc, 0xe3),
        category::PATTERN => Color32::from_rgb(0x6f, 0xa8, 0xff),
        category::ADJUST => Color32::from_rgb(0xa9, 0xb4, 0xff),
        category::COLOR => Color32::from_rgb(0xc9, 0xa7, 0xff),
        category::HEIGHT => Color32::from_rgb(0xc4, 0xd4, 0xe8),
        category::OUTPUT => Color32::from_rgb(0xff, 0xf3, 0xcf),
        _ => Color32::from_rgb(0x88, 0x88, 0x88),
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
    /// A host with nothing built yet. `id` tells editors apart.
    pub fn new(id: Id) -> Self {
        LabHost {
            gallery: NodeGallery::default(),
            script: ScriptPanel::new(id.with("script")),
            requested: None,
        }
    }
}

impl EditorHost<MaterialSettings> for LabHost {
    fn category_color(&self, category: &str) -> Color32 {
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
