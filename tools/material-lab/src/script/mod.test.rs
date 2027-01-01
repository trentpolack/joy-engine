// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

// The FORM-flavored script compiler: its parser, checker, WGSL emitter, parameters, caching and the script nodes'
// kernels.

use crate::constants::node_type;
use crate::nodes::create_registry;
use crate::script::builtins::builtins;
use crate::script::kernel_interface::script_kernel_layout;
use crate::script::language_catalog;
use crate::script::parser::parse_script;
use crate::script::suggestions::{
    closest_name,
    edit_distance,
};
use crate::script::syntax::{
    ExpressionNode,
    StatementNode,
};
use crate::script::{
    DEFAULT_MATERIAL_SCRIPT,
    DEFAULT_PIXEL_SCRIPT,
    SCRIPT_ENTRY,
    ScriptError,
    ScriptKind,
    ScriptParameter,
    ScriptParameterKind,
    check_pixel_script,
    compile_pixel_script,
    parse_script_values,
    resolve_script_values_text,
};
use joy_engine::form::form_noise;
use joy_engine::node_graph::params;
use joy_engine::scripting::ScriptSymbolKind;
use std::f64::consts::PI;
use std::sync::Arc;

const PIXEL: ScriptKind = ScriptKind::Pixel;
const MATERIAL: ScriptKind = ScriptKind::Material;

/// A pixel script around a body.
fn pixel(body: &str) -> String {
    pixel_with(body, "")
}

fn pixel_with(body: &str, prelude: &str) -> String {
    format!("{prelude}\nwrangle pixels in a as p {{\n{body}\n}}")
}

/// The diagnostic a script produces (it must fail).
fn failure_of(source: &str, kind: ScriptKind) -> ScriptError {
    match check_pixel_script(source, kind) {
        Ok(_) => panic!("expected an error from:\n{source}"),
        Err(error) => error,
    }
}

fn failure(source: &str) -> ScriptError {
    failure_of(source, PIXEL)
}

fn message(source: &str) -> String {
    failure(source).message
}

fn assert_contains(text: &str, part: &str) {
    assert!(text.contains(part), "expected {text:?} to contain {part:?}");
}

fn parameters(source: &str) -> Vec<ScriptParameter> {
    check_pixel_script(source, PIXEL).unwrap_or_else(|error| panic!("{}", error.formatted()))
}

fn compiles(source: &str) -> bool {
    check_pixel_script(source, PIXEL).is_ok()
}

/// The constant value of an expression, read back as a parameter default.
fn evaluate(expression: &str) -> Vec<f64> {
    evaluate_with(expression, "")
}

fn evaluate_with(expression: &str, prelude: &str) -> Vec<f64> {
    let source =
        format!("{prelude}\nparam x = {expression} meta(min=-1e9, max=1e9, step=1)\nwrangle pixels in a as p {{\n}}");
    parameters(&source)[0].default.clone()
}

#[test]
fn statements_parse_with_form_shapes_and_one_based_positions() {
    let syntax = parse_script(
        "param k = 2 meta(min=0, max=4, step=1)\nwrangle pixels in a as p {\n  let x = p.uv.x\n  p.value = x*k\n}",
    )
    .unwrap();
    let kinds: Vec<&str> = syntax.statements.iter().map(|s| s.node.kind()).collect();
    assert_eq!(kinds, ["param", "wrangle"]);
    let StatementNode::Wrangle {
        domain,
        binding,
        body,
        ..
    } = &syntax.statements[1].node
    else {
        panic!()
    };
    assert_eq!(domain.text, "pixels");
    assert_eq!(binding.text, "p");
    let body_kinds: Vec<&str> = body.iter().map(|s| s.node.kind()).collect();
    assert_eq!(body_kinds, ["let", "assign"]);
    let assign = &body[1];
    assert_eq!(assign.token.line, 4);
    assert_eq!(assign.token.column, 3);
    let StatementNode::Assign {
        field,
        value,
        ..
    } = &assign.node
    else {
        panic!()
    };
    assert_eq!(field.text, "value");
    assert!(matches!(value.node, ExpressionNode::Binary { .. }));
}

