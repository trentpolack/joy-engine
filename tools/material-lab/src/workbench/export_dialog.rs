// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The Export dialog: pick a resolution and files, build on the GPU in the background, check the engine material against
//! the engine's budget, and save one ZIP, or add the material to a FORM instance that already exists.

use crate::document::{
    MaterialDocument,
    document_name,
};
use crate::export::build::{
    BudgetLine,
    ExportFormat,
    ExportOptions,
    ExportResult,
    NormalFormat,
    build_export,
};
use crate::export::engine_material::{
    EngineMaterial,
    engine_limits,
    engine_reads_materials,
    format_bytes,
};
use crate::export::form_instance::{
    FORM_INSTANCE_EXTENSION,
    add_material_to_form_instance_file,
};
use crate::export::maps::ImageEncoding;
use crate::export::names::slug;
use crate::gpu::lab_gpu::LabGpu;
use crate::nodes::LabRegistry;
use crate::settings::RESOLUTIONS;
use crate::workbench::Notice;
use crate::workbench::background_work::{
    Job,
    JobUpdate,
};
use crate::workbench::title_menu;
use joy_engine::development::graph_editor::param_row;
use joy_engine::development::page::{
    self,
    Action,
    PageUi,
    Tone,
};
use joy_engine::development::{
    FileFilter,
    OpenRequest,
    SaveRequest,
};
use joy_engine::node_graph::io::{
    ZipTimestamp,
    create_zip,
};
use joy_engine::runtime::unix_time_milliseconds;
use std::path::{
    Path,
    PathBuf,
};
use std::sync::Arc;

/// The name of the line that says how the export is going.
const STATUS_LINE: &str = "export-status";

/// A file the dialog offers, chosen with the checkbox called `name`.
struct FormatChoice {
    name: &'static str,
    format: ExportFormat,
    title: &'static str,
    detail: &'static str,
}

const FORMAT_CHOICES: [FormatChoice; 5] = [
    FormatChoice {
        name: "export-form-instance",
        format: ExportFormat::FormInstance,
        title: "FORM instance",
        detail: ".forminst: the material on a swatch, ready to open in FORM EDITOR or Joy Editor",
    },
    FormatChoice {
        name: "export-engine",
        format: ExportFormat::Engine,
        title: "Engine material",
        detail: ".material.json: a Joy Engine material with its maps embedded",
    },
    FormatChoice {
        name: "export-maps",
        format: ExportFormat::Maps,
        title: "PNG maps",
        detail: "Base color, normal, roughness, metallic, AO, ORM, 16-bit height, and emissive",
    },
    FormatChoice {
        name: "export-materialx",
        format: ExportFormat::Materialx,
        title: "MaterialX",
        detail: ".mtlx: a gltf_pbr material over the PNG maps, for DCC tools",
    },
    FormatChoice {
        name: "export-document",
        format: ExportFormat::Document,
        title: "Material Lab document",
        detail: ".materiallab: the editable graph",
    },
];

const DEFAULT_FORMATS: [ExportFormat; 4] =
    [ExportFormat::FormInstance, ExportFormat::Engine, ExportFormat::Maps, ExportFormat::Document];

/// Where an export goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportTarget {
    /// One ZIP with every chosen file, saved once it is built.
    Archive,
    /// The material, added to the FORM instance at this path.
    Instance(PathBuf),
}

/// What the author asked the dialog for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportAction {
    /// Build a ZIP.
    Archive,
    /// Choose the FORM instance to add the material to.
    ChooseInstance,
}

/// What a finished build leads to.
#[derive(Debug)]
pub enum ExportOutcome {
    /// The export is over; what to say about it.
    Finished(Notice),
    /// The ZIP to save. The dialog's [`saved`](ExportDialog::saved) or [`not_saved`](ExportDialog::not_saved) ends it.
    Save(SaveRequest),
}

/// An export as the dialog reports it.
#[derive(Debug)]
struct ExportSummary {
    message: String,
    failed: bool,
    /// The engine material built, and its maps against the engine's limits.
    material: Option<String>,
    budget: Vec<BudgetLine>,
    archive: Option<Archive>,
}

/// A built ZIP waiting for a place.
#[derive(Debug)]
struct Archive {
    name: String,
    bytes: Vec<u8>,
}

