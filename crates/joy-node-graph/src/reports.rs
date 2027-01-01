// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! What a build tells the editor about each node: its error, its time, and a thumbnail when there's a new one.

use std::collections::{
    HashMap,
    HashSet,
};
use std::time::Duration;

use crate::{
    EvaluationReport,
    Graph,
    NodeRegistry,
    NodeResult,
    node_title,
};

/// One node after a build.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NodeReport {
    /// Why the node failed, when it did.
    pub error: Option<String>,
    /// How long the node's last run took; `None` for one that never ran.
    pub milliseconds: Option<f64>,
    /// The node's output as a small image, when it was drawn for this build.
    pub thumbnail: Option<NodeImage>,
    /// More about the output for the inspector, given with the thumbnail.
    pub detail: Option<String>,
}

/// A square RGBA8 image, row 0 at the top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeImage {
    /// Width and height in pixels.
    pub size: u32,
    /// RGBA bytes, row by row from the top.
    pub pixels: Vec<u8>,
}

/// A finished build.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Built {
    /// Every node of the graph.
    pub nodes: HashMap<String, NodeReport>,
    /// How many nodes ran.
    pub evaluated: usize,
    /// How long the build took.
    pub duration: Duration,
    /// Samples per side.
    pub resolution: u32,
}

impl Built {
    /// The status bar's line: `Built 3 nodes in 12 ms at 512² · 1 with errors`.
    pub fn summary(&self) -> String {
        let plural = if self.evaluated == 1 { "" } else { "s" };
        let failed = self.nodes.values().filter(|node| node.error.is_some()).count();
        let errors = if failed > 0 { format!(" · {failed} with errors") } else { String::new() };
        let milliseconds = self.duration.as_millis();
        format!("Built {} node{plural} in {milliseconds} ms at {}²{errors}", self.evaluated, self.resolution)
    }
}

/// Which nodes need a new thumbnail. It remembers across cancelled builds: what one of those finished is cached and
/// won't run again, but hasn't been drawn either.
#[derive(Debug, Default)]
pub struct ThumbnailQueue {
    waiting: HashSet<String>,
    resolution: u32,
}

impl ThumbnailQueue {
    /// Call before a build. `all`: redraw every node (a newly opened document); a new resolution does too.
    pub fn start(&mut self, graph: &Graph, resolution: u32, all: bool) {
        if all || resolution != self.resolution {
            self.waiting.extend(graph.nodes.iter().map(|node| node.id.clone()));
            self.resolution = resolution;
        }
    }

    /// Call after a build. The nodes to draw now, or `None` when the build was cancelled.
    pub fn finish(&mut self, report: &EvaluationReport) -> Option<Vec<String>> {
        self.waiting.extend(report.evaluated.iter().cloned());
        if report.cancelled { None } else { Some(self.waiting.drain().collect()) }
    }
}

/// The status bar's line once a node has run.
pub fn progress_message<T>(graph: &Graph, registry: &NodeRegistry<T>, node_id: &str) -> String {
    let title = graph.node(node_id).map_or_else(|| node_id.to_owned(), |node| node_title(node, registry));
    format!("Building {title}…")
}

/// A report for a node from its last result, without a thumbnail.
impl<V> From<Option<&NodeResult<V>>> for NodeReport {
    fn from(result: Option<&NodeResult<V>>) -> Self {
        NodeReport {
            error: result.and_then(|result| result.error.clone()),
            milliseconds: result.map(|result| result.duration.as_secs_f64() * 1000.0),
            ..NodeReport::default()
        }
    }
}

#[cfg(test)]
#[path = "reports.test.rs"]
mod tests;
