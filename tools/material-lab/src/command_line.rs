// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Build a .materiallab document without the editor: the engine material, FORM instance swatch, PNG maps, MaterialX and
//! the document, written to a folder. For asset pipelines. A Joy Material Gen .joymat is converted first, so existing
//! Material Gen graphs can become engine materials directly.
//!
//!   materiallab presets/old-brick.materiallab --out build/old-brick
//!   materiallab tests/fixtures/bricks.joymat --out build/bricks
//!   materiallab my.materiallab --out out --resolution 2048 \
//!     --formats engine,forminst,maps,materialx,document --encoding webp --normals directx
//!
//! (`formlab` is still taken as an older name for `forminst`.) `--add-to` adds the material to FORM instances that
//! already exist (replacing one of the same name), so their scripts can use it with `material(geometry, "Name")`. It
//! changes nothing unless joy-engine accepts the material; with it and no `--out`, nothing goes to `build/`.
//!
//!   materiallab presets/old-brick.materiallab --add-to courtyard.forminst
//!
//! Exits 2 for bad arguments (a file that isn't a FORM instance included), 1 when the build fails or joy-engine would
//! refuse the material, 0 otherwise. Runs on any GPU wgpu finds (a software one such as lavapipe works, slowly).
//!
//! `materiallab presets` writes the bundled examples from their code (`presets::generate`) into `presets/` (or
//! `--out`); with `--check` it writes nothing, lists the files that no longer match and exits 1 if any don't.
//!
//!   materiallab presets --out presets
//!   materiallab presets --check

use crate::constants::MATERIAL_EXTENSION;
use crate::document::{
    OpenedFrom,
    open_document,
};
use crate::export::build::{
    ExportFormat,
    ExportOptions,
    NormalFormat,
    build_export,
};
use crate::export::engine_material::engine_reads_materials;
use crate::export::form_instance::{
    add_material_to_form_instance,
    add_material_to_form_instance_file,
};
use crate::export::maps::ImageEncoding;
use crate::gpu::lab_gpu::LabGpu;
use crate::nodes::create_registry;
use crate::presets::generate::create_presets;
use joy_engine::node_graph::io::{
    ZipEntry,
    write_file,
};
use std::path::{
    Path,
    PathBuf,
};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

// Exit codes, so asset pipelines can tell a mistyped command from a material that failed.
const EXIT_FAILED: u8 = 1;
const EXIT_USAGE: u8 = 2;

const DEFAULT_FORMATS: &str = "engine,forminst,maps,document";
const USAGE: &str = "Usage: materiallab <file.materiallab | file.joymat> [--out dir] [--resolution 1024] [--formats engine,forminst,maps,materialx,document] [--encoding auto|png|webp] [--normals opengl|directx] [--add-to instance.forminst]...
       materiallab presets [--out presets] [--check]";

// The largest texture a build makes.
const MAX_RESOLUTION: u32 = 8192;

struct Arguments {
    input: PathBuf,
    /// `None`: `build`, unless the material goes into documents.
    out: Option<PathBuf>,
    resolution: Option<String>,
    formats: String,
    encoding: String,
    normals: String,
    add_to: Vec<PathBuf>,
}

/// The arguments: the first argument that isn't a flag or a flag's value is the input; each flag takes the next
/// argument.
fn parse_arguments(args: &[String]) -> Option<Arguments> {
    let input = args
        .iter()
        .enumerate()
        .find(|(index, arg)| !arg.starts_with("--") && (*index == 0 || !args[index - 1].starts_with("--")))
        .map(|(_, arg)| PathBuf::from(arg))?;
    let option = |name: &str| args.iter().position(|arg| arg == name).and_then(|index| args.get(index + 1)).cloned();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        return None;
    }
    Some(Arguments {
        input,
        out: option("--out").map(PathBuf::from),
        resolution: option("--resolution"),
        formats: option("--formats").unwrap_or_else(|| DEFAULT_FORMATS.to_owned()),
        encoding: option("--encoding").unwrap_or_else(|| "auto".to_owned()),
        normals: option("--normals").unwrap_or_else(|| "opengl".to_owned()),
        add_to: args
            .iter()
            .enumerate()
            .filter(|(_, arg)| *arg == "--add-to")
            .filter_map(|(index, _)| args.get(index + 1).map(PathBuf::from))
            .collect(),
    })
}