/// The dialog's state; open it with [`ExportDialog::open`].
pub struct ExportDialog {
    visible: bool,
    options: ExportOptions,
    status: String,
    failed: bool,
    summary: Option<ExportSummary>,
    job: Option<Job<ExportSummary>>,
}

impl Default for ExportDialog {
    fn default() -> Self {
        ExportDialog {
            visible: false,
            options: ExportOptions {
                resolution: 1024,
                formats: DEFAULT_FORMATS.to_vec(),
                encoding: ImageEncoding::Auto,
                normal_format: NormalFormat::OpenGl,
            },
            status: String::new(),
            failed: false,
            summary: None,
            job: None,
        }
    }
}

impl ExportDialog {
    /// Show the dialog for `document` (its export resolution preselected).
    pub fn open(&mut self, document: &MaterialDocument) {
        if self.job.is_none() {
            self.options.resolution = document.settings.resolution;
            self.report("", false);
            self.summary = None;
        }
        self.visible = true;
    }

    /// Whether an export is building.
    pub fn is_busy(&self) -> bool {
        self.job.is_some()
    }

    /// Build the material in the background and deliver it to `target`.
    pub fn start(
        &mut self,
        target: ExportTarget,
        document: MaterialDocument,
        gpu: Arc<LabGpu>,
        registry: Arc<LabRegistry>,
    ) {
        let mut options = self.options.clone();
        if matches!(target, ExportTarget::Instance(_)) {
            // A FORM instance takes the engine material alone.
            options.formats = vec![ExportFormat::Engine];
        }
        self.report("Building…", false);
        self.summary = None;
        self.job = Some(Job::start("material-lab export", move |on_progress| {
            run_export(&target, &document, &gpu, &registry, &options, on_progress)
        }));
    }

    /// Pick up progress; when a build just finished, what it leads to.
    pub fn poll(&mut self) -> Option<ExportOutcome> {
        let mut summary = match self.job.as_ref()?.poll()? {
            JobUpdate::Progress(message) => {
                self.status = message;
                return None;
            }
            JobUpdate::Done(summary) => summary,
            JobUpdate::Lost => ExportSummary::failed("The export stopped unexpectedly.".to_owned()),
        };
        self.job = None;
        let (message, failed) = (summary.message.clone(), summary.failed);
        let archive = summary.archive.take();
        self.summary = Some(summary);
        Some(match archive {
            Some(archive) => {
                self.report("Choose where to save the ZIP…", false);
                let filter = FileFilter::new("ZIP archive", &["zip"]);
                ExportOutcome::Save(SaveRequest::binary("Export material", archive.name, filter, archive.bytes))
            }
            None => {
                self.report(&message, failed);
                ExportOutcome::Finished(Notice::new(message, failed))
            }
        })
    }

    /// The ZIP was saved as `name`; what to say about it.
    pub fn saved(&mut self, name: &str) -> Notice {
        let (built, failed) =
            self.summary.as_ref().map_or((String::new(), false), |summary| (summary.message.clone(), summary.failed));
        let message = format!("Exported {name}: {built}");
        self.report(&message, failed);
        Notice::new(message, failed)
    }

    /// The ZIP wasn't saved, or the FORM instance couldn't be used: `message` says why.
    pub fn not_saved(&mut self, message: &str) {
        self.report(message, true);
    }

    /// Whether the dialog covers the page.
    pub fn is_open(&self) -> bool {
        self.visible
    }

    /// Build the dialog while it is open.
    pub fn build(&mut self, ui: &mut PageUi<'_>) -> Option<ExportAction> {
        if !self.visible {
            return None;
        }
        let mut open = true;
        let pressed = page::dialog(ui, "material-export", "Export", &mut open, |ui| {
            ui.class("hint").text(
                "Builds the material at the chosen resolution on the GPU, bakes normals and occlusion from its height, \
                 and packs the files into one ZIP, or adds the engine material to a FORM instance you already have. \
                 Channels that are the same everywhere become plain values instead of maps.",
            );
            ui.class("scroll material-export").id("export-form").element("div", |ui| {
                self.option_menus(ui);
                self.format_choices(ui);
                if let Some(summary) = &self.summary {
                    budget(ui, summary);
                }
            });
            if !self.status.is_empty() {
                page::label(ui, if self.failed { "error-text" } else { "hint" }, STATUS_LINE, &self.status);
            }
            self.buttons(ui)
        });
        let (action, close) = pressed.unwrap_or_default();
        self.visible = open && !close;
        action
    }

