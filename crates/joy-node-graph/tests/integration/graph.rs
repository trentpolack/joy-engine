// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The retired TypeScript package's graph tests, case for case, then the registry, parameter and graph behavior those
//! tests lean on.

use crate::support::{
    TOY,
    ToySettings,
    port,
    toy_registry,
};
use joy_node_graph::*;
use serde_json::json;
use std::time::Duration;
use web_time::Instant;

#[test]
fn connections_respect_types_replace_existing_inputs_and_refuse_cycles() {
    let registry = toy_registry();
    let definition = |id: &str| registry.get(id).unwrap();
    let mut graph = Graph::new();
    let a = graph.add_node(definition("toy.source"), (0.0, 0.0));
    let b = graph.add_node(definition("toy.source"), (0.0, 100.0));
    let c = graph.add_node(definition("toy.combine"), (200.0, 0.0));
    let d = graph.add_node(definition("toy.combine"), (400.0, 0.0));
    let paint = graph.add_node(definition("toy.paint"), (0.0, 200.0));

    assert_eq!(graph.connect(&registry, port(&a, "out"), port(&c, "a")), Ok(()));

    // Height feeds a mask input through the registered conversion; color doesn't.
    assert_eq!(graph.connect(&registry, port(&b, "out"), port(&c, "b")), Ok(()));
    assert_eq!(graph.connect(&registry, port(&paint, "out"), port(&c, "b")), Err(ConnectError::TypeMismatch));

    // A second wire into the same input replaces the first.
    graph.connect(&registry, port(&b, "out"), port(&c, "a")).unwrap();
    assert_eq!(graph.edges.iter().filter(|edge| edge.to.node == c && edge.to.port == "a").count(), 1);
    assert_eq!(graph.edges.iter().find(|edge| edge.to.port == "a").unwrap().from.node, b);

    graph.connect(&registry, port(&c, "out"), port(&d, "a")).unwrap();
    assert_eq!(graph.connect(&registry, port(&d, "out"), port(&c, "b")), Err(ConnectError::Cycle));
    assert_eq!(graph.connect(&registry, port(&d, "out"), port(&d, "b")), Err(ConnectError::SelfConnection));

    // Sources come before what they feed; targets limit the order to what they need.
    let order: Vec<&str> = graph.topological_order().iter().map(|node| node.id.as_str()).collect();
    let at = |id: &str| order.iter().position(|candidate| *candidate == id).unwrap();
    assert!(at(&b) < at(&c) && at(&c) < at(&d));
    let mut needed: Vec<&str> = graph.topological_order_for([&c]).iter().map(|node| node.id.as_str()).collect();
    needed.sort();
    let mut expected = vec![b.as_str(), c.as_str()];
    expected.sort();
    assert_eq!(needed, expected);

    graph.remove_nodes([&c]);
    assert!(graph.edges.is_empty());
}

#[test]
fn signatures_change_for_the_edited_node_and_everything_downstream_only() {
    let registry = toy_registry();
    let mut graph = Graph::new();
    let a = graph.add_node(registry.get("toy.source").unwrap(), (0.0, 0.0));
    let b = graph.add_node(registry.get("toy.source").unwrap(), (0.0, 0.0));
    let c = graph.add_node(registry.get("toy.combine").unwrap(), (0.0, 0.0));
    graph.connect(&registry, port(&a, "out"), port(&c, "a")).unwrap();
    graph.connect(&registry, port(&b, "out"), port(&c, "b")).unwrap();

    let before = compute_signatures(&graph, &registry, "size=513");
    assert!(graph.set_node_param(&registry, &a, "value", 3.0));
    assert!(!graph.set_node_param(&registry, &a, "value", 3.0));
    let after = compute_signatures(&graph, &registry, "size=513");
    assert_ne!(after[&a], before[&a]);
    assert_eq!(after[&b], before[&b]);
    assert_ne!(after[&c], before[&c]);

    // Host context (resolution, seed) invalidates everything.
    let resized = compute_signatures(&graph, &registry, "size=1025");
    assert_ne!(resized[&b], after[&b]);

    // Values are clamped on the way in.
    graph.set_node_param(&registry, &a, "value", 99.0);
    assert_eq!(graph.nodes[0].params["value"], ParamValue::Number(10.0));
}

