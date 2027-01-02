// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Stateless controls: actions, checks, choices, menus, dialogs, headings, and status text. Each
//! builds plain elements with the shared style sheet's classes.

use joy_core::math::{
    Rect,
    Vec2,
};
use joy_game_ui::{
    PageEventKind,
    PageKey,
    PageNode,
    PageResponse,
    PageUi,
    Selected,
};

use crate::fields::PageFields;

/// The attribute that holds an element's name.
pub(crate) const ELEMENT_ID: &str = "id";

/// Elements of the default fonts cannot draw every glyph, so icons are inline SVG in the text color.
pub mod icons {
    /// Turn around: refresh, reset, or reroll.
    pub const REFRESH: &str =
        r#"<svg viewBox="0 0 16 16"><path d="M8 2.5A5.5 5.5 0 1 0 13.5 8"/><path d="M8 .5v4l3-2z"/></svg>"#;
    /// A funnel.
    pub const FILTER: &str = r#"<svg viewBox="0 0 16 16"><path d="M2 3h12L9.5 8.5v4l-3 1.5V8.5z"/></svg>"#;
    /// A bin.
    pub const TRASH: &str = r#"<svg viewBox="0 0 16 16"><path d="M2.5 4h11M6 4V2.5h4V4M4 4l.7 9.5h6.6L12 4M6.7 6.5v4.5M9.3 6.5v4.5"/></svg>"#;
    /// A cross.
    pub const CLOSE: &str = r#"<svg viewBox="0 0 16 16"><path d="M4 4l8 8M12 4l-8 8"/></svg>"#;
    /// Play.
    pub const PLAY: &str = r#"<svg viewBox="0 0 16 16" class="solid"><path d="M4 2.5v11l9-5.5z"/></svg>"#;
    /// Stop.
    pub const STOP: &str = r#"<svg viewBox="0 0 16 16" class="solid"><path d="M3.5 3.5h9v9h-9z"/></svg>"#;
    /// Up.
    pub const UP: &str = r#"<svg viewBox="0 0 16 16"><path d="M3.5 10L8 5.5l4.5 4.5"/></svg>"#;
    /// Down.
    pub const DOWN: &str = r#"<svg viewBox="0 0 16 16"><path d="M3.5 6L8 10.5 12.5 6"/></svg>"#;
}

/// How a status label reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusTone {
    /// Everything is current (saved, preview up to date).
    Good,
    /// Something waits on the author (unsaved edits, a stale preview).
    Pending,
    /// Something needs attention (a disk conflict, a failed build).
    Problem,
    /// Informational.
    Quiet,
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
    set_attribute(ui, response.node(), ELEMENT_ID, Some(name));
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

/// A drop-down that sets `current` to one of `options`, which are shown and called by what `title` makes of them, such as
/// `name:High`; returns whether the author chose another.
pub fn choose<T: Copy + PartialEq, Title: AsRef<str>>(
    ui: &mut PageUi<'_>,
    name: &str,
    current: &mut T,
    options: &[T],
    title: impl Fn(T) -> Title,
) -> bool {
    choose_with_tips(ui, name, current, options, title, |_| "")
}

/// A [`choose`] whose options explain themselves with `tip` while the pointer rests on them.
pub fn choose_with_tips<T: Copy + PartialEq, Title: AsRef<str>>(
    ui: &mut PageUi<'_>,
    name: &str,
    current: &mut T,
    options: &[T],
    title: impl Fn(T) -> Title,
    tip: impl Fn(T) -> &'static str,
) -> bool {
    let titles: Vec<Title> = options.iter().map(|option| title(*option)).collect();
    let choices = options.iter().zip(&titles).map(|(option, title)| (title.as_ref(), title.as_ref(), tip(*option)));
    let chosen = choice_with_tips(ui, name, title(*current).as_ref(), choices);
    let option = chosen.and_then(|chosen| titles.iter().position(|title| title.as_ref() == chosen));
    if let Some(index) = option {
        *current = options[index];
    }
    option.is_some()
}

