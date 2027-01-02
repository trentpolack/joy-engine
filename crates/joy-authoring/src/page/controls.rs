// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The authoring page's stateless controls: actions, checks, choices, menus, dialogs, headings, and status text. Each
//! builds plain elements with the editor style sheet's classes.

use joy_game_ui::{
    PageEventKind,
    PageKey,
    PageKeyEvent,
    PageNode,
    PageResponse,
    PageUi,
    Selected,
};

use joy_storage::Storage;

use super::fields::PageFields;
use crate::editor_shell::{
    StatusTone,
    THEME_STORAGE_KEY,
};

/// Elements of the default fonts cannot draw every glyph, so icons are inline SVG in the text color.
pub mod icons {
    /// Turn around: refresh, reset, or reroll.
    pub const REFRESH: &str =
        r#"<svg viewBox="0 0 16 16"><path d="M8 2.5A5.5 5.5 0 1 0 13.5 8"/><path d="M8 .5v4l3-2z"/></svg>"#;
    /// A funnel.
    pub const FILTER: &str = r#"<svg viewBox="0 0 16 16"><path d="M2 3h12L9.5 8.5v4l-3 1.5V8.5z"/></svg>"#;
    /// A bin.
    pub const TRASH: &str = r#"<svg viewBox="0 0 16 16"><path d="M2.5 4h11M6 4V2.5h4V4M4 4l.7 9.5h6.6L12 4M6.7 6.5v4.5M9.3 6.5v4.5"/></svg>"#;
    /// Three dots: more actions.
    pub const MORE: &str = r#"<svg viewBox="0 0 16 16"><path d="M3 8h.01M8 8h.01M13 8h.01" stroke-width="2.6" stroke-linecap="round"/></svg>"#;
    /// A cross.
    pub const CLOSE: &str = r#"<svg viewBox="0 0 16 16"><path d="M4 4l8 8M12 4l-8 8"/></svg>"#;
    /// Play.
    pub const PLAY: &str = r#"<svg viewBox="0 0 16 16" class="solid"><path d="M4 2.5v11l9-5.5z"/></svg>"#;
    /// Stop.
    pub const STOP: &str = r#"<svg viewBox="0 0 16 16" class="solid"><path d="M3.5 3.5h9v9h-9z"/></svg>"#;
    /// An open eye: shown.
    pub const SHOWN: &str = r#"<svg viewBox="0 0 16 16"><path d="M1.5 8S4 3.8 8 3.8 14.5 8 14.5 8 12 12.2 8 12.2 1.5 8 1.5 8z"/><circle cx="8" cy="8" r="1.9"/></svg>"#;
    /// A closed eye: hidden.
    pub const HIDDEN: &str = r#"<svg viewBox="0 0 16 16"><path d="M1.5 7.5S4 11 8 11s6.5-3.5 6.5-3.5M4 10l-1.2 1.8M8 11v2.2M12 10l1.2 1.8"/></svg>"#;
    /// A closed padlock.
    pub const LOCKED: &str =
        r#"<svg viewBox="0 0 16 16"><path d="M3.5 7.5h9v6h-9zM5.5 7.5V5a2.5 2.5 0 0 1 5 0v2.5"/></svg>"#;
    /// An open padlock.
    pub const UNLOCKED: &str =
        r#"<svg viewBox="0 0 16 16"><path d="M3.5 7.5h9v6h-9zM5.5 7.5V4.5a2.5 2.5 0 0 1 4.8-1"/></svg>"#;
    /// Up.
    pub const UP: &str = r#"<svg viewBox="0 0 16 16"><path d="M3.5 10L8 5.5l4.5 4.5"/></svg>"#;
    /// Down.
    pub const DOWN: &str = r#"<svg viewBox="0 0 16 16"><path d="M3.5 6L8 10.5 12.5 6"/></svg>"#;
}

/// Space between a popover and its button, in logical points.
const POPOVER_GAP: f32 = 4.0;

/// How an [`Action`] looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    /// A bordered button.
    #[default]
    Normal,
    /// The filled accent button: the one thing to do next.
    Primary,
    /// Outlined in the accent color.
    Accent,
    /// No border or fill until hovered.
    Quiet,
    /// Something that destroys work.
    Danger,
}

