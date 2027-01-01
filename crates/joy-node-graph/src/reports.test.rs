// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use super::*;

fn ran(nodes: &[&str], cancelled: bool) -> EvaluationReport {
    EvaluationReport {
        cancelled,
        evaluated: nodes.iter().map(|id| (*id).to_owned()).collect(),
        ..Default::default()
    }
}

#[test]
fn nodes_a_cancelled_build_finished_are_drawn_by_the_next() {
    let graph = Graph::new();
    let mut queue = ThumbnailQueue::default();
    queue.start(&graph, 256, false);
    assert_eq!(queue.finish(&ran(&["noise"], true)), None);
    queue.start(&graph, 256, false);
    let mut drawn = queue.finish(&ran(&["blur"], false)).unwrap();
    drawn.sort();
    assert_eq!(drawn, ["blur", "noise"]);
    queue.start(&graph, 256, false);
    assert_eq!(queue.finish(&ran(&[], false)).unwrap(), Vec::<String>::new());
}