#[test]
fn duplicating_keeps_internal_wires_and_optionally_the_incoming_ones() {
    let registry = toy_registry();
    let mut graph = Graph::new();
    let a = graph.add_node(registry.get("toy.source").unwrap(), (0.0, 0.0));
    let c = graph.add_node(registry.get("toy.combine").unwrap(), (0.0, 0.0));
    let d = graph.add_node(registry.get("toy.combine").unwrap(), (0.0, 0.0));
    graph.connect(&registry, port(&a, "out"), port(&c, "a")).unwrap();
    graph.connect(&registry, port(&c, "out"), port(&d, "a")).unwrap();

    let mapping = graph.duplicate_nodes([&c, &d], (20.0, 20.0), true);
    let (c_copy, d_copy) = (&mapping[&c], &mapping[&d]);
    assert!(graph.edges.iter().any(|edge| edge.from.node == *c_copy && edge.to.node == *d_copy));
    assert!(graph.edges.iter().any(|edge| edge.from.node == a && edge.to.node == *c_copy));
    let ids: std::collections::HashSet<&str> = graph.nodes.iter().map(|node| node.id.as_str()).collect();
    assert_eq!(ids.len(), graph.nodes.len());

    // Without keep_inputs, only the wires between the copies come along.
    let edges_before = graph.edges.len();
    let mapping = graph.duplicate_nodes([&c, &d], (40.0, 40.0), false);
    assert_eq!(graph.edges.len(), edges_before + 1);
    let copy = graph.node(&mapping[&c]).unwrap();
    assert_eq!(copy.position, GraphPosition::new(40.0, 40.0));
}

#[test]
fn documents_round_trip_and_repair_broken_files_without_losing_unknown_nodes() {
    let registry = toy_registry();
    let mut graph = Graph::new();
    let a = graph.add_node_with(registry.get("toy.source").unwrap(), (1.0, 2.0), &params! { "value" => 4.0 });
    let c = graph.add_node(registry.get("toy.combine").unwrap(), (3.0, 4.0));
    graph.connect(&registry, port(&a, "out"), port(&c, "a")).unwrap();
    // Ramp stops are objects whose keys the file stores sorted.
    let ramp = vec![RampStop::new(0.25, [1.0, 0.0, 0.0]), RampStop::new(0.75, [0.0, 0.0, 1.0])];
    graph.add_node_with(registry.get("toy.paint").unwrap(), (5.0, 6.0), &params! { "ramp" => ramp });
    let mut document = GraphFile::new(
        &TOY,
        ToySettings {
            size: 513.0,
        },
        graph.clone(),
    );
    document.metadata.insert("name".into(), "Round trip".into());
    let text = serialize_graph_file(&document);
    let (file, issues) = parse_graph_file::<ToySettings, _>(&text, &TOY, &registry).unwrap();
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(file.graph, graph);
    assert_eq!(file.settings.size, 513.0);
    assert_eq!(serialize_graph_file(&file), text);

    let broken = json!({
        "format": "toy",
        "version": 1,
        "graph": {
            "nodes": [
                {"id": "n1", "type": "toy.source", "params": {"value": 50}},
                {"id": "n1", "type": "toy.source"},
                {"id": "n7", "type": "toy.combine"},
                {"id": "n8", "type": "toy.combine"},
                {"id": "n9", "type": "future.node", "params": {"anything": [1, 2]}},
                {"type": "toy.source"}
            ],
            "edges": [
                {"from": {"node": "n1", "port": "out"}, "to": {"node": "n7", "port": "a"}},
                {"from": {"node": "n1", "port": "out"}, "to": {"node": "n7", "port": "a"}},
                {"from": {"node": "n7", "port": "out"}, "to": {"node": "n8", "port": "a"}},
                {"from": {"node": "n8", "port": "out"}, "to": {"node": "n7", "port": "b"}},
                {"from": {"node": "n9", "port": "whatever"}, "to": {"node": "n8", "port": "b"}},
                {"from": {"node": "gone", "port": "out"}, "to": {"node": "n8", "port": "b"}},
                {"from": {"node": "n1", "port": "nope"}, "to": {"node": "n8", "port": "b"}},
                "garbage"
            ],
            "next": 2
        }
    });
    let (repaired, issues) = parse_graph_json::<ToySettings, _>(broken, &TOY, &registry).unwrap();
    let kinds: Vec<IssueKind> = issues.iter().map(|issue| issue.kind).collect();
    for kind in [
        IssueKind::ParamCoerced,
        IssueKind::DuplicateNode,
        IssueKind::UnknownType,
        IssueKind::DuplicateInput,
        IssueKind::Cycle,
        IssueKind::DanglingEdge,
        IssueKind::InvalidEdge,
    ] {
        assert!(kinds.contains(&kind), "expected a {} issue", kind.as_str());
    }
    let ids: Vec<&str> = repaired.graph.nodes.iter().map(|node| node.id.as_str()).collect();
    assert_eq!(ids, ["n1", "n7", "n8", "n9"]);
    assert_eq!(repaired.graph.nodes[0].params["value"], ParamValue::Number(10.0));
    assert_eq!(repaired.graph.nodes[3].params, params! { "anything" => vec![1.0, 2.0] });
    assert_eq!(repaired.graph.next, 10);
    assert_eq!(repaired.settings.size, 257.0);

    // The unknown node's wire survives so saving doesn't drop it.
    assert!(repaired.graph.edges.iter().any(|edge| edge.from.node == "n9"));

    let other = parse_graph_json::<ToySettings, _>(json!({"format": "other", "version": 1}), &TOY, &registry);
    assert!(other.unwrap_err().to_string().contains("Expected a \"toy\" document"));
    let newer = parse_graph_json::<ToySettings, _>(json!({"format": "toy", "version": 2}), &TOY, &registry);
    assert!(newer.unwrap_err().to_string().contains("version 2"));
}