    fn report(&mut self, status: &str, failed: bool) {
        status.clone_into(&mut self.status);
        self.failed = failed;
    }

    fn option_menus(&mut self, ui: &mut PageUi<'_>) {
        let help = "Texels per side. The engine embeds each map up to 4 MB; 1024 fits as PNG, and 2048 usually needs \
                    WebP.";
        param_row(ui, "export-resolution", "Resolution", Some(help), |ui| {
            let size = |size: u32| format!("{size} × {size}");
            title_menu(ui, "export-resolution", &mut self.options.resolution, &RESOLUTIONS, size);
        });
        let help = "How maps are embedded in the engine material and FORM instance.";
        param_row(ui, "export-encoding", "Engine maps", Some(help), |ui| {
            let title = |encoding| encoding_title(encoding).to_owned();
            title_menu(ui, "export-encoding", &mut self.options.encoding, &ImageEncoding::ALL, title);
        });
        let help = "Normal convention for the PNG maps only; engine exports are always OpenGL.";
        param_row(ui, "export-normals", "PNG normals", Some(help), |ui| {
            let conventions = [NormalFormat::OpenGl, NormalFormat::DirectX];
            let title = |normals| normals_title(normals).to_owned();
            title_menu(ui, "export-normals", &mut self.options.normal_format, &conventions, title);
        });
    }

    fn format_choices(&mut self, ui: &mut PageUi<'_>) {
        for choice in &FORMAT_CHOICES {
            ui.class("material-format").id(choice.name).element("div", |ui| {
                let mut chosen = self.options.formats.contains(&choice.format);
                if page::checkbox(ui, choice.name, choice.title, &mut chosen) {
                    self.options.formats.retain(|format| *format != choice.format);
                    if chosen {
                        self.options.formats.push(choice.format);
                        self.options.formats.sort();
                    }
                }
                ui.class("hint").text(choice.detail);
            });
        }
    }

    /// The buttons: what was asked for, and whether to close.
    fn buttons(&mut self, ui: &mut PageUi<'_>) -> (Option<ExportAction>, bool) {
        let busy = self.is_busy();
        let (_, pressed) = ui.class("dialog-actions").id("export-actions").element("div", |ui| {
            let mut action = None;
            if busy {
                page::element(ui, "i", "joy-busy", "export-busy", |_| {});
            }
            let close = Action::new("export-close", "Close").clicked(ui);
            let instance = Action::new("export-instance", "Add to FORM instance…").enabled(!busy).tip(
                "Add the material to a .forminst you already have, so its script can use it with material(geometry, \
                 \"Name\").",
            );
            if instance.clicked(ui) {
                action = Some(ExportAction::ChooseInstance);
            }
            if Action::new("export-zip", "Export ZIP").tone(Tone::Primary).enabled(!busy).clicked(ui) {
                if self.options.formats.is_empty() {
                    self.report("Choose at least one file.", true);
                } else {
                    action = Some(ExportAction::Archive);
                }
            }
            (action, close)
        });
        pressed
    }
}

impl ExportSummary {
    fn failed(message: String) -> Self {
        ExportSummary {
            message,
            failed: true,
            material: None,
            budget: Vec::new(),
            archive: None,
        }
    }
}

/// The dialog request for the FORM instance to add a material to.
pub fn choose_instance() -> OpenRequest {
    let extension = FORM_INSTANCE_EXTENSION.trim_start_matches('.');
    OpenRequest::text("Add to FORM instance", FileFilter::new("FORM instance", &[extension]))
        .maximum_bytes(joy_engine::form::DOCUMENT_FILE_BYTES)
}