#[test]
fn operators_follow_form_precedence_and_associativity() {
    assert_eq!(evaluate("1 + 2*3"), [7.0]);
    assert_eq!(evaluate("(1 + 2)*3"), [9.0]);
    assert_eq!(evaluate("10 - 4 - 3"), [3.0]);
    assert_eq!(evaluate("2^3^2"), [512.0]);
    assert_eq!(evaluate("-2^2"), [-4.0]);
    assert_eq!(evaluate("2*-3"), [-6.0]);
    assert_eq!(evaluate("7 % 4 + 1"), [4.0]);
    assert_eq!(evaluate("1 + 1 == 2"), [1.0]);
    assert_eq!(evaluate("3 < 2 + 2"), [1.0]);
    assert_eq!(evaluate("1.5e1 + .5"), [15.5]);
}

#[test]
fn comments_semicolons_and_blank_lines_are_ignored() {
    let declared = parameters(
        "# hash comment\n// slash comment\nparam a1 = 1 meta(min=0, max=2, step=1); param b1 = 2 meta(min=0, max=2, step=1);\nwrangle pixels in a as p { p.value = a1; p.value = b1 }",
    );
    let names: Vec<&str> = declared.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["a1", "b1"]);
}

#[test]
fn constants_and_math_fold_at_compile_time_like_form_evaluates_them() {
    assert!(evaluate("pi*2 - tau")[0].abs() < 1e-12);
    assert_eq!(evaluate("clamp(5, 0, 1)"), [1.0]);
    assert_eq!(evaluate("round(2.5) + round(-2.5)"), [1.0]);
    assert_eq!(evaluate("smoothstep(0, 1, 0.5)"), [0.5]);
    assert_eq!(evaluate("vector(1, 2, 3)*2 + 1"), [3.0, 5.0, 7.0]);
    assert_eq!(evaluate("rgba(vector(0.1, 0.2, 0.3), 1).rgb.z"), [0.3]);
    assert_eq!(evaluate("noise(1.5, 2.5, 3.5)"), [form_noise(1.5, 2.5, 3.5)]);
    assert_eq!(evaluate_with("k", "let k = 2\nlet k = k*3"), [6.0]);
}

#[test]
fn form_noise_matches_the_recorded_values_bit_for_bit() {
    // Values recorded from FORM's own noise (the original TypeScript port of it, run in Node); FORM EDITOR and Material
    // Lab agree to the bit.
    let cases = [
        ((1.5, 2.5, 3.5), 0.07444339480121699),
        ((0.25, 0.75, 0.0), 0.1350640851452013),
        ((-3.2, 7.9, 1e3), 0.48448958313735047),
        ((123456789.5, -0.5, 2.0), -0.016570364943838317),
    ];
    for ((x, y, z), expected) in cases {
        assert_eq!(form_noise(x, y, z), expected, "noise({x}, {y}, {z})");
    }
}

#[test]
fn errors_carry_form_style_messages_with_one_based_lines_and_columns() {
    let unknown = failure(&pixel("  p.value = fmb(p.uv, 4, 3)"));
    assert_eq!(
        (unknown.message.as_str(), unknown.line, unknown.column),
        ("Unknown function 'fmb'. Did you mean 'fbm'?", 3, 13)
    );
    assert_eq!(unknown.formatted(), "Line 3, column 13: Unknown function 'fmb'. Did you mean 'fbm'?");

    let unclosed = failure("wrangle pixels in a as p {\n  p.value = 1\n");
    assert_eq!((unclosed.line, unclosed.column), (1, 26));
    assert_contains(&unclosed.message, "never closed");

    let dollar = failure("let x = 1 $ 2");
    assert_eq!((dollar.message.as_str(), dollar.line, dollar.column), ("Unexpected character '$'.", 1, 11));
    assert_contains(&message("if 1 p.value = 1"), "Expected '{'");
    assert_contains(&message("let if = 2"), "keyword");
    assert_contains(&message("let x = \"text\""), "Quoted text");
    assert_contains(&message("let x = @p"), "fields");
    assert_contains(&message(&pixel("  if p.value > 0.5 {\n  }\n  else {\n  }")), "no 'else'");
    assert_contains(&message(&pixel("  for i in 3 {\n  }")), "repeat");
    assert_contains(&message("param x = 1, 0, 2, 0.1\nwrangle pixels in a as p {\n}"), "meta(min");
}