impl Tone {
    fn class(self) -> &'static str {
        match self {
            Self::Normal => "joy-button",
            Self::Primary => "joy-button primary",
            Self::Accent => "joy-button accent",
            Self::Quiet => "joy-button quiet",
            Self::Danger => "joy-button danger",
        }
    }
}

/// A button: its name, and how it looks and behaves. [`show`](Self::show) builds it.
#[derive(Clone, Copy, Debug)]
pub struct Action<'a> {
    name: &'a str,
    label: &'a str,
    tone: Tone,
    enabled: bool,
    pressed: Option<bool>,
    icon: Option<&'a str>,
    shortcut: Option<&'a str>,
    tip: Option<&'a str>,
}

impl<'a> Action<'a> {
    /// The action called `name`, showing `label` (empty for an icon alone; give those a [`tip`](Self::tip)).
    pub fn new(name: &'a str, label: &'a str) -> Self {
        Self {
            name,
            label,
            tone: Tone::Normal,
            enabled: true,
            pressed: None,
            icon: None,
            shortcut: None,
            tip: None,
        }
    }

    /// Use `tone`'s look.
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    /// Whether it can be pressed.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Show it as a two-state button that is on or off.
    pub fn pressed(mut self, pressed: bool) -> Self {
        self.pressed = Some(pressed);
        self
    }