/// Run the command line with `args` (without the program's name). Exits 2 for bad arguments, 1 when the build fails or
/// the engine would refuse the material, and 0 otherwise.
pub fn run(args: impl IntoIterator<Item = String>) -> ExitCode {
    let args: Vec<String> = args.into_iter().collect();
    if args.first().is_some_and(|first| first == "presets") {
        return presets(&args[1..]);
    }
    let Some(arguments) = parse_arguments(&args) else {
        eprintln!("{USAGE}");
        return ExitCode::from(EXIT_USAGE);
    };
    let text = match std::fs::read_to_string(&arguments.input) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("Can't read {}: {error}", arguments.input.display());
            return ExitCode::from(EXIT_FAILED);
        }
    };

    // The document's own resolution unless --resolution says otherwise.
    let stored_resolution = serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|value| value.pointer("/settings/resolution").and_then(|value| value.as_f64()));
    let resolution_text = arguments
        .resolution
        .clone()
        .unwrap_or_else(|| joy_engine::node_graph::json::format_number(stored_resolution.unwrap_or(1024.0)));
    let resolution =
        resolution_text.trim().parse::<f64>().ok().filter(|value| value.fract() == 0.0 && value.is_finite());
    let formats: Vec<Result<ExportFormat, String>> =
        arguments.formats.split(',').map(|id| ExportFormat::from_id(id).ok_or_else(|| id.to_owned())).collect();
    let encoding = ImageEncoding::from_id(&arguments.encoding);
    let normals = NormalFormat::from_id(&arguments.normals);
    let mut unknown: Vec<String> = formats.iter().filter_map(|format| format.clone().err()).collect();
    if encoding.is_none() {
        unknown.push(arguments.encoding.clone());
    }
    if normals.is_none() {
        unknown.push(arguments.normals.clone());
    }
    let resolution = match resolution {
        Some(resolution) if unknown.is_empty() && (1.0..=f64::from(MAX_RESOLUTION)).contains(&resolution) => {
            resolution as u32
        }
        _ => {
            let plural = if unknown.len() == 1 { "" } else { "s" };
            let listed = if unknown.is_empty() { resolution_text } else { unknown.join(", ") };
            eprintln!("Unknown option value{plural}: {listed}.\n{USAGE}");
            return ExitCode::from(EXIT_USAGE);
        }
    };
    let mut options = ExportOptions {
        resolution,
        formats: formats.into_iter().filter_map(Result::ok).collect(),
        encoding: encoding.expect("checked above"),
        normal_format: normals.expect("checked above"),
    };

    // The documents the material goes into, checked before the build.
    if let Err(message) = check_documents(&arguments.add_to) {
        eprintln!("{message}");
        return ExitCode::from(EXIT_USAGE);
    }
    if !arguments.add_to.is_empty() && !options.formats.contains(&ExportFormat::Engine) {
        options.formats.push(ExportFormat::Engine);
    }

    match build(&arguments, &text, &options) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(EXIT_FAILED)
        }
    }
}

/// Every `--add-to` file has to be a FORM instance the material can go into.
fn check_documents(documents: &[PathBuf]) -> Result<(), String> {
    for document in documents {
        let text =
            std::fs::read_to_string(document).map_err(|error| format!("Can't read {}: {error}", document.display()))?;
        // Adding the Default material is a dry run: the file has to be one.
        add_material_to_form_instance(&text, &crate::export::engine_material::default_form_material())
            .map_err(|error| format!("{}: {error}", document.display()))?;
    }
    Ok(())
}