#[test]
fn scripts_need_exactly_one_wrangle_last_with_params_at_the_top() {
    let missing = failure("let x = 1\n");
    assert_contains(&missing.message, "needs a wrangle block");
    assert_eq!(missing.line, 2);
    assert_contains(&message(&format!("{}\n{}", pixel(""), pixel(""))), "Only one wrangle");
    assert_contains(&message(&format!("{}\nlet x = 1", pixel(""))), "must come last");
    assert_contains(&message(&pixel("  param x = 1 meta(min=0, max=1, step=1)")), "top level");
    assert_contains(&message(&pixel("  wrangle pixels in a as q {\n  }")), "Only one wrangle");
    assert_contains(&message("p.value = 1\nwrangle pixels in a as p {\n}"), "inside the wrangle");
    assert_contains(&message("if 1 {\n}\nwrangle pixels in a as p {\n}"), "inside the wrangle");
    assert_contains(&message("wrangle points in a as p {\n}"), "scripts wrangle pixels");
    assert_contains(&message("wrangle pixel in a as p {\n}"), "Did you mean 'pixels'");
    assert_contains(&message("wrangle pixels in e as p {\n}"), "a, b, c or d");
    assert_contains(&failure_of("wrangle pixels in a as p {\n}", MATERIAL).message, "in material");
    assert_contains(&message(&pixel("  sin(p.value)")), "isn't used");
}

#[test]
fn names_resolve_with_form_scoping_and_helpful_suggestions() {
    assert_contains(
        &message(&pixel("  if p.value > 0 {\n    let inner = 1\n  }\n  p.value = inner")),
        "Unknown variable 'inner'",
    );
    assert_contains(&message(&pixel("  let amount = 1\n  p.value = amuont")), "Did you mean 'amount'");
    assert_contains(&message(&pixel("  p.value = value")), "Did you mean 'p.value'");
    assert_contains(&message(&pixel("  p.value = true")), "1 and 0");
    assert_contains(&message(&pixel("  p.value = sin")), "is a function");
    assert_contains(&message(&pixel("  let p = 1")), "wrangle binding");
    assert_contains(&message(&pixel("  q.value = 1")), "Unknown wrangle binding 'q'");
    assert_contains(&message(&pixel("  p.colour = a")), "Did you mean 'color'");
    assert_contains(&message(&pixel("  p.value = p")), "wrangle binding");
    assert_contains(
        &failure_of("wrangle pixels in material as p {\n  p.baseColor = material\n}", MATERIAL).message,
        "through the binding",
    );

    // Inputs and constants can be shadowed like any FORM name; input slots still name the input.
    assert!(compiles(&pixel("  let c = rgba(1, 0, 0, 1)\n  let e = 2\n  p.color = c*e + sample(c, p.uv)")));
}

#[test]
fn fields_are_typed_and_read_only_fields_refuse_writes() {
    let read_only = failure(&pixel("  p.uv = vector(0, 0, 0)"));
    assert_eq!((read_only.message.as_str(), read_only.line, read_only.column), ("p.uv is read-only.", 3, 5));
    assert_contains(&message(&pixel("  p.texel = 1")), "read-only");
    assert_contains(&message(&pixel("  p.color = p.uv")), "rgba(v, 1)");
    assert_contains(&message(&pixel("  p.value = p.color")), "luma(c)");
    assert_contains(&message(&pixel("  p.color.r = 1")), "whole fields");
    assert_contains(&message(&pixel("  let x = 1\n  x = 2")), "can't be reassigned");
    assert_contains(
        &failure_of("wrangle pixels in material as p {\n  p.value = 1\n}", MATERIAL).message,
        "no field 'value'",
    );
}

