// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Timing and resource breakdowns formatted once per STATS refresh. The panel can keep the same rows while held,
//! even when a section first opens after the sample was taken.

use joy_page_controls::{
    PageUi,
    collapsible,
};
use joy_renderer::{
    FrameProfile,
    RendererDiagnostics,
};

#[derive(Debug)]
pub(crate) struct Row {
    label: String,
    value: String,
    highlight: bool,
}

pub(crate) fn row(label: impl Into<String>, value: impl Into<String>) -> Row {
    Row {
        label: label.into(),
        value: value.into(),
        highlight: false,
    }
}

/// Labels with their values beside them.
pub(crate) fn rows(ui: &mut PageUi<'_>, name: &str, rows: &[Row]) {
    if rows.is_empty() {
        return;
    }
    ui.class("dev-rows").id(name).element("div", |ui| {
        for (index, row) in rows.iter().enumerate() {
            let class = if row.highlight { "dev-row-label peak" } else { "dev-row-label" };
            ui.class(class).id(("label", index)).text(&row.label);
            ui.class("dev-row-value").id(("value", index)).text(&row.value);
        }
    });
}

#[derive(Debug)]
pub(crate) struct Timing {
    displayed: Vec<Row>,
    profile: String,
    phases: Vec<Row>,
    preparation: Vec<Row>,
}

impl Timing {
    pub fn sample(profile: &FrameProfile, intervals: &[(&str, f64)]) -> Self {
        let phases = profile
            .phases
            .iter()
            .map(|timing| {
                let gpu = timing.gpu_milliseconds.map_or_else(|| "—".to_owned(), |ms| format!("{ms:.3}"));
                row(timing.phase.label(), format!("{:.3} CPU · {gpu} GPU ms", timing.cpu_milliseconds))
            })
            .collect();
        Self {
            displayed: durations(intervals),
            profile: format!("Profile #{} · GPU results can arrive several frames later.", profile.frame),
            phases,
            preparation: durations(&profile.preparation),
        }
    }

    pub fn show(&self, ui: &mut PageUi<'_>) {
        if !self.displayed.is_empty() {
            collapsible(ui, "stats-displayed", "CPU · last displayed frame", false, |ui| {
                ui.class("hint").text("Elapsed time including waits. Render includes the renderer recording below.");
                rows(ui, "displayed", &self.displayed);
            });
        }
        collapsible(ui, "stats-phases", "Renderer phases", false, |ui| {
            ui.class("hint").text(&self.profile);
            rows(ui, "phases", &self.phases);
        });
        collapsible(ui, "stats-preparation", "CPU · renderer preparation", false, |ui| {
            ui.class("hint").text("Included in Prepare. Percentages are shares of preparation time.");
            rows(ui, "preparation", &self.preparation);
        });
    }
}

fn durations(intervals: &[(&str, f64)]) -> Vec<Row> {
    if intervals.is_empty() {
        return Vec::new();
    }
    let total: f64 = intervals.iter().map(|(_, ms)| ms).sum();
    let peak = intervals.iter().map(|(_, ms)| *ms).fold(0.0, f64::max);
    let mut rows = Vec::with_capacity(intervals.len() + 1);
    for &(name, ms) in intervals {
        let share = ms * 100.0 / total.max(f64::EPSILON);
        let mut interval = row(name, format!("{ms:.3} ms · {share:.0}%"));
        interval.highlight = ms > 0.0 && ms == peak;
        rows.push(interval);
    }
    rows.push(row("Total", format!("{total:.3} ms")));
    rows
}

#[derive(Debug, Default)]
pub(crate) struct Resources {
    scene: Vec<Row>,
    batches: Vec<Row>,
    materials: Vec<Row>,
    draws: Vec<Row>,
    shadows: Vec<Row>,
    lights: Vec<Row>,
}

