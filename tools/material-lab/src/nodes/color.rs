// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Color: ramps, hue/saturation/lightness, and moving between color and gray channels.

use super::adjust::per_texel_output;
use super::{
    EvalResult,
    LabNodeDefinition,
    color_in,
    color_out,
    gray_in,
    gray_out,
    mask_in,
    node,
    option_index,
};
use crate::constants::{
    category,
    node_type,
    port,
    port_type,
};
use crate::gpu::UniformWriter;
use crate::gpu::kernel::{
    KernelSpec,
    WriteFormat::{
        R32Float,
        Rgba32Float,
    },
    kernel,
};
use crate::gpu::node_context::NodeContext;
use crate::gpu::recorder::Dispatch;
use crate::gpu::textures::{
    Field,
    FieldKind,
    NodeValue,
};
use crate::shaders::nodes as source;
use joy_engine::node_graph::{
    ParamReader,
    PortSpec,
    RampStop,
    bake_ramp,
    param,
};

pub static GRADIENT_MAP: KernelSpec =
    kernel("gradient map", source::GRADIENT_MAP, "gradientMap", 1, &[Rgba32Float]).tables(1);
pub static HSL: KernelSpec = kernel("hsl", source::HSL, "hsl", 2, &[Rgba32Float]);
pub static GRAYSCALE: KernelSpec = kernel("grayscale", source::GRAYSCALE, "grayscale", 1, &[R32Float]);
pub static SPLIT_RGBA: KernelSpec =
    kernel("split rgba", source::SPLIT_RGBA, "splitRgba", 1, &[R32Float, R32Float, R32Float, R32Float]);
pub static MERGE_RGBA: KernelSpec = kernel("merge rgba", source::MERGE_RGBA, "mergeRgba", 4, &[Rgba32Float]);

// Ramp lookup table entries; the kernel interpolates between them.
const RAMP_TABLE_SIZE: usize = 256;

pub const CUSTOM_RAMP: &str = "custom";

/// A named color ramp (sRGB).
pub struct RampPreset {
    pub id: &'static str,
    pub title: &'static str,
    pub stops: &'static [RampStop],
}

/// Named color ramps for Gradient Map's preset menu, and for a ramp editor to offer as starting points.
pub const RAMP_PRESETS: [RampPreset; 6] = [
    RampPreset {
        id: "rust",
        title: "Rust",
        stops: &[
            RampStop::new(0.0, [0.09, 0.05, 0.035]),
            RampStop::new(0.3, [0.29, 0.11, 0.05]),
            RampStop::new(0.6, [0.55, 0.24, 0.09]),
            RampStop::new(0.85, [0.72, 0.42, 0.18]),
            RampStop::new(1.0, [0.83, 0.6, 0.34]),
        ],
    },
    RampPreset {
        id: "wood",
        title: "Wood",
        stops: &[
            RampStop::new(0.0, [0.2, 0.1, 0.05]),
            RampStop::new(0.35, [0.4, 0.23, 0.12]),
            RampStop::new(0.7, [0.6, 0.4, 0.23]),
            RampStop::new(1.0, [0.76, 0.58, 0.38]),
        ],
    },
    RampPreset {
        id: "stone",
        title: "Stone",
        stops: &[
            RampStop::new(0.0, [0.16, 0.16, 0.16]),
            RampStop::new(0.4, [0.36, 0.35, 0.33]),
            RampStop::new(0.75, [0.53, 0.51, 0.48]),
            RampStop::new(1.0, [0.71, 0.69, 0.65]),
        ],
    },
    RampPreset {
        id: "moss",
        title: "Moss",
        stops: &[
            RampStop::new(0.0, [0.06, 0.08, 0.03]),
            RampStop::new(0.35, [0.17, 0.24, 0.06]),
            RampStop::new(0.7, [0.33, 0.43, 0.12]),
            RampStop::new(1.0, [0.55, 0.6, 0.27]),
        ],
    },
    RampPreset {
        id: "sand",
        title: "Sand",
        stops: &[
            RampStop::new(0.0, [0.42, 0.33, 0.22]),
            RampStop::new(0.5, [0.67, 0.56, 0.4]),
            RampStop::new(1.0, [0.86, 0.77, 0.62]),
        ],
    },
    RampPreset {
        id: "copper",
        title: "Copper patina",
        stops: &[
            RampStop::new(0.0, [0.23, 0.11, 0.06]),
            RampStop::new(0.4, [0.62, 0.33, 0.2]),
            RampStop::new(0.7, [0.36, 0.55, 0.47]),
            RampStop::new(1.0, [0.55, 0.78, 0.69]),
        ],
    },
];

