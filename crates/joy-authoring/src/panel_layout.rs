// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Resizable editor panes: a left panel, a center (usually the preview), and a right panel, built side by side in an
//! authoring page, so the same layout works in a standalone window and inside a Joy Editor tab.
//!
//! Widths are preferences, never document data: the page limits them to the space it has without rewriting the saved
//! preference, they persist as JSON through [`Storage`] under the tool's key, and a storage failure only means the layout
//! is not remembered. Dividers resize by dragging, by arrow keys once focused (20 points per press), and reset to their
//! default width on a double click. Panels can be collapsed (never all at once), and layouts that allow it can maximize
//! their center pane. Maximizing never hides a tool's header or the host's chrome.

use joy_core::math::Rect;
use serde::{
    Deserialize,
    Serialize,
};

use crate::page::{
    self,
    Action,
    EditorPage,
    PageFields,
    PageUi,
    Shortcut,
    Tone,
};
use joy_storage::Storage;

/// Width change per arrow-key press on a focused divider.
pub const DIVIDER_KEY_STEP: f32 = 20.0;

/// The right panel never takes more than this share of the page's width.
const RIGHT_FRACTION: f32 = 0.45;

/// Width limits for one side panel, in logical points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaneLimits {
    /// Width before any preference is saved, and after a double-click reset.
    pub default_width: f32,
    /// Narrowest width.
    pub minimum: f32,
    /// Widest preference.
    pub maximum: f32,
}

/// What maximizing does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MaximizeMode {
    /// Show only the center pane.
    #[default]
    Viewport,
    /// The layout does not maximize: the visibility controls offer no Maximize, and panels are hidden one at a time.
    None,
}

/// One of the three panes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PaneSide {
    /// The left panel (scripts, outliner).
    Left,
    /// The center pane (preview, viewport).
    Center,
    /// The right panel (inspector, parameters).
    Right,
}

impl PaneSide {
    fn index(self) -> usize {
        match self {
            Self::Left => 0,
            Self::Center => 1,
            Self::Right => 2,
        }
    }
}

/// Layout configuration.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelLayoutOptions {
    /// Storage key for the persisted preferences, such as `joy-editor-panels-particles-v2`.
    pub storage_key: String,
    /// Left panel limits (default: 280 wide, 160 to 600).
    pub left: PaneLimits,
    /// Right panel limits (default: 260 wide, 220 to 480).
    pub right: PaneLimits,
    /// The left panel never takes more than this fraction of the layout width (default 0.36).
    pub left_fraction: f32,
    /// Whether the center can be hidden; off by default.
    pub center_collapsible: bool,
    /// Labels for the visibility toggles: left, center, right.
    pub labels: [&'static str; 3],
    /// What maximizing does.
    pub maximize_mode: MaximizeMode,
}

impl Default for PanelLayoutOptions {
    fn default() -> Self {
        Self {
            storage_key: "joy-editor-panels-v2".to_owned(),
            left: PaneLimits {
                default_width: 280.0,
                minimum: 160.0,
                maximum: 600.0,
            },
            right: PaneLimits {
                default_width: 260.0,
                minimum: 220.0,
                maximum: 480.0,
            },
            left_fraction: 0.36,
            center_collapsible: false,
            labels: ["Script", "Preview", "Inspector"],
            maximize_mode: MaximizeMode::Viewport,
        }
    }
}

/// Persisted preferences: camelCase JSON, kept stable so saved layouts keep loading.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedLayout {
    left: Option<f32>,
    right: Option<f32>,
    #[serde(default)]
    left_collapsed: bool,
    #[serde(default)]
    center_collapsed: bool,
    #[serde(default)]
    right_collapsed: bool,
}

/// Three resizable panes with persisted widths.
#[derive(Clone, Debug)]
pub struct PanelLayout {
    options: PanelLayoutOptions,
    storage: Option<Storage>,
    left_width: f32,
    right_width: f32,
    collapsed: [bool; 3],
    maximized: bool,
    /// Where the page last drew the panes, in logical points.
    page_area: Option<Rect>,
}