    /// Put one of the [`icons`] before the label.
    pub fn icon(mut self, icon: &'a str) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Show the keys that do the same.
    pub fn shortcut(mut self, shortcut: &'a str) -> Self {
        self.shortcut = Some(shortcut);
        self
    }

    /// Explain it while the pointer rests on it.
    pub fn tip(mut self, tip: &'a str) -> Self {
        self.tip = Some(tip);
        self
    }

    /// Build the button. Classes given to `ui` before this call are kept.
    pub fn show(self, ui: &mut PageUi<'_>) -> PageResponse {
        ui.class(self.tone.class()).id(self.name);
        if self.icon.is_some() && self.label.is_empty() {
            ui.class("icon-only");
        }
        if self.pressed == Some(true) {
            ui.class("selected");
        }
        let (response, ()) = ui.element("button", |ui| {
            if let Some(icon) = self.icon {
                ui.class("icon").html(icon);
            }
            if !self.label.is_empty() {
                ui.text(self.label);
            }
            if let Some(shortcut) = self.shortcut {
                ui.class("kbd").text(shortcut);
            }
        });
        name_element(ui, &response, self.name);
        set_attribute(ui, response.node(), "disabled", (!self.enabled).then_some(""));
        set_attribute(ui, response.node(), "aria-pressed", self.pressed.map(|on| if on { "true" } else { "false" }));
        if self.label.is_empty() {
            set_attribute(ui, response.node(), "aria-label", self.tip);
        }
        if let Some(tip) = self.tip {
            ui.tooltip(&response, tip);
        }
        response
    }

    /// Build the button; returns whether it was pressed.
    pub fn clicked(self, ui: &mut PageUi<'_>) -> bool {
        self.show(ui).clicked()
    }
}

/// Give the element behind `response` the DOM id `name`.
pub fn name_element(ui: &mut PageUi<'_>, response: &PageResponse, name: &str) {
    set_attribute(ui, response.node(), "id", Some(name));
}

/// Set or remove an attribute, touching the page only when it changes.
pub fn set_attribute(ui: &mut PageUi<'_>, node: PageNode, attribute: &str, value: Option<&str>) {
    let document = ui.document();
    if document.attr(node, attribute) != value {
        document.set_attr(node, attribute, value);
    }
}

/// An element of `tag` with `classes` and the DOM id `name`, filled by `build`.
pub fn element<Output>(
    ui: &mut PageUi<'_>,
    tag: &str,
    classes: &str,
    name: &str,
    build: impl FnOnce(&mut PageUi<'_>) -> Output,
) -> (PageResponse, Output) {
    let result = ui.class(classes).id(name).element(tag, build);
    name_element(ui, &result.0, name);
    result
}

/// A muted capital caption such as `ASSETS`.
pub fn caption(ui: &mut PageUi<'_>, text: &str) {
    ui.class("caption").text(text);
}

/// Text a page looks up by `name`.
pub fn label(ui: &mut PageUi<'_>, classes: &str, name: &str, text: &str) -> PageResponse {
    let response = ui.class(classes).id(name).text(text);
    name_element(ui, &response, name);
    response
}

/// A message in the danger color.
pub fn error(ui: &mut PageUi<'_>, name: &str, text: &str) {
    label(ui, "error-text", name, text);
}

/// What an empty list says.
pub fn empty(ui: &mut PageUi<'_>, text: &str) {
    ui.class("empty-note").text(text);
}

/// A state such as `File: Saved`, with a dot in `tone`'s color.
pub fn status(ui: &mut PageUi<'_>, name: &str, text: &str, tone: StatusTone) -> PageResponse {
    let tone = match tone {
        StatusTone::Good => "status good",
        StatusTone::Pending => "status pending",
        StatusTone::Problem => "status problem",
        StatusTone::Quiet => "status",
    };
    label(ui, tone, name, text)
}

/// A panel's heading strip: an optional step number (`01`), the title, and the panel's actions at the right.
pub fn panel_heading<Output>(
    ui: &mut PageUi<'_>,
    number: Option<&str>,
    title: &str,
    actions: impl FnOnce(&mut PageUi<'_>) -> Output,
) -> Output {
    let (_, output) = ui.class("panel-heading").id(("panel-heading", title)).element("header", |ui| {
        ui.class("panel-title").element("h2", |ui| {
            if let Some(number) = number {
                ui.class("panel-number").text(number);
            }
            ui.text(title);
        });
        let (_, output) = ui.class("panel-actions").element("div", actions);
        output
    });
    output
}

/// A checkbox with a label; returns whether the author changed `value`.
pub fn checkbox(ui: &mut PageUi<'_>, name: &str, label: &str, value: &mut bool) -> bool {
    let response = ui.id(name).checkbox(label, value);
    name_element(ui, &response, name);
    response.changed()
}

/// One of a row of two-state buttons, such as a tab or a mode.
pub fn toggle(ui: &mut PageUi<'_>, name: &str, label: &str, selected: bool) -> bool {
    Action::new(name, label).pressed(selected).tone(Tone::Quiet).clicked(ui)
}

/// A drop-down of `options` (value and label) showing the one whose value is `current`; returns the newly chosen value.
/// Options are called `name:value`.
pub fn choice<'o>(
    ui: &mut PageUi<'_>,
    name: &str,
    current: &str,
    options: impl IntoIterator<Item = (&'o str, &'o str)>,
) -> Option<&'o str> {
    choice_with_tips(ui, name, current, options.into_iter().map(|(value, label)| (value, label, "")))
}

/// A [`choice`] whose options (value, label, and tip) explain themselves while the pointer rests on them.
pub fn choice_with_tips<'o>(
    ui: &mut PageUi<'_>,
    name: &str,
    current: &str,
    options: impl IntoIterator<Item = (&'o str, &'o str, &'o str)>,
) -> Option<&'o str> {
    let options: Vec<(&str, &str, &str)> = options.into_iter().collect();
    let shown = options.iter().find(|(value, ..)| *value == current).map_or(current, |(_, label, _)| *label);
    let mut chosen = None;
    let (wrapper, _) = ui.class("joy-select").id(name).element("div", |ui| {
        ui.combo_with("##choice", shown, |ui| {
            for (value, label, tip) in options {
                ui.id(value);
                let option = ui.option(label, if value == current { Selected::Yes } else { Selected::No });
                name_element(ui, &option, &format!("{name}:{value}"));
                if !tip.is_empty() {
                    ui.tooltip(&option, tip);
                }
                if option.clicked() && value != current {
                    chosen = Some(value);
                }
            }
        });
    });
    name_part(ui, wrapper.node(), &[0, 0], name);
    chosen
}

/// The menu of every bundled palette, called `name`; choosing one restyles the page and `context`, and remembers it in
/// `storage`.
pub fn theme_menu(ui: &mut PageUi<'_>, name: &str, context: &egui::Context, storage: Option<&Storage>) {
    menu(ui, name, "Theme", |ui| {
        let active = joy_ui::theme::active_palette();
        for palette in joy_ui::theme::palettes::ALL {
            let chosen = menu_item(ui, &format!("{name}:{}", palette.name), palette.name, "", palette == active);
            if chosen {
                joy_ui::theme::set_palette(context, palette);
                if let Some(storage) = storage {
                    // A preference that cannot be stored still applies for this session.
                    let _ = storage.save(THEME_STORAGE_KEY, palette.name);
                }
            }
        }
    });
}

