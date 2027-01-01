// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The workbench's panes and inspector tabs (UI module). The authoring kit's `PanelLayout` places Script, Preview,
//! and Inspector with persisted widths, and the View menu hides or restores each panel (keeping at least one). Nothing
//! hides the header or project bar. Preferences never alter a study.

use joy_engine::development::page::{
    self,
    Action,
    PageFields,
    PageUi,
    Tone,
};
use joy_engine::development::{
    MaximizeMode,
    PaneLimits,
    PaneSide,
    PanelLayout,
    PanelLayoutOptions,
};
use joy_engine::game_ui::{
    PageEventKind,
    PageKey,
};
use joy_engine::runtime::Storage;

/// Storage key of the pane widths and visibility; stable so saved layouts keep loading.
pub const PANEL_STORAGE_KEY: &str = "joy-editor-panels-form-v2";

/// The panels from left to right, as the View menu names them.
const PANEL_LABELS: [&str; 3] = ["Script", "Preview", "Inspector"];

/// The workbench layout: Script (320 points by default), Preview, and Inspector (260), matching the browser tool.
/// Existing saved widths still take precedence.
pub fn create_panel_layout(storage: Option<Storage>) -> PanelLayout {
    PanelLayout::new(
        PanelLayoutOptions {
            storage_key: PANEL_STORAGE_KEY.to_owned(),
            left: PaneLimits {
                default_width: 320.0,
                minimum: 160.0,
                maximum: 600.0,
            },
            right: PaneLimits {
                default_width: 260.0,
                minimum: 220.0,
                maximum: 480.0,
            },
            center_collapsible: true,
            labels: PANEL_LABELS,
            maximize_mode: MaximizeMode::None,
            ..PanelLayoutOptions::default()
        },
        storage,
    )
}

/// Inspector sections.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InspectorTab {
    /// Script parameters.
    #[default]
    Parameters,
    /// Named override sets.
    Variants,
    /// The document material palette.
    Materials,
    /// Preview-only lighting.
    Lighting,
}

impl InspectorTab {
    /// Every tab in order.
    pub const ALL: [Self; 4] = [Self::Parameters, Self::Variants, Self::Materials, Self::Lighting];

    /// The tab label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Parameters => "Parameters",
            Self::Variants => "Variants",
            Self::Materials => "Materials",
            Self::Lighting => "Lighting",
        }
    }

    /// The name of the tab's button on the page.
    pub fn control_name(self) -> String {
        format!("tab-{}", self.label().to_lowercase())
    }
}

/// The inspector's tab strip; Left, Right, Home, and End move between tabs while one has the keyboard.
pub fn inspector_tabs(ui: &mut PageUi<'_>, fields: &mut PageFields, tab: &mut InspectorTab) {
    let count = InspectorTab::ALL.len();
    let (strip, ()) = page::element(ui, "nav", "form-tabs bar", "inspector-tabs", |ui| {
        for candidate in InspectorTab::ALL {
            let selected = *tab == candidate;
            let response = Action::new(&candidate.control_name(), candidate.label()).pressed(selected).show(ui);
            page::set_attribute(ui, response.node(), "role", Some("tab"));
            page::set_attribute(ui, response.node(), "aria-selected", Some(if selected { "true" } else { "false" }));
            if response.clicked() {
                *tab = candidate;
            }
        }
    });
    page::set_attribute(ui, strip.node(), "role", Some("tablist"));
    // The strip moves through its own tabs, so the arrow keys do not wander off to the nearest control.
    page::set_attribute(ui, strip.node(), "navkeys", Some("app"));

    for event in fields.events_on(ui, strip.node()) {
        let PageEventKind::Key {
            key,
            ..
        } = event.kind
        else {
            continue;
        };
        let index = InspectorTab::ALL.iter().position(|item| *item == *tab).unwrap_or(0);
        let next = match key {
            PageKey::Right => (index + 1) % count,
            PageKey::Left => ((index + count) - 1) % count,
            PageKey::Home => 0,
            PageKey::End => count - 1,
            _ => continue,
        };
        *tab = InspectorTab::ALL[next];
        fields.request_focus(&tab.control_name());
    }
}

/// The View menu: one toggle per panel (at least one stays visible).
pub fn view_menu(ui: &mut PageUi<'_>, fields: &mut PageFields, layout: &mut PanelLayout) {
    page::popover(ui, fields, Action::new("view", "VIEW"), |ui, _| {
        let sides = [PaneSide::Left, PaneSide::Center, PaneSide::Right];
        let visible = sides.iter().filter(|side| !layout.is_collapsed(**side)).count();
        for (side, label) in sides.into_iter().zip(PANEL_LABELS) {
            let shown = !layout.is_collapsed(side);
            let tip = format!("{} {} panel", if shown { "Hide" } else { "Show" }, label.to_lowercase());
            ui.class("form-view-toggle");
            let clicked = Action::new(&format!("panel:{label}"), label)
                .tone(Tone::Quiet)
                .pressed(shown)
                .enabled(!shown || visible > 1)
                .tip(&tip)
                .clicked(ui);
            if clicked {
                layout.toggle(side);
            }
        }
    });
}