fn ramp_choices() -> Vec<(&'static str, &'static str)> {
    std::iter::once((CUSTOM_RAMP, "Custom ramp"))
        .chain(RAMP_PRESETS.iter().map(|preset| (preset.id, preset.title)))
        .collect()
}

const GRAY_CHANNELS: [(&str, &str); 7] = [
    ("luminance", "Luminance"),
    ("average", "Average"),
    ("max", "Brightest channel"),
    ("red", "Red"),
    ("green", "Green"),
    ("blue", "Blue"),
    ("alpha", "Alpha"),
];

/// (port id, title, value when unwired)
const CHANNEL_PORTS: [(&str, &str, f64); 4] =
    [("r", "Red", 0.0), ("g", "Green", 0.0), ("b", "Blue", 0.0), ("a", "Alpha", 1.0)];

fn ramp_stops<'a>(choice: &str, custom: &'a [RampStop]) -> &'a [RampStop] {
    RAMP_PRESETS.iter().find(|preset| preset.id == choice).map_or(custom, |preset| preset.stops)
}

pub fn nodes() -> Vec<LabNodeDefinition> {
    vec![
        node(node_type::GRADIENT_MAP, "Gradient Map", category::COLOR, vec![&GRADIENT_MAP], gradient_map)
            .description("Color a gray input through a ramp: dark values take the left color, bright ones the right. The quickest way from a height or mask to a base color.")
            .keywords(["colorize", "ramp", "gradient", "lut", "tint", "palette", "color map"])
            .inputs([gray_in()])
            .outputs([color_out()])
            .params([
                param::option("preset", ramp_choices(), CUSTOM_RAMP).title("Colors").help("A ready-made ramp, or your own below."),
                param::ramp(
                    "ramp",
                    [
                        RampStop::new(0.0, [0.09, 0.14, 0.22]),
                        RampStop::new(0.55, [0.52, 0.5, 0.47]),
                        RampStop::new(1.0, [0.96, 0.94, 0.9]),
                    ],
                )
                .visible_when("preset", [CUSTOM_RAMP]),
            ]),
        node(node_type::HSL, "HSL", category::COLOR, vec![&HSL], hsl)
            .description("Shift the hue, scale the saturation and lift or lower the lightness of a color.")
            .keywords(["hue", "saturation", "lightness", "color correct", "color correct", "tint", "desaturate"])
            .inputs([color_in(), mask_in()])
            .outputs([color_out()])
            .params([
                param::float("hue", -0.5, 0.5, 0.0).help("Turns around the color wheel: ±0.5 is the opposite hue."),
                param::float("saturation", 0.0, 2.0, 1.0).help("Multiplier: 0 is gray, 2 doubles it."),
                param::float("lightness", -1.0, 1.0, 0.0).help("Added to lightness: -1 is black, 1 is white."),
            ]),
        node(node_type::GRAYSCALE, "Grayscale", category::COLOR, vec![&GRAYSCALE], grayscale)
            .description("Turn a color into gray: its luminance, the average or brightest of its channels, or a single channel.")
            .keywords(["desaturate", "luminance", "luma", "convert", "channel", "extract"])
            .inputs([color_in()])
            .outputs([gray_out()])
            .params([param::option("channel", GRAY_CHANNELS, "luminance")
                .title("From")
                .help("Luminance weighs green most, as the eye does; it's what a color wire turns into on its own.")]),
        node(node_type::SPLIT_RGBA, "Split RGBA", category::COLOR, vec![&SPLIT_RGBA], split_rgba)
            .description("Separate a color into its red, green, blue and alpha channels, each as its own gray map. Unpacks packed maps like ORM.")
            .keywords(["channels", "separate", "unpack", "extract", "orm"])
            .inputs([color_in()])
            .outputs(CHANNEL_PORTS.map(|(id, title, _)| PortSpec::new(id, title, port_type::GRAY))),
        node(node_type::MERGE_RGBA, "Merge RGBA", category::COLOR, vec![&MERGE_RGBA], merge_rgba)
            .description("Pack up to four gray maps into one color's red, green, blue and alpha. Unwired channels use the values below.")
            .keywords(["channels", "pack", "combine", "join", "orm"])
            .inputs(CHANNEL_PORTS.map(|(id, title, _)| PortSpec::new(id, title, port_type::GRAY).optional()))
            .outputs([color_out()])
            .params(CHANNEL_PORTS.map(|(id, title, fallback)| {
                param::float(id, 0.0, 1.0, fallback).title(title).help(format!("Used when {title} isn't wired."))
            })),
    ]
}