/// Build the material and deliver it to `target`; what to tell the author.
fn run_export(
    target: &ExportTarget,
    document: &MaterialDocument,
    gpu: &Arc<LabGpu>,
    registry: &Arc<LabRegistry>,
    options: &ExportOptions,
    on_progress: &mut dyn FnMut(&str),
) -> ExportSummary {
    let result = match build_export(gpu, registry, document, options, on_progress) {
        Ok(result) => result,
        Err(message) => return ExportSummary::failed(message),
    };
    let problems = problems(&result);
    let mut archive = None;
    let delivered = match target {
        ExportTarget::Archive => {
            on_progress("Packing…");
            let seconds = (unix_time_milliseconds() / 1000.0) as u64;
            let bytes = create_zip(&result.entries, ZipTimestamp::from_unix_seconds(seconds));
            let message = format!("{} files ({}).", result.entries.len(), format_bytes(bytes.len()));
            archive = Some(Archive {
                name: format!("{}.zip", slug(document_name(document))),
                bytes,
            });
            Ok(message)
        }
        // Nothing goes into a FORM instance that the engine wouldn't read.
        ExportTarget::Instance(_) if !problems.is_empty() => {
            Err("Not added: the engine wouldn't read the material.".to_owned())
        }
        ExportTarget::Instance(path) => {
            let material = result.engine_material.as_ref().ok_or_else(|| "No engine material was built.".to_owned());
            material.and_then(|material| add_to_instance(path, material))
        }
    };
    let failed = delivered.is_err() || !problems.is_empty();
    let mut parts = Vec::new();
    match delivered {
        Ok(message) => {
            parts.push(message);
            parts.extend(result.notes);
        }
        Err(message) => parts.push(message),
    }
    parts.extend(problems);
    ExportSummary {
        message: parts.join(" "),
        failed,
        material: result.engine_material.map(|material| material.name),
        budget: result.budget,
        archive,
    }
}

/// Why the engine wouldn't read the built material, if it wouldn't.
fn problems(result: &ExportResult) -> Vec<String> {
    if !result.problems.is_empty() {
        return result.problems.iter().map(|problem| problem.message.clone()).collect();
    }
    let read = result.engine_material.as_ref().map(|material| engine_reads_materials(std::slice::from_ref(material)));
    match read {
        Some(Err(message)) => vec![format!("The engine refuses the material: {message}")],
        _ => Vec::new(),
    }
}

fn add_to_instance(path: &Path, material: &EngineMaterial) -> Result<String, String> {
    add_material_to_form_instance_file(path, material)?;
    let file = path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned());
    Ok(format!("Added {0} to {file}: use it there with material(geometry, \"{0}\").", material.name))
}

fn encoding_title(encoding: ImageEncoding) -> &'static str {
    match encoding {
        ImageEncoding::Auto => "Auto: PNG, WebP where a map won't fit",
        ImageEncoding::Png => "PNG (lossless)",
        ImageEncoding::Webp => "WebP (smaller, lossless)",
    }
}

fn normals_title(normals: NormalFormat) -> &'static str {
    match normals {
        NormalFormat::OpenGl => "OpenGL (engine, glTF, Blender, Unity)",
        NormalFormat::DirectX => "DirectX (Unreal)",
    }
}

/// The engine material's maps against the engine's per-map and total limits.
fn budget(ui: &mut PageUi<'_>, summary: &ExportSummary) {
    let Some(material) = &summary.material else { return };
    ui.class("caption material-subhead").text(format!("Engine material \"{material}\""));
    if summary.budget.is_empty() {
        ui.class("hint").text("No maps needed: every channel is a plain value.");
        return;
    }
    ui.class("material-budget").id("export-budget").element("div", |ui| {
        for line in &summary.budget {
            let name = format!("{} ({})", line.slot.id(), line.mime.trim_start_matches("image/"));
            budget_row(ui, &name, line.bytes, engine_limits::TEXTURE_BYTES);
        }
        let total = summary.budget.iter().map(|line| line.bytes).sum();
        budget_row(ui, "Total", total, engine_limits::TOTAL_TEXTURE_BYTES);
    });
}

fn budget_row(ui: &mut PageUi<'_>, name: &str, bytes: usize, limit: usize) {
    ui.scope(name, |ui| {
        ui.text(name);
        ui.class(if bytes > limit { "code over" } else { "code" });
        ui.text(format!("{} / {}", format_bytes(bytes), format_bytes(limit)));
    });
}