#[test]
fn history_coalesces_drags_and_undoes_back_to_the_original_state() {
    let mut history = History::with_limits(200, Duration::from_millis(500));
    let start = Instant::now();
    let at = |milliseconds: u64| start + Duration::from_millis(milliseconds);
    let mut state = 0;

    // Three quick slider changes fold into one undo step.
    for i in 1..=3 {
        history.record_at(&state, "Change value", Some("slider"), at(1000 + i * 100));
        state = i;
    }
    history.record_at(&state, "Move", None, at(2000));
    state = 10;

    state = history.undo(&state).unwrap();
    assert_eq!(state, 3);
    state = history.undo(&state).unwrap();
    assert_eq!(state, 0);
    assert_eq!(history.undo(&state), None);
    state = history.redo(&state).unwrap();
    assert_eq!(state, 3);
}

#[test]
fn monotone_curve_points_bake_to_a_monotone_remap_without_overshoot() {
    let points =
        [CurvePoint::new(0.0, 0.0), CurvePoint::new(0.3, 0.05), CurvePoint::new(0.35, 0.8), CurvePoint::new(1.0, 1.0)];
    let table = bake_curve(&points, 256);
    for i in 1..table.len() {
        assert!(table[i] >= table[i - 1] - 1e-6, "curve decreased at {i}");
        assert!((0.0..=1.0).contains(&table[i]));
    }
    assert_eq!(table[0], 0.0);
    assert_eq!(table[255], 1.0);
}

// Beyond the TypeScript tests.

#[test]
fn history_coalesces_only_within_the_window_and_until_broken() {
    let mut history = History::with_limits(2, Duration::from_millis(500));
    let start = Instant::now();
    let at = |milliseconds: u64| start + Duration::from_millis(milliseconds);
    history.record_at(&0, "Drag", Some("drag"), at(0));
    history.record_at(&1, "Drag", Some("drag"), at(400));
    assert_eq!(history.undo_label(), Some("Drag"));
    history.record_at(&2, "Drag", Some("drag"), at(1000)); // too late: a new step
    history.break_coalescing();
    history.record_at(&3, "Drag", Some("drag"), at(1100)); // broken: a new step, and the oldest falls off
    assert_eq!(history.undo(&4), Some(3));
    assert_eq!(history.undo(&3), Some(2));
    assert_eq!(history.undo(&2), None);
    assert_eq!(history.redo_label(), Some("Drag"));
    history.record_at(&5, "Edit", None, at(2000));
    assert_eq!(history.redo_label(), None);
    history.clear();
    assert_eq!(history.undo_label(), None);
}

