// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! What an app keeps of its builds for the editor to draw: each node's status and thumbnail. An
//! [`EditorHost`](super::EditorHost) owns one and answers `node_status` from it.

use super::NodeStatus;
use egui::{
    ColorImage,
    TextureHandle,
    TextureOptions,
};
use joy_node_graph::NodeReport;
use std::collections::HashMap;

/// Node statuses and thumbnail textures, from the latest build.
#[derive(Default)]
pub struct NodeGallery {
    statuses: HashMap<String, NodeStatus>,
    thumbnails: HashMap<String, TextureHandle>,
}

impl NodeGallery {
    /// Take in a build's reports, which cover every node of the graph. Nodes that weren't drawn this time keep their
    /// thumbnail and detail.
    pub fn update(&mut self, ctx: &egui::Context, nodes: &HashMap<String, NodeReport>) {
        self.statuses.retain(|id, _| nodes.contains_key(id));
        self.thumbnails.retain(|id, _| nodes.get(id).is_some_and(|report| report.error.is_none()));
        for (id, report) in nodes {
            if let (Some(image), None) = (&report.thumbnail, &report.error) {
                let size = image.size as usize;
                let pixels = ColorImage::from_rgba_unmultiplied([size, size], &image.pixels);
                match self.thumbnails.get_mut(id) {
                    Some(texture) => texture.set(pixels, TextureOptions::LINEAR),
                    None => {
                        let texture = ctx.load_texture(format!("thumbnail {id}"), pixels, TextureOptions::LINEAR);
                        self.thumbnails.insert(id.clone(), texture);
                    }
                }
            }
            let status = self.statuses.entry(id.clone()).or_default();
            if report.thumbnail.is_some() || report.error.is_some() {
                status.detail.clone_from(&report.detail);
            }
            status.thumbnail = self.thumbnails.get(id).map(TextureHandle::id);
            status.error.clone_from(&report.error);
            status.milliseconds = report.milliseconds.or(status.milliseconds);
        }
    }

    /// Forget every node (a new document).
    pub fn clear(&mut self) {
        self.statuses.clear();
        self.thumbnails.clear();
    }

    /// A node's latest status, for [`EditorHost::node_status`](super::EditorHost::node_status).
    pub fn status(&self, node: &str) -> Option<&NodeStatus> {
        self.statuses.get(node)
    }

    /// Nodes whose last build failed.
    pub fn error_count(&self) -> usize {
        self.statuses.values().filter(|status| status.error.is_some()).count()
    }

    /// Whether a node has a thumbnail to show.
    pub fn has_thumbnail(&self, node: &str) -> bool {
        self.thumbnails.contains_key(node)
    }
}
