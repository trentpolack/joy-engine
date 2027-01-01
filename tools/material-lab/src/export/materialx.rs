// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! MaterialX 1.39 documents that point at the exported maps.

use joy_engine::node_graph::js;

/// File names of the exported maps a MaterialX document points at, relative to the `.mtlx` file. `None` for maps the
/// export left out (constant channels go in as values instead).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MaterialXMaps {
    pub base_color: Option<String>,
    pub normal: Option<String>,
    pub orm: Option<String>,
    pub emissive: Option<String>,
}

/// Constant values for channels without a map.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialXConstants {
    pub base_color: [f64; 3],
    pub metallic: f64,
    pub roughness: f64,
    pub emissive: [f64; 3],
    pub alpha: f64,
}

/// A MaterialX 1.39 document: a `gltf_pbr` surface (the same model as the engine and glTF) fed by a node graph of
/// tiling `image` reads. Base and emissive color are tagged sRGB; normal and ORM are raw data, with the normal map
/// (OpenGL convention) through a `normalmap` node.
///
/// FORM EDITOR's own MaterialX import reads only constant `gltf_pbr` values, so for FORM EDITOR use the `.forminst` or
/// engine material export instead.
pub fn create_materialx(name: &str, maps: &MaterialXMaps, constants: &MaterialXConstants) -> String {
    let graph = format!("NG_{name}");
    let shader = format!("SR_{name}");
    let mut lines: Vec<String> =
        vec!["<?xml version=\"1.0\"?>".into(), "<materialx version=\"1.39\" colorspace=\"lin_rec709\">".into()];
    let mut outputs = Vec::new();
    let mut graph_lines = Vec::new();

    if let Some(file) = &maps.base_color {
        graph_lines.extend(image_node("base_color_image", "color3", file, Some("srgb_texture")));
        outputs.push(output("base_color_out", "color3", "base_color_image"));
    }
    if let Some(file) = &maps.orm {
        graph_lines.extend(image_node("orm_image", "vector3", file, None));
        for (index, channel) in ["occlusion", "roughness", "metallic"].iter().enumerate() {
            graph_lines.push(format!("    <extract name=\"{channel}\" type=\"float\">"));
            graph_lines.push("      <input name=\"in\" type=\"vector3\" nodename=\"orm_image\"/>".into());
            graph_lines.push(format!("      <input name=\"index\" type=\"integer\" value=\"{index}\"/>"));
            graph_lines.push("    </extract>".into());
            outputs.push(output(&format!("{channel}_out"), "float", channel));
        }
    }
    if let Some(file) = &maps.normal {
        graph_lines.extend(image_node("normal_image", "vector3", file, None));
        graph_lines.push("    <normalmap name=\"normal_map\" type=\"vector3\">".into());
        graph_lines.push("      <input name=\"in\" type=\"vector3\" nodename=\"normal_image\"/>".into());
        graph_lines.push("    </normalmap>".into());
        outputs.push(output("normal_out", "vector3", "normal_map"));
    }
    if let Some(file) = &maps.emissive {
        graph_lines.extend(image_node("emissive_image", "color3", file, Some("srgb_texture")));
        outputs.push(output("emissive_out", "color3", "emissive_image"));
    }
    if !graph_lines.is_empty() {
        lines.push(format!("  <nodegraph name=\"{graph}\">"));
        lines.extend(graph_lines);
        lines.extend(outputs);
        lines.push("  </nodegraph>".into());
    }

    lines.push(format!("  <gltf_pbr name=\"{shader}\" type=\"surfaceshader\">"));
    lines.push(match maps.base_color {
        Some(_) => connected("base_color", "color3", &graph, "base_color_out"),
        None => value("base_color", "color3", &constants.base_color),
    });
    let orm = maps.orm.is_some();
    lines.push(if orm {
        connected("metallic", "float", &graph, "metallic_out")
    } else {
        value("metallic", "float", &[constants.metallic])
    });
    lines.push(if orm {
        connected("roughness", "float", &graph, "roughness_out")
    } else {
        value("roughness", "float", &[constants.roughness])
    });
    if orm {
        lines.push(connected("occlusion", "float", &graph, "occlusion_out"));
    }
    if maps.normal.is_some() {
        lines.push(connected("normal", "vector3", &graph, "normal_out"));
    }
    lines.push(match maps.emissive {
        Some(_) => connected("emissive", "color3", &graph, "emissive_out"),
        None => value("emissive", "color3", &constants.emissive),
    });
    if constants.alpha < 1.0 {
        lines.push(value("alpha", "float", &[constants.alpha]));
    }
    lines.push("  </gltf_pbr>".into());
    lines.push(format!("  <surfacematerial name=\"{name}\" type=\"material\">"));
    lines.push(format!("    <input name=\"surfaceshader\" type=\"surfaceshader\" nodename=\"{shader}\"/>"));
    lines.push("  </surfacematerial>".into());
    lines.push("</materialx>".into());
    format!("{}\n", lines.join("\n"))
}

fn image_node(name: &str, kind: &str, file: &str, colorspace: Option<&str>) -> Vec<String> {
    let space = colorspace.map(|space| format!(" colorspace=\"{space}\"")).unwrap_or_default();
    vec![
        format!("    <image name=\"{name}\" type=\"{kind}\">"),
        format!("      <input name=\"file\" type=\"filename\" value=\"{}\"{space}/>", escape_xml(file)),
        "      <input name=\"uaddressmode\" type=\"string\" value=\"periodic\"/>".into(),
        "      <input name=\"vaddressmode\" type=\"string\" value=\"periodic\"/>".into(),
        "    </image>".into(),
    ]
}

fn output(name: &str, kind: &str, node: &str) -> String {
    format!("    <output name=\"{name}\" type=\"{kind}\" nodename=\"{node}\"/>")
}

fn connected(name: &str, kind: &str, graph: &str, output_name: &str) -> String {
    format!("    <input name=\"{name}\" type=\"{kind}\" nodegraph=\"{graph}\" output=\"{output_name}\"/>")
}

fn value(name: &str, kind: &str, values: &[f64]) -> String {
    let text: Vec<String> =
        values.iter().map(|component| js::number_to_string(js::round(component * 10000.0) / 10000.0)).collect();
    format!("    <input name=\"{name}\" type=\"{kind}\" value=\"{}\"/>", text.join(", "))
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
#[path = "materialx.test.rs"]
mod tests;