#[test]
fn registries_refuse_authoring_mistakes_and_search_every_word() {
    let mut registry = toy_registry();
    assert_eq!(registry.categories(), ["Generate", "Combine", "Color"]);
    assert_eq!(
        registry.all().map(|definition| definition.id.as_str()).collect::<Vec<_>>(),
        ["toy.source", "toy.combine", "toy.paint"]
    );
    assert!(registry.can_connect("height", "mask") && registry.can_connect("color", "color"));
    assert!(!registry.can_connect("color", "height"));
    assert_eq!(registry.port_type("height").unwrap().rgb(), [0xff, 0x88, 0x00]);

    let search =
        |query: &str| registry.search(query).iter().map(|definition| definition.id.clone()).collect::<Vec<_>>();
    assert_eq!(search(""), ["toy.source", "toy.combine", "toy.paint"]);
    assert_eq!(search("  COMB  "), ["toy.combine"]);
    assert_eq!(search("toy color"), ["toy.paint"]);
    assert!(search("toy nothing").is_empty());

    let duplicate = NodeDefinition::new("toy.source", "Again", "Generate", ());
    assert_eq!(registry.register(duplicate), Err(RegistryError::DuplicateNodeType("toy.source".into())));
    let unknown_port =
        NodeDefinition::new("toy.bad", "Bad", "Generate", ()).inputs([PortSpec::new("in", "In", "sound")]);
    assert_eq!(
        registry.register(unknown_port).unwrap_err().to_string(),
        "Node type \"toy.bad\" uses unknown port type \"sound\"."
    );
    let twice = NodeDefinition::new("toy.twice", "Twice", "Generate", ()).params([param::seed(), param::seed()]);
    assert_eq!(
        registry.register(twice).unwrap_err().to_string(),
        "Node type \"toy.twice\" declares parameter \"seed\" twice."
    );
    assert!(!registry.has("toy.twice"));
}

#[test]
fn hosts_attach_their_own_data_to_definitions() {
    struct Kernel {
        entry: &'static str,
        evaluate: fn(&ParamReader) -> f64,
    }
    let mut registry: NodeRegistry<Kernel> = NodeRegistry::new();
    registry.register_port_type(PortTypeInfo::new("gray", "Gray", 0xc4d4e8));
    let double = |params: &ParamReader| params.number("value") * 2.0;
    registry
        .register(
            NodeDefinition::new(
                "lab.double",
                "Double",
                "Adjust",
                Kernel {
                    entry: "double",
                    evaluate: double,
                },
            )
            .outputs([PortSpec::new("out", "Out", "gray")])
            .params([param::float("value", 0.0, 1.0, 0.25)])
            .unique(),
        )
        .unwrap();
    let definition = registry.get("lab.double").unwrap();
    let mut graph = Graph::new();
    let id = graph.add_node(definition, GraphPosition::default());
    let reader = ParamReader::new(resolve_params(&definition.params, &graph.node(&id).unwrap().params));
    assert_eq!(definition.host.entry, "double");
    assert_eq!((definition.host.evaluate)(&reader), 0.5);
    assert!(definition.unique);
}

#[test]
fn parameters_read_back_typed_and_show_by_condition() {
    let specs = [
        param::option("mode", [("linear", "Linear"), ("radial", "Radial")], "linear"),
        param::float("angle", -180.0, 180.0, 0.0).unit("°").visible_when("mode", ["linear"]),
        param::vector2("center", -0.5, 1.5, [0.5, 0.5]).step(0.01).visible_when("mode", ["radial"]),
        param::bool("flip", false).title("Flip vertically"),
        param::float("detail", 0.0, 1.0, 0.5).visible_when("flip", [true]),
        param::int("octaves", 1, 14, 8),
        param::seed(),
        param::color("tint", [0.42, 0.38, 0.33]),
        param::curve("curve", [CurvePoint::new(0.0, 0.0), CurvePoint::new(1.0, 1.0)]),
        param::asset("image", "image/png"),
        param::string("script", "{}"),
    ];
    let values = resolve_params(&specs, &params! { "mode" => "radial", "octaves" => 7.5, "seed" => -4 });
    let visible: Vec<&str> =
        specs.iter().filter(|spec| is_param_visible(spec, &values)).map(|spec| spec.id.as_str()).collect();
    assert_eq!(visible, ["mode", "center", "flip", "octaves", "seed", "tint", "curve", "image", "script"]);
    assert_eq!(specs[3].title, "Flip vertically");
    assert_eq!(specs[5].title, "Octaves");

    let reader = ParamReader::new(values);
    assert_eq!(reader.string("mode"), "radial");
    assert_eq!(reader.number("angle"), 0.0);
    assert_eq!(reader.vector2("center"), [0.5, 0.5]);
    assert!(!reader.bool("flip"));
    assert_eq!(reader.int("octaves"), 8);
    assert_eq!(reader.int("seed"), 0);
    assert_eq!(reader.color("tint"), [0.42, 0.38, 0.33]);
    assert_eq!(reader.curve("curve").len(), 2);
    assert_eq!(reader.string("image"), "");
    assert_eq!(reader.string("script"), "{}");
}