impl PanelLayout {
    /// A layout with saved preferences from `storage` when present and readable; unreadable preferences are ignored.
    pub fn new(options: PanelLayoutOptions, storage: Option<Storage>) -> Self {
        let mut layout = Self {
            left_width: options.left.default_width,
            right_width: options.right.default_width,
            options,
            storage,
            collapsed: [false; 3],
            maximized: false,
            page_area: None,
        };
        let saved = layout
            .storage
            .as_ref()
            .and_then(|storage| storage.load(&layout.options.storage_key).ok().flatten())
            .and_then(|text| serde_json::from_str::<SavedLayout>(&text).ok());
        if let Some(saved) = saved {
            if let (Some(left), Some(right)) =
                (saved.left.filter(|v| v.is_finite()), saved.right.filter(|v| v.is_finite()))
            {
                layout.left_width = left.clamp(layout.options.left.minimum, layout.options.left.maximum);
                layout.right_width = right.clamp(layout.options.right.minimum, layout.options.right.maximum);
            }
            layout.collapsed = [
                saved.left_collapsed,
                layout.options.center_collapsible && saved.center_collapsed,
                saved.right_collapsed,
            ];
            if layout.collapsed.iter().all(|collapsed| *collapsed) {
                layout.collapsed[1] = false;
            }
        }
        layout
    }

    /// The preferred widths (left, right), before clamping to the available space.
    pub fn widths(&self) -> (f32, f32) {
        (self.left_width, self.right_width)
    }

    /// Set both preferred widths (presets) and persist them.
    pub fn set_widths(&mut self, left: f32, right: f32) {
        self.left_width = left.clamp(self.options.left.minimum, self.options.left.maximum);
        self.right_width = right.clamp(self.options.right.minimum, self.options.right.maximum);
        self.persist();
    }

    /// Whether `side` is hidden.
    pub fn is_collapsed(&self, side: PaneSide) -> bool {
        self.collapsed[side.index()]
    }

    /// Show or hide `side`. The last visible pane cannot be hidden, and the center only when collapsible. Returns
    /// whether the state changed.
    pub fn set_collapsed(&mut self, side: PaneSide, collapsed: bool) -> bool {
        if side == PaneSide::Center && !self.options.center_collapsible && collapsed {
            return false;
        }
        let visible = self.collapsed.iter().filter(|collapsed| !**collapsed).count();
        if collapsed && !self.collapsed[side.index()] && visible == 1 {
            return false;
        }
        if self.collapsed[side.index()] == collapsed {
            return false;
        }
        self.collapsed[side.index()] = collapsed;
        self.persist();
        true
    }

    /// Toggle `side`'s visibility.
    pub fn toggle(&mut self, side: PaneSide) -> bool {
        self.set_collapsed(side, !self.is_collapsed(side))
    }

    /// Whether the layout is maximized.
    pub fn maximized(&self) -> bool {
        self.maximized
    }

    /// What maximizing does for this layout.
    pub fn maximize_mode(&self) -> MaximizeMode {
        self.options.maximize_mode
    }

    /// Maximize or restore (presentation only; widths and collapsed panes are kept). Layouts with
    /// [`MaximizeMode::None`] stay restored.
    pub fn set_maximized(&mut self, maximized: bool) {
        self.maximized = maximized && (self.options.maximize_mode != MaximizeMode::None);
    }