#[test]
fn expressions_type_check_with_scalar_broadcast_and_no_vector_color_mixing() {
    assert!(compiles(&pixel("  p.color = p.color*0.5 + 0.25\n  p.value = (p.uv*2 - 1).x + p.color.rgb.y")));
    assert_contains(&message(&pixel("  p.color = p.color + p.uv")), "can't combine a color (rgba) and a vector");
    assert_contains(&message(&pixel("  p.value = p.uv < 1")), "Comparisons work on scalars");
    assert_contains(&message(&pixel("  if p.uv {\n  }")), "scalar condition");
    assert_contains(&message(&pixel("  p.value = p.uv.w")), "x, y and z");
    assert_contains(&message(&pixel("  p.value = p.color.x")), "r, g, b and a");
    assert_contains(&message(&pixel("  p.value = p.value.x")), "no components");
    assert_contains(&message(&pixel("  p.value = fbm(p.value, 4, 3)")), "fbm's uv must be a vector");
    assert_contains(&message(&pixel("  p.value = fbm(p.uv, 4)")), "expects 3 or 4 arguments");
    assert_contains(&message(&pixel("  p.value = min(p.uv, p.color).x")), "can't mix a vector and a color");
    assert_contains(&message(&pixel("  p.color = sample(e, p.uv)")), "color inputs");
    assert_contains(&message(&pixel("  p.color = sample(a, p.value)")), "uv must be a vector");
    assert_contains(&message(&pixel("  p.value = sqrt(-1)")), "finite");
    assert_contains(&message(&pixel("  p.value = smoothstep(1, 0, p.value)")), "low < high");
    assert_contains(&message(&pixel("  p.uv2 = normalize(vector(0, 0, 0))")), "no field 'uv2'");
    assert_contains(&message(&pixel("  p.value = normalize(vector(0, 0, 0)).x")), "nonzero");
}

#[test]
fn repeat_counts_are_bounded_per_texel() {
    assert!(compiles(&pixel("  repeat 32 as i {\n    repeat 32 as j {\n      p.value = p.value + i*j\n    }\n  }")));
    assert!(compiles(&pixel("  repeat 100 as i {\n    repeat 16 as j {\n    }\n  }")));
    assert_contains(
        &message(&pixel("  repeat 32 as i {\n    repeat 32 as j {\n      repeat 2 as k {\n      }\n    }\n  }")),
        "2,048 times per texel; keep the total at most 1,024",
    );
    assert_contains(
        &message(&pixel("  repeat p.value*10 as i {\n    repeat p.value*10 as j {\n    }\n  }")),
        "4,096 times per texel",
    );

    // Counts computed from parameters cost what the parameters' bounds allow.
    let blur = "param radius = 4 meta(min=1, max=8, step=1)";
    assert_contains(
        &message(&pixel_with(
            "  let size = radius*2 + 1\n  repeat size as i {\n    repeat radius*2 + 1 as j {\n      repeat i + 1 as k {\n      }\n    }\n  }",
            blur,
        )),
        "4,913 times per texel",
    );
    assert!(compiles(&pixel_with(
        "  let size = radius*2 + 1\n  repeat size as i {\n    repeat floor(radius*2) + 1 as j {\n      p.color = p.color + sample(a, p.uv + vector(i, j, 0)*p.texel)\n    }\n  }",
        blur
    )));
    assert_contains(&message(&pixel("  repeat p.uv as i {\n  }")), "scalar count");
}

