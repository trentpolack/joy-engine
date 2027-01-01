// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The Script Reference dialog: the particle language, its inputs, and its limits.

use joy_engine::development::page::{
    self,
    PageUi,
};

/// Build the dialog, called `script-reference`, while `open`.
pub fn script_reference(ui: &mut PageUi<'_>, open: &mut bool) {
    page::dialog(ui, "script-reference", "Script Reference", open, |ui| {
        ui.class("joyfx-kicker").text("BOUNDED PARTICLE LANGUAGE");
        ui.class("joyfx-reference").id("reference").element("div", |ui| {
            paragraph(ui, "Particles use XYZ world space, with Y up in the perspective preview. Size is in world units; rotation and spin roll the camera-facing sprite. JOYFX EDITOR uses its own deterministic language, not JavaScript.");

            heading(ui, "Particle Values");
            paragraph(ui, "Writable containers: position, velocity, and acceleration are vectors with .x, .y, .z components. color has .r, .g, .b, .a components.");
            ui.class("joyfx-sample").id("sample").element("div", |ui| {
                for line in [
                    "velocity = vector(0, 80, 0);",
                    "color = rgba(1, 0.4, 0.1, 1);",
                    "position = origin + vector(0, 10, 0);",
                    "velocity += acceleration * dt;",
                ] {
                    ui.text(line);
                }
            });
            paragraph(ui, "Component writes such as color.a = 1 - t; remain available.");
            paragraph(ui, "Writable scalars: drag, size, rotation, spin, lifetime, lightIntensity, lightRange, and u0–u3.");
            paragraph(ui, "u0–u3 are four custom numeric storage slots per particle. They start at zero and persist from spawn through updates; use them to remember an initial size, random phase, or other authored state. Local let values last only for that script invocation.");
            paragraph(ui, "Read only: origin is the root or parent spawn position; parentVelocity is the parent's velocity at child birth (zero for roots). Both are vectors. Other inputs are dt, age, t, index, time, pi, tau, and named properties.");
            paragraph(ui, "Vector and color properties use the same component accessors, for example wind.x or tint.a, and can be copied whole: color = tint; Color properties are linear RGBA: RGB may exceed one for HDR brightness, like scripted particle RGB, and alpha stays in 0–1. Alpha is opacity. Optional lights inherit particle RGB and alpha.");
            paragraph(ui, "Existing version-1 scalar spellings such as vx, alpha, originX, parentVx, and vector-property X/Y/Z suffixes remain readable for saved assets.");

            heading(ui, "Expressions");
            paragraph(ui, "Use let, assignments, += -= *= /=, and if (...) { ... } else { ... }. Operators: + - * / % ^ < > <= >= == != && || !.");
            paragraph(ui, "Functions: sin, cos, tan, abs, sqrt, floor, ceil, round, exp, log, min, max, pow, atan2, clamp, mix, smoothstep, noise, rand, vector, and rgba.");
            paragraph(ui, "Vectors/colors support same-type addition and subtraction, scalar multiplication and division, and mix(a, b, t). Assignments copy values. Conditions, comparisons, and other math functions use scalars.");

            heading(ui, "Children and Limits");
            paragraph(ui, "Root emitters run their timeline. Trail and death links spawn particles directly from a child template, inherit parent velocity inputs, and stop after four child generations. Assets allow up to 4,096 live particles, 128 bursts per emitter, 30 seconds per timeline/lifetime, and bounded spawn work. Loops, arbitrary objects, strings, dynamic indexing, and browser or host calls are unavailable.");
        });
    });
}

fn heading(ui: &mut PageUi<'_>, text: &str) {
    ui.id(text).element("h3", |ui| ui.text(text));
}

fn paragraph(ui: &mut PageUi<'_>, text: &str) {
    ui.id(text).element("p", |ui| ui.text(text));
}