    /// Build the three panes side by side in the page, with a divider beside each side panel. The closures build the left,
    /// center, and right panes; those of hidden panes do not run. `state` is handed to whichever one is building.
    pub fn build<State: ?Sized>(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        state: &mut State,
        left: impl FnOnce(&mut PageUi<'_>, &mut PageFields, &mut State),
        center: impl FnOnce(&mut PageUi<'_>, &mut PageFields, &mut State),
        right: impl FnOnce(&mut PageUi<'_>, &mut PageFields, &mut State),
    ) {
        let hidden = self.hidden();
        let (row, ()) = page::element(ui, "div", "panes", "panes", |ui| {
            if !hidden[0] {
                let style = self.pane_style(PaneSide::Left);
                ui.style(&style);
                page::element(ui, "section", "panel pane-left", "pane-left", |ui| left(ui, fields, state));
                self.page_divider(ui, fields, PaneSide::Left);
            }
            if !hidden[1] {
                page::element(ui, "section", "pane-center", "pane-center", |ui| center(ui, fields, state));
            }
            if !hidden[2] {
                self.page_divider(ui, fields, PaneSide::Right);
                let style = self.pane_style(PaneSide::Right);
                ui.style(&style);
                page::element(ui, "section", "panel pane-right", "pane-right", |ui| right(ui, fields, state));
            }
        });
        let node = row.node();
        self.page_area = page::drawn_rect(ui, node);
    }

    /// Escape restores a maximized layout, unless something on the page had a use for it, as a field being typed in does.
    pub fn restore_on_escape(&mut self, page: &mut EditorPage) {
        if self.maximized && !page.is_typing() && page.take_shortcut(Shortcut::new("Escape")) {
            self.maximized = false;
        }
    }

    /// Which panes do not show.
    fn hidden(&self) -> [bool; 3] {
        if self.maximized && self.options.maximize_mode == MaximizeMode::Viewport {
            [true, false, true]
        } else {
            self.collapsed
        }
    }

    /// A side panel's width: its preference, limited by the space the page has, and filling it without a center pane.
    fn pane_style(&self, side: PaneSide) -> String {
        if self.hidden()[1] && (side == PaneSide::Left || self.hidden()[0]) {
            return "flex: 1".to_owned();
        }
        let (width, limits) = match side {
            PaneSide::Left => (self.left_width, self.options.left),
            _ => (self.right_width, self.options.right),
        };
        let share = if side == PaneSide::Left { self.options.left_fraction } else { RIGHT_FRACTION };
        format!("flex: 0 1 {width}px; min-width: {}px; max-width: {}%", limits.minimum, share * 100.0)
    }

    /// The divider beside `side`'s panel, called `divider-left` or `divider-right`.
    fn page_divider(&mut self, ui: &mut PageUi<'_>, fields: &mut PageFields, side: PaneSide) {
        let name = if side == PaneSide::Left { "divider-left" } else { "divider-right" };
        let moved = page::Divider::between_columns(ui, fields, name);
        let Some(area) = self.page_area else {
            return;
        };
        let (width, limits) = match side {
            PaneSide::Left => (&mut self.left_width, self.options.left),
            _ => (&mut self.right_width, self.options.right),
        };
        let direction = if side == PaneSide::Left { 1.0 } else { -1.0 };
        let mut next = *width + (direction * moved.steps * DIVIDER_KEY_STEP);
        if moved.reset {
            next = limits.default_width;
        } else if let Some(x) = moved.position {
            next = if side == PaneSide::Left { x - area.min.x } else { area.max.x - x };
        }
        let next = next.clamp(limits.minimum, limits.maximum);
        if next != *width {
            *width = next;
            self.persist();
        }
    }

    /// Build a toggle for each panel that can be hidden (`panel:<label>`), and follow the author's choice.
    pub fn build_visibility(&mut self, ui: &mut PageUi<'_>) {
        if let Some(side) = self.build_toggles(ui) {
            self.toggle(side);
        }
    }

    /// The same toggles for building inside one of the panels, while the layout is busy with them: returns the panel to
    /// [`toggle`](Self::toggle) afterward. The last panel showing cannot be hidden.
    pub fn build_toggles(&self, ui: &mut PageUi<'_>) -> Option<PaneSide> {
        let mut chosen = None;
        for side in [PaneSide::Left, PaneSide::Center, PaneSide::Right] {
            if (side == PaneSide::Center) && !self.options.center_collapsible {
                continue;
            }
            let label = self.options.labels[side.index()];
            let shown = !self.is_collapsed(side);
            let is_last = shown && (self.collapsed.iter().filter(|collapsed| !**collapsed).count() == 1);
            let tip = format!("{} {} panel", if shown { "Hide" } else { "Show" }, label.to_lowercase());
            let name = format!("panel:{label}");
            let toggle = Action::new(&name, label).tone(Tone::Quiet).pressed(shown).enabled(!is_last).tip(&tip);
            if toggle.clicked(ui) {
                chosen = Some(side);
            }
        }
        chosen
    }

    /// Save preferences; failures are ignored because layout preferences must never interrupt authoring.
    fn persist(&self) {
        let Some(storage) = &self.storage else {
            return;
        };
        let saved = SavedLayout {
            left: Some(self.left_width),
            right: Some(self.right_width),
            left_collapsed: self.collapsed[0],
            center_collapsed: self.collapsed[1],
            right_collapsed: self.collapsed[2],
        };
        if let Ok(text) = serde_json::to_string(&saved)
            && let Err(error) = storage.save(&self.options.storage_key, &text)
        {
            log::warn!("Panel layout preferences were not saved: {error}");
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "panel_layout.test.rs"]
mod tests;