#[test]
fn params_become_typed_controls_with_form_metadata_rules() {
    let declared = parameters(
        "param amount = 0.5 meta(step=0.05, max=1, min=0)\nparam offset = vector(0, 1, 0) meta(min=-pi, max=pi, step=0.1)\nparam tint = rgba(0.9, 0.4, 0.2, 1)\nwrangle pixels in a as p {\n}",
    );
    assert_eq!(
        declared[0],
        ScriptParameter {
            name: "amount".into(),
            kind: ScriptParameterKind::Scalar,
            default: vec![0.5],
            min: vec![0.0],
            max: vec![1.0],
            step: vec![0.05],
        }
    );
    assert_eq!(declared[1].kind, ScriptParameterKind::Vector);
    assert_eq!(declared[1].default, [0.0, 1.0, 0.0]);
    assert_eq!(declared[1].min, [-PI, -PI, -PI]);
    assert_eq!(
        declared[2],
        ScriptParameter {
            name: "tint".into(),
            kind: ScriptParameterKind::Color,
            default: vec![0.9, 0.4, 0.2, 1.0],
            min: vec![0.0; 4],
            max: vec![1.0; 4],
            step: vec![0.01; 4],
        }
    );
}

#[test]
fn param_declarations_are_validated() {
    let end = "\nwrangle pixels in a as p {\n}";
    assert_contains(&message(&format!("param s = 1{end}")), "missing min, max, step");
    assert_contains(&message(&format!("param v = vector(0, 0, 0) meta(min=0, max=1){end}")), "missing step");
    assert_contains(&message(&format!("param s = 2 meta(min=0, max=1, step=1){end}")), "min ≤ default ≤ max");
    assert_contains(&message(&format!("param s = 0 meta(min=0, max=1, step=0){end}")), "positive step");
    assert_contains(&message(&format!("param s = 0 meta(min=1, max=0, step=1){end}")), "min ≤ max");
    assert_contains(&message(&format!("param c = rgba(1, 1, 1, 1) meta(max=2){end}")), "0–1");
    assert_contains(&message(&format!("param c = rgba(2, 1, 1, 1){end}")), "0–1");
    assert_contains(
        &message(&format!("param s = 1 meta(min=0, max=1, size=1){end}")),
        "Unknown parameter metadata 'size'",
    );
    assert_contains(
        &message(&format!("param s = 1 meta(min=0, min=1, max=1, step=1){end}")),
        "Duplicate metadata 'min'",
    );
    assert_contains(
        &message(&format!("param s = 1 meta(min=0, max=1, step=1)\nparam s = 1 meta(min=0, max=1, step=1){end}")),
        "Duplicate parameter 's'",
    );
    assert_contains(&message(&format!("param s = a.r meta(min=0, max=1, step=1){end}")), "must be constants");
    assert_contains(&message(&format!("param s = 1 meta(min=0, max=vector(1, 1, 1), step=1){end}")), "constant number");

    let position = failure(&format!("param s = 0 meta(min=0, max=1, step=-1){end}"));
    assert_eq!((position.line, position.column), (1, 32));
}

