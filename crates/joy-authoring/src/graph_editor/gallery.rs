// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! What an app keeps of its builds for the editor to draw: each node's status and thumbnail. An
//! [`EditorHost`](super::EditorHost) owns one and answers `node_status` from it.

use super::NodeStatus;
use crate::page::PagePicture;
use joy_node_graph::NodeReport;
use std::collections::HashMap;

/// Node statuses and thumbnails, from the latest build.
#[derive(Default)]
pub struct NodeGallery {
    statuses: HashMap<String, NodeStatus>,
}

impl NodeGallery {
    /// Take in a build's reports, which cover every node of the graph. Nodes that weren't drawn this time keep their
    /// thumbnail and detail.
    pub fn update(&mut self, nodes: &HashMap<String, NodeReport>) {
        self.statuses.retain(|id, _| nodes.contains_key(id));
        for (id, report) in nodes {
            let status = self.statuses.entry(id.clone()).or_default();
            if report.error.is_some() {
                status.thumbnail = None;
            } else if let Some(image) = &report.thumbnail {
                status.thumbnail = PagePicture::from_rgba([image.size; 2], image.pixels.clone());
            }
            if report.thumbnail.is_some() || report.error.is_some() {
                status.detail.clone_from(&report.detail);
            }
            status.error.clone_from(&report.error);
            status.milliseconds = report.milliseconds.or(status.milliseconds);
        }
    }

    /// Forget every node (a new document).
    pub fn clear(&mut self) {
        self.statuses.clear();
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
        self.statuses.get(node).is_some_and(|status| status.thumbnail.is_some())
    }
}
