// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Breakdowns for the development dock. Stable headings keep scroll position and open state as the counts change.

use crate::dock;
use egui::{
    RichText,
    Ui,
};
use joy_renderer::{
    FrameProfile,
    RendererDiagnostics,
};

pub(crate) fn timing(ui: &mut Ui, profile: &FrameProfile, intervals: &[(&str, f64)]) {
    if !intervals.is_empty() {
        ui.collapsing("CPU · last displayed frame", |ui| {
            dock::note(ui, "Elapsed time including waits. Render includes the renderer recording below.");
            durations(ui, intervals);
        });
    }
    ui.collapsing("Renderer phases", |ui| {
        dock::note(ui, &format!("Profile #{} · GPU results can arrive several frames later.", profile.frame));
        egui::Grid::new("phase-times").spacing([10.0, 3.0]).show(ui, |ui| {
            ui.label("Phase");
            ui.label("CPU ms");
            ui.label("GPU ms");
            ui.end_row();
            for timing in &profile.phases {
                ui.label(RichText::new(timing.phase.label()).color(dock::MUTED));
                ui.monospace(format!("{:.3}", timing.cpu_milliseconds));
                ui.monospace(timing.gpu_milliseconds.map_or_else(|| "—".to_owned(), |ms| format!("{ms:.3}")));
                ui.end_row();
            }
        });
    });
    ui.collapsing("CPU · renderer preparation", |ui| {
        dock::note(ui, "Included in Prepare. Percentages are shares of preparation time.");
        durations(ui, &profile.preparation);
    });
}

fn durations(ui: &mut Ui, intervals: &[(&str, f64)]) {
    let total: f64 = intervals.iter().map(|(_, ms)| ms).sum();
    let peak = intervals.iter().map(|(_, ms)| *ms).fold(0.0, f64::max);
    egui::Grid::new("cpu-intervals").spacing([8.0, 2.0]).show(ui, |ui| {
        ui.label("Work");
        ui.label("ms");
        ui.label("Share");
        ui.end_row();
        for &(name, ms) in intervals {
            let color = if ms > 0.0 && ms == peak { dock::ACCENT } else { dock::MUTED };
            ui.label(RichText::new(name).color(color));
            ui.monospace(format!("{ms:.3}"));
            ui.monospace(format!("{:3.0}%", ms * 100.0 / total.max(f64::EPSILON)));
            ui.end_row();
        }
    });
    ui.label(format!("Total {total:.3} ms"));
}

pub(crate) fn resources(ui: &mut Ui, stats: &RendererDiagnostics) {
    let batches = &stats.batches;
    let passes = stats.passes;
    let forward = batches.unlit + batches.fallback + batches.forward_only;
    let path = if stats.deferred { "Deferred" } else { "Forward" };
    let range = if stats.hdr { "HDR" } else { "SDR" };
    ui.label(RichText::new(format!("{path} · {range}")).color(dock::ACCENT));
    counts(
        ui,
        "scene",
        &[
            ("Visible", stats.visible),
            ("Culled", stats.culled),
            ("Draw calls", stats.draw_calls),
            ("Color triangles", stats.triangles),
            ("Lighting passes", passes.lighting),
        ],
    );
    ui.separator();
    ui.label("Material batches");
    counts(
        ui,
        "batches",
        &[
            ("Deferred opaque", batches.deferred),
            ("Forward opaque", forward),
            ("   Unlit", batches.unlit),
            ("   Material fallback", batches.fallback),
            ("   Forward-only frame", batches.forward_only),
            ("Transparent", batches.transparent),
        ],
    );
    if stats.unavailable_materials != 0 {
        ui.label(format!("Skipped submeshes · {}", stats.unavailable_materials));
    }
    ui.collapsing("Forward materials", |ui| {
        if forward == 0 {
            dock::note(ui, "No forward opaque batches.");
        } else if batches.materials.is_empty() {
            dock::note(ui, "Collecting material details…");
        } else {
            dock::note(ui, "Opaque only · grouped by asset ID");
            for material in &batches.materials {
                let name = if material.name.trim().is_empty() { "Unnamed" } else { &material.name };
                ui.separator();
                ui.label(RichText::new(format!("{name}  #{}", material.id)).color(dock::ACCENT));
                let batch = if material.batches == 1 { "batch" } else { "batches" };
                let instance = if material.instances == 1 { "instance" } else { "instances" };
                ui.label(format!(
                    "{} · {} {batch} · {} {instance}",
                    material.model, material.batches, material.instances
                ));
                dock::note(ui, material.reason);
            }
        }
    });
    ui.collapsing("Draw calls by pass", |ui| {
        counts(
            ui,
            "draws",
            &[
                ("Shadow maps", passes.shadows),
                ("Depth pre-pass", passes.depth),
                ("G-buffer", passes.gbuffer),
                ("Lighting", passes.lighting),
                ("Forward opaque", passes.forward),
                ("Sky", passes.sky),
                ("Transparency", passes.transparent),
                ("Total", passes.total()),
            ],
        );
        dock::note(ui, "Includes terrain draws. Excludes post-processing and UI.");
    });
    ui.collapsing("Shadows", |ui| {
        counts(
            ui,
            "shadows",
            &[
                ("Caster instances", stats.shadow_casters),
                ("Point lights", stats.shadow_point_lights),
                ("Views in use", stats.shadow_views),
                ("Rendered", stats.shadow_maps_rendered),
            ],
        );
        for (index, cascade) in stats.cascades.iter().enumerate() {
            let state = if cascade.rendered { "rendered" } else { "cached" };
            ui.label(format!("Cascade {} · {} casters · {state}", index + 1, cascade.casters));
        }
        dock::note(ui, "Each map counts its own mesh submesh instances, including cached ones.");
    });
    ui.collapsing("Lights and particles", |ui| {
        counts(
            ui,
            "lights",
            &[
                ("Point lights", stats.point_lights),
                ("Omitted", stats.point_lights_omitted),
                ("Cluster references", stats.cluster_light_references),
                ("Dropped", stats.cluster_references_dropped),
                ("Particles", stats.particles),
                ("Particle batches culled", stats.particle_batches_culled),
            ],
        );
    });
}

fn counts(ui: &mut Ui, id: &str, values: &[(&str, usize)]) {
    egui::Grid::new(id).min_col_width(ui.available_width() * 0.40).spacing([10.0, 2.0]).show(ui, |ui| {
        for (label, value) in values {
            ui.label(RichText::new(*label).color(dock::MUTED));
            ui.monospace(value.to_string());
            ui.end_row();
        }
    });
}