impl Resources {
    pub fn sample(stats: &RendererDiagnostics) -> Self {
        let batches = &stats.batches;
        let passes = stats.passes;
        let forward = batches.unlit + batches.fallback + batches.forward_only;
        let path = if stats.deferred { "Deferred" } else { "Forward" };
        let range = if stats.hdr { "HDR" } else { "SDR" };
        let mut scene = vec![row("Lighting", format!("{path} · {range}"))];
        scene.extend(counts(&[
            ("Visible", stats.visible),
            ("Culled", stats.culled),
            ("Draw calls", stats.draw_calls),
            ("Color triangles", stats.triangles),
            ("Lighting passes", passes.lighting),
        ]));
        let mut batch_rows = counts(&[
            ("Deferred opaque", batches.deferred),
            ("Forward opaque", forward),
            ("Unlit", batches.unlit),
            ("Material fallback", batches.fallback),
            ("Forward-only frame", batches.forward_only),
            ("Transparent", batches.transparent),
        ]);
        if stats.unavailable_materials != 0 {
            batch_rows.push(row("Skipped submeshes", stats.unavailable_materials.to_string()));
        }
        let mut materials = Vec::new();
        if forward == 0 {
            materials.push(row("No forward opaque batches.", ""));
        } else if batches.materials.is_empty() {
            materials.push(row("Collecting material details…", ""));
        } else {
            for material in &batches.materials {
                let name = if material.name.trim().is_empty() { "Unnamed" } else { &material.name };
                let batch = if material.batches == 1 { "batch" } else { "batches" };
                let instance = if material.instances == 1 { "instance" } else { "instances" };
                materials.push(row(format!("{name} #{}", material.id), &material.model));
                materials.push(row(
                    format!("{} {batch} · {} {instance}", material.batches, material.instances),
                    material.reason,
                ));
            }
        }
        let draws = counts(&[
            ("Shadow maps", passes.shadows),
            ("Depth pre-pass", passes.depth),
            ("G-buffer", passes.gbuffer),
            ("Lighting", passes.lighting),
            ("Forward opaque", passes.forward),
            ("Sky", passes.sky),
            ("Transparency", passes.transparent),
            ("Total", passes.total()),
        ]);
        let mut shadows = counts(&[
            ("Caster instances", stats.shadow_casters),
            ("Point lights", stats.shadow_point_lights),
            ("Views in use", stats.shadow_views),
            ("Rendered", stats.shadow_maps_rendered),
        ]);
        for (index, cascade) in stats.cascades.iter().enumerate() {
            let state = if cascade.rendered { "rendered" } else { "cached" };
            shadows.push(row(format!("Cascade {}", index + 1), format!("{} casters · {state}", cascade.casters)));
        }
        let lights = counts(&[
            ("Point lights", stats.point_lights),
            ("Omitted", stats.point_lights_omitted),
            ("Cluster references", stats.cluster_light_references),
            ("Dropped", stats.cluster_references_dropped),
            ("Particles", stats.particles),
            ("Particle batches culled", stats.particle_batches_culled),
        ]);
        Self {
            scene,
            batches: batch_rows,
            materials,
            draws,
            shadows,
            lights,
        }
    }

    pub fn show(&self, ui: &mut PageUi<'_>) {
        rows(ui, "scene", &self.scene);
        ui.class("dev-group").text("Material batches");
        rows(ui, "batches", &self.batches);
        collapsible(ui, "stats-materials", "Forward materials", false, |ui| {
            ui.class("hint").text("Opaque only · grouped by asset ID");
            rows(ui, "materials", &self.materials);
        });
        collapsible(ui, "stats-draws", "Draw calls by pass", false, |ui| {
            rows(ui, "draws", &self.draws);
            ui.class("hint").text("Includes terrain draws. Excludes post-processing and UI.");
        });
        collapsible(ui, "stats-shadows", "Shadows", false, |ui| {
            rows(ui, "shadows", &self.shadows);
            ui.class("hint").text("Each map counts its own mesh submesh instances, including cached ones.");
        });
        collapsible(ui, "stats-lights", "Lights and particles", false, |ui| rows(ui, "lights", &self.lights));
    }
}

fn counts(values: &[(&str, usize)]) -> Vec<Row> {
    values.iter().map(|&(label, value)| row(label, value.to_string())).collect()
}