/// A drop-down of `labels` showing the one at `current`, or the nearest there is; returns the newly chosen index. Options
/// are called `name:index`, because an author's labels may repeat.
pub fn choice_index(ui: &mut PageUi<'_>, name: &str, current: f64, labels: &[String]) -> Option<usize> {
    let current = (current.round().max(0.0) as usize).min(labels.len().saturating_sub(1)).to_string();
    let indices: Vec<String> = (0..labels.len()).map(|index| index.to_string()).collect();
    let options = indices.iter().map(String::as_str).zip(labels.iter().map(String::as_str));
    choice(ui, name, &current, options)?.parse().ok()
}

/// A muted label in a column of its own, before the control that `build` adds.
pub fn field_row<Output>(ui: &mut PageUi<'_>, label: &str, build: impl FnOnce(&mut PageUi<'_>) -> Output) -> Output {
    let (_, output) = ui.class("field-row").id(("field-row", label)).element("div", |ui| {
        ui.class("field-label").text(label);
        build(ui)
    });
    output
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

/// The page's size, in logical points, once it has been laid out.
pub fn page_size(ui: &mut PageUi<'_>) -> Option<Vec2> {
    let body = ui.document().body()?;
    drawn_rect(ui, body).map(|page| page.size())
}

/// Where `node` was last drawn, in logical points.
pub fn drawn_rect(ui: &mut PageUi<'_>, node: PageNode) -> Option<Rect> {
    let bounds = ui.document().drawn_rect(node)?;
    Some(Rect::from_min_size(Vec2::new(bounds.x, bounds.y), Vec2::new(bounds.w, bounds.h)))
}

/// What dragging a divider asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Divider {
    /// Where the pointer moved it along its axis, in logical pixels on the page; `None` when it did not move.
    pub position: Option<f32>,
    /// How far the arrow keys moved it, in steps to the right or down.
    pub steps: f32,
    /// It was double-clicked, which puts it back where it started.
    pub reset: bool,
    /// The pointer let go of it.
    pub released: bool,
}

impl Divider {
    /// A bar between two columns, dragged, moved with Left and Right, or double-clicked.
    pub fn between_columns(ui: &mut PageUi<'_>, fields: &mut PageFields, name: &str) -> Self {
        Self::show(ui, fields, name, "divider", [PageKey::Left, PageKey::Right])
    }

    /// A bar between two rows, dragged, moved with Up and Down, or double-clicked.
    pub fn between_rows(ui: &mut PageUi<'_>, fields: &mut PageFields, name: &str) -> Self {
        Self::show(ui, fields, name, "divider between-rows", [PageKey::Up, PageKey::Down])
    }

    fn show(
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        name: &str,
        classes: &str,
        [back, forth]: [PageKey; 2],
    ) -> Self {
        let (response, ()) = element(ui, "div", classes, name, |_| {});
        let node = response.node();
        let across = back == PageKey::Left;
        // A separator's orientation is its own line's, not the way it moves.
        let orientation = if across { "vertical" } else { "horizontal" };
        for (attribute, value) in
            [("role", "separator"), ("aria-orientation", orientation), ("tabindex", "0"), ("navkeys", "app")]
        {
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
                    y,
                } if !fields.pressed_twice() => moved.position = Some(if across { x } else { y }),
                PageEventKind::Release => moved.released = true,
                PageEventKind::Key {
                    key,
                    ..
                } if key == back => moved.steps -= 1.0,
                PageEventKind::Key {
                    key,
                    ..
                } if key == forth => moved.steps += 1.0,
                _ => {}
            }
        }
        moved
    }
}

/// Give the element at `path` (child positions, from `node`) the DOM id `name`.
pub(crate) fn name_part(ui: &mut PageUi<'_>, node: PageNode, path: &[usize], name: &str) -> Option<PageNode> {
    let mut at = node;
    for &index in path {
        at = ui.document().tree().children(at).nth(index)?;
    }
    set_attribute(ui, at, ELEMENT_ID, Some(name));
    Some(at)
}
