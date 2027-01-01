// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use super::*;
use crate::{
    PortRef,
    PortTypeInfo,
    param,
};
use std::rc::Rc;

const NUMBER: &str = "test.number";
const ADD: &str = "test.add";

/// Adds its inputs and its own `value`; counts how many values are alive.
#[derive(Default)]
struct Adder {
    alive: Vec<std::rc::Weak<f64>>,
    most_alive: usize,
    cancel_at: Option<String>,
}

impl NodeRunner<()> for Adder {
    type Value = Rc<f64>;

    fn run(&mut self, run: NodeRun<'_, (), Rc<f64>>) -> Result<NodeOutputs<Rc<f64>>, NodeError> {
        if self.cancel_at.as_deref() == Some(run.node.id.as_str()) {
            return Err(NodeError::Cancelled);
        }
        let own = run.params["value"].as_number().unwrap();
        if own < 0.0 {
            return Err("No negatives.".into());
        }
        let sum = Rc::new(own + run.inputs.values().map(|value| **value).sum::<f64>());
        self.alive.push(Rc::downgrade(&sum));
        self.most_alive = self.most_alive.max(self.alive.iter().filter(|value| value.strong_count() > 0).count());
        Ok(NodeOutputs::from([("out".to_owned(), sum)]))
    }
}

fn registry() -> NodeRegistry {
    let mut registry = NodeRegistry::new();
    registry.register_port_type(PortTypeInfo::new("number", "Number", 0));
    let value = || param::float("value", -100.0, 100.0, 1.0);
    let out = || PortSpec::new("out", "Out", "number");
    registry.register(NodeDefinition::new(NUMBER, "Number", "Test", ()).outputs([out()]).params([value()])).unwrap();
    registry
        .register(
            NodeDefinition::new(ADD, "Add", "Test", ())
                .inputs([PortSpec::new("a", "A", "number"), PortSpec::new("b", "B", "number").optional()])
                .outputs([out()])
                .params([value()]),
        )
        .unwrap();
    registry
}

/// A number feeding a chain of `length` adders. Returns the ids in order.
fn chain(registry: &NodeRegistry, length: usize) -> (Graph, Vec<String>) {
    let mut graph = Graph::new();
    let mut ids = vec![graph.add_node(registry.get(NUMBER).unwrap(), (0.0, 0.0))];
    for _ in 0..length {
        let id = graph.add_node(registry.get(ADD).unwrap(), (0.0, 0.0));
        graph.connect(registry, PortRef::new(&*ids[ids.len() - 1], "out"), PortRef::new(&*id, "a")).unwrap();
        ids.push(id);
    }
    (graph, ids)
}

fn value(evaluator: &GraphEvaluator<Rc<f64>>, id: &str) -> Option<f64> {
    evaluator.value(id, None).map(|value| **value)
}

#[test]
fn a_change_reruns_only_that_node_and_downstream() {
    let registry = registry();
    let (mut graph, ids) = chain(&registry, 3);
    let mut evaluator = GraphEvaluator::new(true);
    let mut runner = Adder::default();
    let first = evaluator.evaluate(&graph, &registry, "", EvaluateOptions::default(), &mut runner);
    assert_eq!(first.evaluated, ids);
    assert_eq!(value(&evaluator, &ids[3]), Some(4.0));

    assert!(graph.set_node_param(&registry, &ids[2], "value", 5.0));
    let second = evaluator.evaluate(&graph, &registry, "", EvaluateOptions::default(), &mut runner);
    assert_eq!(second.evaluated, ids[2..]);
    assert_eq!(value(&evaluator, &ids[3]), Some(8.0));

    // A removed node's result goes; the context is part of every signature.
    graph.remove_nodes(&ids[3..]);
    let third = evaluator.evaluate(&graph, &registry, "other", EvaluateOptions::default(), &mut runner);
    assert_eq!(third.evaluated, ids[..3]);
    assert!(evaluator.result(&ids[3]).is_none());
}

#[test]
fn errors_stay_on_their_node_and_stop_what_depends_on_it() {
    let registry = registry();
    let (mut graph, ids) = chain(&registry, 2);
    let lonely = graph.add_node(registry.get(ADD).unwrap(), (0.0, 0.0));
    graph.set_node_param(&registry, &ids[1], "value", -1.0);
    let mut evaluator = GraphEvaluator::new(true);
    evaluator.evaluate(&graph, &registry, "", EvaluateOptions::default(), &mut Adder::default());
    let error = |id: &str| evaluator.result(id).unwrap().error.clone();
    assert_eq!(error(&ids[0]), None);
    assert_eq!(error(&ids[1]).as_deref(), Some("No negatives."));
    assert_eq!(error(&ids[2]).as_deref(), Some("The node feeding A has an error."));
    assert_eq!(error(&lonely).as_deref(), Some("Connect something to A."));
    assert_eq!(value(&evaluator, &ids[1]), None);
}

#[test]
fn without_a_cache_outputs_go_once_nothing_needs_them() {
    let registry = registry();
    let (graph, ids) = chain(&registry, 6);
    let targets = [ids[6].clone()];
    let mut evaluator = GraphEvaluator::new(false);
    let mut runner = Adder::default();
    let options = EvaluateOptions {
        targets: Some(&targets),
        ..Default::default()
    };
    evaluator.evaluate(&graph, &registry, "", options, &mut runner);
    assert_eq!(value(&evaluator, &ids[6]), Some(7.0));
    assert!(evaluator.result(&ids[5]).is_none());
    assert_eq!(runner.most_alive, 2, "a node and its input at a time");
}

#[test]
fn a_cancelled_evaluation_keeps_what_finished_and_resumes() {
    let registry = registry();
    let (graph, ids) = chain(&registry, 3);
    let mut evaluator = GraphEvaluator::new(true);
    let mut runner = Adder {
        cancel_at: Some(ids[2].clone()),
        ..Default::default()
    };
    let first = evaluator.evaluate(&graph, &registry, "", EvaluateOptions::default(), &mut runner);
    assert!(first.cancelled && first.evaluated == ids[..2]);
    runner.cancel_at = None;
    let second = evaluator.evaluate(&graph, &registry, "", EvaluateOptions::default(), &mut runner);
    assert!(!second.cancelled && second.evaluated == ids[2..]);

    // Starting another evaluation cancels the ones before it.
    let token = CancelToken::default();
    let (old, new) = (token.restart(), token.restart());
    assert!(old.is_cancelled() && !new.is_cancelled());
    token.cancel();
    assert!(new.is_cancelled());
}

#[test]
fn seeds_mix_as_saved_documents_expect() {
    // Frozen reference values (from the retired TypeScript versions' `mixSeeds`, which built the presets first).
    for (document, node, expected) in
        [(0, 0, 1_016_900_194), (0, 7, 8_776_242), (12, 3, 511_764_225), (2_147_483_647, 99_999, 3_432_050_201)]
    {
        assert_eq!(mix_seeds(document, node), expected, "mix_seeds({document}, {node})");
    }
}