#[test]
#[should_panic(expected = "Unknown parameter \"missing\".")]
fn reading_an_undeclared_parameter_is_a_bug() {
    ParamReader::new(ParamValues::new()).number("missing");
}

#[test]
#[should_panic(expected = "unit() is for float parameters")]
fn float_hints_on_other_kinds_are_a_bug() {
    let _ = param::int("octaves", 1, 14, 8).unit("m");
}

#[test]
fn edits_to_missing_nodes_and_parameters_change_nothing() {
    let registry = toy_registry();
    let mut graph = Graph::new();
    let a = graph.add_node(registry.get("toy.source").unwrap(), (0.0, 0.0));
    let before = graph.clone();
    assert!(!graph.set_node_param(&registry, "n99", "value", 1.0));
    assert!(!graph.set_node_param(&registry, &a, "missing", 1.0));
    assert!(!graph.disconnect(&a, "in"));
    assert_eq!(graph.connect(&registry, port(&a, "out"), port("n99", "a")), Err(ConnectError::UnknownNode));
    assert_eq!(graph.connect(&registry, port(&a, "nope"), port(&a, "a")), Err(ConnectError::SelfConnection));
    let c = graph.add_node(registry.get("toy.combine").unwrap(), (0.0, 0.0));
    assert_eq!(graph.connect(&registry, port(&a, "nope"), port(&c, "a")), Err(ConnectError::UnknownPort));
    assert_eq!(ConnectError::UnknownPort.as_str(), "unknown-port");
    graph.remove_nodes([&c]);
    assert_eq!(graph.nodes, before.nodes);
    // Ids are never reused.
    assert_eq!(graph.add_node(registry.get("toy.source").unwrap(), (0.0, 0.0)), "n3");
}

#[test]
fn upstream_and_downstream_follow_the_wires_both_ways() {
    let registry = toy_registry();
    let mut graph = Graph::new();
    let a = graph.add_node(registry.get("toy.source").unwrap(), (0.0, 0.0));
    let b = graph.add_node(registry.get("toy.combine").unwrap(), (0.0, 0.0));
    let c = graph.add_node(registry.get("toy.combine").unwrap(), (0.0, 0.0));
    let lone = graph.add_node(registry.get("toy.source").unwrap(), (0.0, 0.0));
    graph.connect(&registry, port(&a, "out"), port(&b, "a")).unwrap();
    graph.connect(&registry, port(&b, "out"), port(&c, "a")).unwrap();
    assert_eq!(graph.upstream([&c]).into_iter().collect::<Vec<_>>(), [c.clone(), b.clone(), a.clone()]);
    assert_eq!(graph.downstream(&a).into_iter().collect::<Vec<_>>(), [a.clone(), b.clone(), c.clone()]);
    assert_eq!(graph.downstream(&lone).len(), 1);
    assert!(graph.input_edge(&b, "a").is_some_and(|edge| edge.from.node == a));
    assert!(graph.disconnect(&b, "a"));
    assert!(graph.input_edge(&b, "a").is_none());
}

#[test]
fn graphs_and_issues_serialize_with_the_typescript_field_names() {
    let registry = toy_registry();
    let mut graph = Graph::new();
    let a = graph.add_node(registry.get("toy.source").unwrap(), (1.0, 2.0));
    graph.node_mut(&a).unwrap().label = Some("Base".into());
    let value = serde_json::to_value(&graph).unwrap();
    assert_eq!(
        json::stringify(&value),
        r#"{"nodes":[{"id":"n1","type":"toy.source","position":{"x":1,"y":2},"params":{"value":1},"label":"Base"}],"edges":[],"next":2}"#
    );
    assert_eq!(serde_json::from_value::<Graph>(value).unwrap(), graph);
    let issue = GraphIssue::new(IssueKind::ParamCoerced, "Adjusted.", Some("n1"));
    assert_eq!(
        serde_json::to_value(&issue).unwrap(),
        json!({"kind": "param-coerced", "message": "Adjusted.", "node": "n1"})
    );
}
