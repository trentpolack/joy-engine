// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Small additions to the authoring kit's page controls that the FORM EDITOR panels share (UI module).

use joy_engine::development::page::{
    self,
    PageFields,
    PageUi,
};
use joy_engine::game_ui::PageEventKind;
use joy_engine::math::Vec2;

/// Keep the text field called `name` from taking more than `characters`.
pub fn limit_length(ui: &mut PageUi<'_>, name: &str, characters: usize) {
    if let Some(node) = ui.document().element_by_id(name) {
        page::set_attribute(ui, node, "maxlength", Some(&characters.to_string()));
    }
}

/// Turn the control called `name` on or off, for controls without an enabled state of their own.
pub fn set_enabled(ui: &mut PageUi<'_>, name: &str, enabled: bool) {
    if let Some(node) = ui.document().element_by_id(name) {
        page::set_attribute(ui, node, "disabled", (!enabled).then_some(""));
    }
}

/// A drop-down with a tooltip that can be turned off; otherwise [`page::choice`].
pub fn choice_with_tip<'o>(
    ui: &mut PageUi<'_>,
    name: &str,
    current: &str,
    options: &'o [(String, String)],
    enabled: bool,
    tip: Option<&str>,
) -> Option<&'o str> {
    let (wrapper, chosen) = ui.class("form-choice").id(("choice", name)).element("div", |ui| {
        page::choice(ui, name, current, options.iter().map(|(value, label)| (value.as_str(), label.as_str())))
    });
    set_enabled(ui, name, enabled);
    if let Some(tip) = tip {
        ui.tooltip(&wrapper, tip);
    }
    chosen.filter(|_| enabled)
}

/// One setting or material property under its title, separated from the next like a parameter.
pub fn setting(ui: &mut PageUi<'_>, title: &str, build: impl FnOnce(&mut PageUi<'_>)) {
    ui.class("form-setting").id(title).element("section", |ui| {
        ui.class("form-parameter-title").text(title);
        build(ui);
    });
}

/// Explanatory text in the muted color.
pub fn guidance(ui: &mut PageUi<'_>, text: &str) {
    ui.class("form-guidance").element("p", |ui| ui.text(text));
}

/// Whether the author pressed the backdrop around the dialog called `name`, which closes it like Cancel does.
pub fn pressed_backdrop(ui: &mut PageUi<'_>, fields: &PageFields, name: &str) -> bool {
    let Some(node) = ui.document().element_by_id(name) else {
        return false;
    };
    let Some(rect) = page::drawn_rect(ui, node) else {
        return false;
    };
    fields.events_on(ui, node).iter().any(|event| match event.kind {
        PageEventKind::Press {
            x,
            y,
        } => !rect.contains(Vec2::new(x, y)),
        _ => false,
    })
}

/// `text` as page markup: what HTML would read as tags or entities is escaped.
pub fn escape_markup(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