#[test]
fn stored_values_override_defaults_clamped_ignoring_anything_mistyped() {
    let declared = parameters(
        "param k = 0.5 meta(min=0, max=1, step=0.1)\nparam v = vector(0, 0, 0) meta(min=-1, max=1, step=0.1)\nparam c = rgba(0.1, 0.2, 0.3, 0.4)\nwrangle pixels in a as p {\n}",
    );
    assert_eq!(resolve_script_values_text(&declared, "{}"), [vec![0.5], vec![0.0, 0.0, 0.0], vec![0.1, 0.2, 0.3, 0.4]]);
    assert_eq!(
        resolve_script_values_text(&declared, r#"{"k":7,"v":[0.5,-3,0.25],"c":[1,0,0],"other":3}"#),
        [vec![1.0], vec![0.5, -1.0, 0.25], vec![1.0, 0.0, 0.0, 0.4]]
    );
    assert_eq!(
        resolve_script_values_text(&declared, r#"{"k":[1],"v":2,"c":[1,1]}"#),
        [vec![0.5], vec![0.0, 0.0, 0.0], vec![0.1, 0.2, 0.3, 0.4]]
    );
    assert_eq!(resolve_script_values_text(&declared, "not json"), resolve_script_values_text(&declared, "{}"));
    assert!(parse_script_values("[1, 2]").is_empty());
    let parsed = parse_script_values(r#"{"a": 1, "b": "x", "c": [1, 2]}"#);
    assert_eq!(parsed.keys().collect::<Vec<_>>(), ["a", "c"]);
}

#[test]
fn the_default_scripts_compile() {
    let pixel_script = compile_pixel_script(DEFAULT_PIXEL_SCRIPT, PIXEL).unwrap();
    let names: Vec<&str> = pixel_script.parameters.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["scale", "amount", "tint"]);
    assert_eq!(pixel_script.inputs, ["a"]);
    assert_eq!(pixel_script.writes, ["color", "value"]);

    let material_script = compile_pixel_script(DEFAULT_MATERIAL_SCRIPT, MATERIAL).unwrap();
    assert_eq!(material_script.inputs, ["material"]);
    assert_eq!(material_script.writes, ["baseColor", "height", "roughness"]);
}

#[test]
fn generated_kernels_declare_the_entry_point_and_the_binding_layout() {
    for kind in [PIXEL, MATERIAL] {
        let source = if kind == PIXEL { DEFAULT_PIXEL_SCRIPT } else { DEFAULT_MATERIAL_SCRIPT };
        let compiled = compile_pixel_script(source, kind).unwrap();
        let layout = script_kernel_layout(kind);
        assert_eq!(compiled.entry, SCRIPT_ENTRY);
        assert!(compiled.wgsl.contains(&format!("@compute @workgroup_size(8, 8)\nfn {SCRIPT_ENTRY}(")));

        // Params at 1, then every read and write in order; the frame (0) comes from common.wgsl.
        let bindings: Vec<usize> = compiled
            .wgsl
            .match_indices("@binding(")
            .map(|(index, _)| {
                let rest = &compiled.wgsl[index + 9..];
                rest[..rest.find(')').unwrap()].parse().unwrap()
            })
            .collect();
        let expected: Vec<usize> = (1..=1 + layout.reads.len() + layout.writes.len()).collect();
        assert_eq!(bindings, expected);
        for format in layout.writes {
            assert!(compiled.wgsl.contains(&format!("texture_storage_2d<{}, write>", format.wgsl_name())));
        }
    }
}

#[test]
fn the_uniform_struct_is_the_seed_then_each_parameter_component_in_order() {
    let compiled = compile_pixel_script(
        "param k = 1 meta(min=0, max=2, step=1)\nparam v = vector(0, 0, 0) meta(min=0, max=1, step=1)\nparam c = rgba(0, 0, 0, 1)\nwrangle pixels in a as p {\n  p.value = k + v.x + c.a\n}",
        PIXEL,
    )
    .unwrap();
    let start = compiled.wgsl.find("struct Params {").unwrap();
    let end = start + compiled.wgsl[start..].find('}').unwrap();
    let types: Vec<&str> = compiled.wgsl[start..end]
        .lines()
        .skip(1)
        .filter_map(|line| line.trim().strip_suffix(',').and_then(|field| field.split(": ").nth(1)))
        .collect();
    let mut expected = vec!["u32"];
    expected.extend(std::iter::repeat_n("f32", 1 + 3 + 4));
    assert_eq!(types, expected);
}

#[test]
fn every_builtin_type_checks_and_generates_code() {
    let argument = |ty: &str| match ty {
        "scalar" => "p.value + 2",
        "vector" => "p.uv",
        _ => "p.color",
    };
    for builtin in builtins() {
        // The longest overload, with runtime arguments so nothing folds away.
        let mut args = vec![argument("scalar"); builtin.arity].join(", ");
        if let Some(last) = builtin.overloads.last() {
            args = last.parameters.iter().map(|p| argument(p.types[0].id())).collect::<Vec<_>>().join(", ");
        }
        if builtin.name == "sample" {
            args = "a, p.uv".to_owned();
        }
        let source = pixel(&format!("  let r = {}({args})", builtin.name));
        assert!(compile_pixel_script(&source, PIXEL).is_ok(), "{}({args})", builtin.name);
    }
}

#[test]
fn compiled_scripts_are_cached_by_kind_and_source() {
    let source = pixel("  p.value = 0.5");
    assert!(Arc::ptr_eq(
        &compile_pixel_script(&source, PIXEL).unwrap(),
        &compile_pixel_script(&source, PIXEL).unwrap()
    ));
    assert!(!Arc::ptr_eq(
        &compile_pixel_script(&source, PIXEL).unwrap(),
        &compile_pixel_script(&format!("{source}\n"), PIXEL).unwrap()
    ));
    assert_eq!(compile_pixel_script(&source, MATERIAL).unwrap_err().line, 2);
}

#[test]
fn the_script_nodes_compile_their_script_into_one_reusable_kernel() {
    let registry = create_registry();
    let kernels = |node: &str| registry.get(node).and_then(|definition| definition.host.dynamic_kernels).unwrap();
    let (pixel_kernels, material_kernels) = (kernels(node_type::SCRIPT_PIXEL), kernels(node_type::SCRIPT_MATERIAL));
    let first = pixel_kernels(&params! { "script" => DEFAULT_PIXEL_SCRIPT, "values" => "{}", "seed" => 0.0 }).unwrap();
    // Values are uniforms: they never change the kernel.
    let second =
        pixel_kernels(&params! { "script" => DEFAULT_PIXEL_SCRIPT, "values" => r#"{"amount": 0.2}"#, "seed" => 0.0 })
            .unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].key(), second[0].key());
    assert_eq!(first[0].shape.texture_reads, script_kernel_layout(PIXEL).reads.len());
    assert!(!material_kernels(&params! { "script" => DEFAULT_MATERIAL_SCRIPT, "values" => "{}" }).unwrap().is_empty());
    let broken = pixel_kernels(&params! { "script" => pixel("  p.value = fmb(p.uv, 4, 3)") }).unwrap_err();
    assert!(broken.starts_with("Line 3, column 13: Unknown function 'fmb'"), "{broken}");
}

#[test]
fn the_catalogs_describe_keywords_builtins_inputs_and_fields() {
    // A name can be both a keyword and a built-in (`min` in meta and min()), so look up by kind too.
    let find = |kind: ScriptKind, name: &str, symbol_kind: ScriptSymbolKind| {
        let symbols = &language_catalog(kind).symbols;
        symbols.iter().find(|symbol| symbol.name == name && symbol.kind == symbol_kind)
    };
    let pixel = |name: &str, kind: ScriptSymbolKind| find(ScriptKind::Pixel, name, kind);
    for keyword in ["param", "meta", "let", "if", "repeat", "wrangle", "in", "as"] {
        assert!(pixel(keyword, ScriptSymbolKind::Keyword).is_some(), "{keyword}");
    }
    for builtin in builtins() {
        let entry = pixel(builtin.name, ScriptSymbolKind::Function).unwrap();
        assert!(!entry.documentation.is_empty() && !entry.signatures.is_empty(), "{}", builtin.name);
    }
    assert_contains(&pixel("fbm", ScriptSymbolKind::Function).unwrap().documentation, "extension");
    assert_eq!(pixel("color", ScriptSymbolKind::Property).unwrap().writable, Some(true));
    assert_eq!(pixel("uv", ScriptSymbolKind::Property).unwrap().writable, Some(false));
    assert!(pixel("d", ScriptSymbolKind::Variable).is_some());
    let material = |name: &str, kind: ScriptSymbolKind| find(ScriptKind::Material, name, kind);
    assert_eq!(material("roughness", ScriptSymbolKind::Property).unwrap().writable, Some(true));
    assert!(material("d", ScriptSymbolKind::Variable).is_none());
}

#[test]
fn suggestions_count_swapped_letters_as_one_edit() {
    assert_eq!(edit_distance("fmb", "fbm"), 1);
    assert_eq!(edit_distance("colour", "color"), 1);
    assert_eq!(closest_name("smoothstpe", ["smoothstep", "step"]), Some("smoothstep"));
    assert_eq!(closest_name("Sin", ["sin", "cos"]), Some("sin"));
    assert_eq!(closest_name("zzz", ["sin", "cos"]), None);
}