fn gradient_map(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let source = context.require_field(port::IN)?;
    let stops = ramp_stops(p.string("preset"), p.ramp("ramp"));
    let table = context.recorder.storage(&joy_engine::compute::f32_bytes(&bake_ramp(stops, RAMP_TABLE_SIZE)), "ramp");
    let writer = UniformWriter::new().u32(RAMP_TABLE_SIZE as u32);
    let output = per_texel_output(context, port::OUT, FieldKind::Color, &[&source])?;
    context.run(&GRADIENT_MAP, Dispatch::new(writer).reads([&source]).write(&output).table(&table))
}

fn hsl(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let source = context.require_field(port::IN)?;
    let mask = context.field_or(port::MASK, FieldKind::Gray, &[1.0])?;
    let writer = UniformWriter::new().f32(p.number("hue")).f32(p.number("saturation")).f32(p.number("lightness"));
    let output = per_texel_output(context, port::OUT, FieldKind::Color, &[&source, &mask])?;
    context.run(&HSL, Dispatch::new(writer).reads([&source, &mask]).write(&output))
}

fn grayscale(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    let source = context.require_field(port::IN)?;
    let writer = UniformWriter::new().u32(option_index(&GRAY_CHANNELS, p.string("channel")));
    let output = per_texel_output(context, port::OUT, FieldKind::Gray, &[&source])?;
    context.run(&GRAYSCALE, Dispatch::new(writer).reads([&source]).write(&output))
}

fn split_rgba(context: &mut NodeContext, _p: &ParamReader) -> EvalResult {
    let source = context.require_field(port::IN)?;
    let mut outputs = Vec::new();
    for (id, _, _) in CHANNEL_PORTS {
        outputs.push(per_texel_output(context, id, FieldKind::Gray, &[&source])?);
    }
    let mut dispatch = Dispatch::plain().reads([&source]);
    for output in &outputs {
        dispatch = dispatch.write(output);
    }
    context.run(&SPLIT_RGBA, dispatch)
}

fn merge_rgba(context: &mut NodeContext, p: &ParamReader) -> EvalResult {
    if !CHANNEL_PORTS.iter().any(|(id, _, _)| context.has(id)) {
        let value: Vec<f64> = CHANNEL_PORTS.iter().map(|(id, _, _)| p.number(id)).collect();
        let constant = context.constant(FieldKind::Color, &value);
        return context.set_output(port::OUT, NodeValue::Field(constant));
    }
    let mut channels: Vec<Field> = Vec::new();
    for (id, _, _) in CHANNEL_PORTS {
        channels.push(context.field_or(id, FieldKind::Gray, &[p.number(id)])?);
    }
    let output = per_texel_output(context, port::OUT, FieldKind::Color, &channels.iter().collect::<Vec<_>>())?;
    context.run(&MERGE_RGBA, Dispatch::plain().reads(&channels).write(&output))
}