fn build(arguments: &Arguments, text: &str, options: &ExportOptions) -> Result<ExitCode, String> {
    let registry = Arc::new(create_registry());
    let stem = arguments.input.file_stem().and_then(|stem| stem.to_str());
    let (document, issues, from) = open_document(text, stem, &registry)?;
    let verb = if from == OpenedFrom::MaterialGen { "imported" } else { "repaired" };
    for issue in &issues {
        eprintln!("{verb}: {}", issue.message);
    }

    let gpu = LabGpu::headless().map_err(|error| error.to_string())?;
    let started = Instant::now();
    let result = build_export(&gpu, &registry, &document, options, &mut |_| {})?;

    let out = match &arguments.out {
        Some(out) => Some(out.clone()),
        None if !arguments.add_to.is_empty() => None,
        None => Some(PathBuf::from("build")),
    };
    if let Some(out) = out {
        write_entries(&out, &result.entries)?;
    }
    for note in &result.notes {
        println!("{note}");
    }
    let mut code = ExitCode::SUCCESS;
    for problem in &result.problems {
        eprintln!("engine: {}", problem.message);
        code = ExitCode::from(EXIT_FAILED);
    }

    // joy-engine's own reader has the last word.
    if result.problems.is_empty()
        && let Some(material) = &result.engine_material
        && let Err(message) = engine_reads_materials(std::slice::from_ref(material))
    {
        eprintln!("engine: {message}");
        code = ExitCode::from(EXIT_FAILED);
    }

    // Into the documents, only once the engine takes it.
    if !arguments.add_to.is_empty() && code == ExitCode::SUCCESS {
        let material = result.engine_material.as_ref().expect("--add-to adds the engine format");
        for document in &arguments.add_to {
            add_material_to_form_instance_file(document, material)?;
            println!("added {} to {}", material.name, absolute(document).display());
        }
    } else if !arguments.add_to.is_empty() {
        eprintln!("Not added to the instances: joy-engine wouldn't read the material.");
    }
    println!("Built {}² on {} in {:.1} s.", options.resolution, gpu.adapter_info(), started.elapsed().as_secs_f64());
    Ok(code)
}

/// Write the bundled examples from their code, or with `--check`, report the ones that no longer match.
fn presets(args: &[String]) -> ExitCode {
    let check = args.iter().any(|arg| arg == "--check");
    let out = match args.iter().position(|arg| arg == "--out") {
        Some(index) => match args.get(index + 1) {
            Some(folder) => PathBuf::from(folder),
            None => {
                eprintln!("{USAGE}");
                return ExitCode::from(EXIT_USAGE);
            }
        },
        None => PathBuf::from("presets"),
    };
    let known = |arg: &String| {
        arg == "--check"
            || arg == "--out"
            || args.iter().position(|a| a == "--out").is_some_and(|index| args.get(index + 1) == Some(arg))
    };
    if let Some(unknown) = args.iter().find(|arg| !known(arg)) {
        eprintln!("Unknown argument: {unknown}.\n{USAGE}");
        return ExitCode::from(EXIT_USAGE);
    }
    let registry = create_registry();
    let mut stale = Vec::new();
    for preset in create_presets(&registry) {
        let path = out.join(format!("{}.{MATERIAL_EXTENSION}", preset.name));
        if check {
            if std::fs::read_to_string(&path).ok().as_deref() != Some(preset.text.as_str()) {
                stale.push(absolute(&path));
            }
            continue;
        }
        if let Err(message) = write_file(&path, preset.text.as_bytes()) {
            eprintln!("{message}");
            return ExitCode::from(EXIT_FAILED);
        }
        println!("wrote {}", absolute(&path).display());
    }
    if stale.is_empty() {
        return ExitCode::SUCCESS;
    }
    let listed: Vec<String> = stale.iter().map(|path| path.display().to_string()).collect();
    eprintln!("Out of date (run materiallab presets):\n{}", listed.join("\n"));
    ExitCode::from(EXIT_FAILED)
}

/// Write an export's files straight into `folder` (without the archive's top folder), listing each on stdout.
fn write_entries(folder: &Path, entries: &[ZipEntry]) -> Result<(), String> {
    for entry in entries {
        let relative: PathBuf = entry.name.split('/').skip(1).collect();
        let target = folder.join(relative);
        write_file(&target, &entry.data)?;
        println!("wrote {}", absolute(&target).display());
    }
    Ok(())
}

/// `path` from the root, for messages.
fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}