/// A button that opens a menu built by `build` from [`menu_item`]s and other controls; `None` while it is closed.
pub fn menu<Output>(
    ui: &mut PageUi<'_>,
    name: &str,
    label: &str,
    build: impl FnOnce(&mut PageUi<'_>) -> Output,
) -> Option<Output> {
    // A bar of its own keeps the menu open while the pointer crosses its items: Ruin 0.222 closes a menu outside one.
    let (wrapper, output) =
        ui.class("joy-menu").id(name).element("div", |ui| ui.id("bar").menu_bar(|ui| ui.id("menu").menu(label, build)));
    name_part(ui, wrapper.node(), &[0, 0, 0], name);
    output
}

/// A [`menu`] of more actions, shown as three dots with `tip` for its name.
pub fn more_menu<Output>(
    ui: &mut PageUi<'_>,
    name: &str,
    tip: &str,
    build: impl FnOnce(&mut PageUi<'_>) -> Output,
) -> Option<Output> {
    ui.class("icon-more");
    menu(ui, name, tip, build)
}

/// A button that opens a panel of controls below it, such as view settings or filters. Unlike a [`menu`], choosing
/// something leaves it open: a press anywhere else, Escape, or the button closes it. Returns what `build` did while open.
pub fn popover<Output>(
    ui: &mut PageUi<'_>,
    fields: &mut PageFields,
    action: Action<'_>,
    build: impl FnOnce(&mut PageUi<'_>, &mut PageFields) -> Output,
) -> Option<Output> {
    let name = action.name;
    let open = fields.is_popover_open(name);
    ui.class(if open { "joy-popover open" } else { "joy-popover" });
    let (host, output) = ui.id(("popover", name)).element("div", |ui| {
        let response = action.show(ui);
        if response.clicked() {
            fields.toggle_popover(name);
        }
        if !fields.is_popover_open(name) {
            return None;
        }

        // Fixed, so no scrolling panel cuts it off; its edge follows the button's on the nearer side of the page.
        let button = drawn_rect(ui, response.node())?;
        let page_width = page_size(ui).map_or(f32::INFINITY, |page| page.x);
        let top = button.max.y + POPOVER_GAP;
        ui.style(&if button.center().x > (page_width / 2.0) {
            format!("top: {top}px; right: {}px", page_width - button.max.x)
        } else {
            format!("top: {top}px; left: {}px", button.min.x)
        });
        let (_, output) = ui.class("joy-popover-panel").id("panel").element("div", |ui| build(ui, fields));
        Some(output)
    });
    if open && fields.is_popover_open(name) && fields.dismissed(ui, host.node()) {
        fields.toggle_popover(name);
    }
    output
}

/// A menu's item, with a mark when it is `selected`; returns whether it was chosen, which also closes the menu.
pub fn menu_item(ui: &mut PageUi<'_>, name: &str, label: &str, shortcut: &str, selected: bool) -> bool {
    let response = ui.id(name).menu_item(label, shortcut);
    name_element(ui, &response, name);
    ui.document().set_class(response.node(), "on", selected);
    response.clicked()
}

/// A section the author opens and closes; `None` while it is closed.
pub fn collapsible<Output>(
    ui: &mut PageUi<'_>,
    name: &str,
    label: &str,
    open: bool,
    build: impl FnOnce(&mut PageUi<'_>) -> Output,
) -> Option<Output> {
    let (wrapper, output) = ui.class("joy-section").id(name).element("div", |ui| {
        if open {
            ui.default_open();
        }
        ui.id("section").collapsing(label, build)
    });
    name_part(ui, wrapper.node(), &[0, 0], name);
    output
}

/// A form in a dialog with one text field: what was decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogChoice {
    /// The confirming button, or Enter in the field.
    Confirmed,
    /// The cancel button.
    Cancelled,
}

/// A dialog's closing row: `Cancel` and the confirming button, called `name-cancel` and `name-confirm`.
pub fn dialog_actions(ui: &mut PageUi<'_>, name: &str, confirm: &str, tone: Tone) -> Option<DialogChoice> {
    let (_, choice) = ui.class("dialog-actions").element("div", |ui| {
        let cancelled = Action::new(&format!("{name}-cancel"), "Cancel").clicked(ui);
        let confirmed = Action::new(&format!("{name}-confirm"), confirm).tone(tone).clicked(ui);
        match (confirmed, cancelled) {
            (true, _) => Some(DialogChoice::Confirmed),
            (false, true) => Some(DialogChoice::Cancelled),
            (false, false) => None,
        }
    });
    choice
}

/// A modal dialog over the whole page. `build` runs while `open`; Escape and the close button (`name-close`) clear it.
pub fn dialog<Output>(
    ui: &mut PageUi<'_>,
    name: &str,
    title: &str,
    open: &mut bool,
    build: impl FnOnce(&mut PageUi<'_>) -> Output,
) -> Option<Output> {
    let (wrapper, output) = ui
        .class("joy-dialog-host")
        .id(name)
        .element("div", |ui| ui.class("joy-dialog").id("dialog").modal(title, open, build));
    name_part(ui, wrapper.node(), &[0], name);
    name_part(ui, wrapper.node(), &[0, 2], &format!("{name}-close"));
    output
}

/// A space the page leaves for the renderer or egui to draw in, which the pointer passes through. Returns where it was
/// last drawn, in logical points: nowhere until the page has been laid out with it.
pub fn slot(ui: &mut PageUi<'_>, name: &str) -> Option<egui::Rect> {
    let (response, ()) = element(ui, "div", "slot", name, |_| {});
    drawn_rect(ui, response.node())
}

/// The page's size, in logical points, once it has been laid out.
pub(crate) fn page_size(ui: &mut PageUi<'_>) -> Option<egui::Vec2> {
    let body = ui.document().body()?;
    drawn_rect(ui, body).map(|page| page.size())
}

/// Where `node` was last drawn, in logical points.
pub fn drawn_rect(ui: &mut PageUi<'_>, node: PageNode) -> Option<egui::Rect> {
    let bounds = ui.document().drawn_rect(node)?;
    Some(egui::Rect::from_min_size(egui::pos2(bounds.x, bounds.y), egui::vec2(bounds.w, bounds.h)))
}

/// What dragging a divider asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Divider {
    /// Where the pointer moved it, in logical points along the page's width; `None` when it did not move.
    pub position: Option<f32>,
    /// How far the arrow keys moved it, in steps.
    pub steps: f32,
    /// It was double-clicked, which puts it back where it started.
    pub reset: bool,
}

impl Divider {
    /// A vertical bar between two columns, dragged, moved with the arrow keys, or double-clicked.
    pub fn show(ui: &mut PageUi<'_>, fields: &mut PageFields, name: &str) -> Self {
        let (response, ()) = element(ui, "div", "divider", name, |_| {});
        let node = response.node();
        for (attribute, value) in [("role", "separator"), ("tabindex", "0"), ("navkeys", "app")] {
            set_attribute(ui, node, attribute, Some(value));
        }
        let mut moved = Self::default();
        for event in fields.events_on(ui, node) {
            match event.kind {
                PageEventKind::Press {
                    ..
                } => moved.reset |= fields.is_double_press(name, ui.document().time()),
                PageEventKind::Drag {
                    x,
                    ..
                } => moved.position = Some(x),
                PageEventKind::Key {
                    key: PageKey::Left,
                    ..
                } => moved.steps -= 1.0,
                PageEventKind::Key {
                    key: PageKey::Right,
                    ..
                } => moved.steps += 1.0,
                _ => {}
            }
        }
        moved
    }
}

/// Give the element at `path` (child positions, from `node`) the DOM id `name`.
pub(super) fn name_part(ui: &mut PageUi<'_>, node: PageNode, path: &[usize], name: &str) -> Option<PageNode> {
    let mut at = node;
    for &index in path {
        at = ui.document().tree().children(at).nth(index)?;
    }
    set_attribute(ui, at, "id", Some(name));
    Some(at)
}

/// The Latin letter of a shortcut, from the key's place on layouts that type another script.
pub(crate) fn shortcut_letter(key: &PageKeyEvent<'_>) -> Option<char> {
    let single = |text: &str| {
        let mut characters = text.chars();
        characters.next().filter(|letter| letter.is_ascii_alphabetic() && characters.next().is_none())
    };
    let letter = single(key.key).or_else(|| key.code.strip_prefix("Key").and_then(single))?;
    Some(letter.to_ascii_lowercase())
}
