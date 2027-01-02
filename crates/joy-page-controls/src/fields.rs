// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Text entry: what the author has typed but not entered yet, and the input each control took.

use std::rc::Rc;

use indexmap::IndexMap;
use joy_game_ui::{
    GamePage,
    PageEvent,
    PageEventCursor,
    PageEventKind,
    PageKey,
    PageNode,
    PageTextRange,
    PageUi,
    PageUser,
    SharedFieldEditor,
    SharedSurface,
    UnusedKey,
};

use crate::DOUBLE_CLICK_SECONDS;
use crate::controls::{
    name_part,
    set_attribute,
};
use crate::images::{
    PageImages,
    PagePicture,
};
use crate::lab_values::{
    REPAIR_DRAFTS_MESSAGE,
    RejectedDraft,
    StepScale,
};
use crate::shortcut::{
    HistoryStep,
    Shortcut,
    take_history_step,
    take_shortcut,
};

/// Ends a scope in a draft's key; no document path contains it.
const SCOPE_SEPARATOR: char = '\n';

/// Stretches of one text by the `::highlight()` name the style sheet colors them with.
pub type TextHighlights = Vec<(&'static str, Vec<PageTextRange>)>;

/// One page's drafts and the input its controls took since the last frame. A [`ControlPage`](crate::ControlPage) owns
/// one and hands it to the code that builds its regions.
#[derive(Default)]
pub struct PageFields {
    cursor: PageEventCursor,
    events: Vec<PageEvent>,
    /// The document whose fields are being built; names in the maps below start with it.
    scope: String,
    /// What is being typed, by field.
    typing: IndexMap<String, String>,
    /// Numbers that are not acceptable values, by field.
    rejected: IndexMap<String, RejectedDraft>,
    /// The control to give the keyboard once the frame is built.
    focus: Option<String>,
    /// The popover that is open.
    popover: Option<String>,
    /// The slider, number, or picker being dragged.
    pub(crate) gesture: Option<Gesture>,
    /// The control pressed last and when, in seconds, to tell a double click by.
    last_press: Option<(String, f64)>,
    /// The latest press was the second of a double click.
    pressed_twice: bool,
    images: PageImages,
    /// What extends fields on the page this frame, such as script editors, by their text areas.
    field_editors: Vec<(PageNode, SharedFieldEditor)>,
    /// The elements on the page this frame that read input themselves.
    surfaces: Vec<(PageNode, SharedSurface)>,
    /// The keys that nothing on the page used since the last frame, for shortcuts.
    pub(crate) keys: Vec<UnusedKey>,
    /// What to put on the clipboard once the frame is built.
    copied: Option<String>,
    /// The text to color, and what the page shows colored.
    highlights: Vec<Rc<TextHighlights>>,
    shown_highlights: Vec<Rc<TextHighlights>>,
}

/// A drag that changes a value until the pointer comes up.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Gesture {
    /// The control being dragged.
    pub name: String,
    /// The value when the drag began.
    pub start: f64,
    /// Where the press went down, in logical points across.
    pub origin: f32,
}

/// What a text field did this frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Entry {
    /// The text to show.
    pub text: String,
    /// The author entered it: Enter, or leaving the field.
    pub entered: bool,
    /// Enter was pressed.
    pub submitted: bool,
    /// The field has the keyboard.
    pub focused: bool,
    /// The field's `input` element.
    pub node: Option<PageNode>,
}

/// A text field that reports its text once the author enters it, rather than on every key.
#[derive(Clone, Copy, Debug)]
pub struct TextField<'a> {
    name: &'a str,
    value: &'a str,
    hint: &'a str,
    label: Option<&'a str>,
    enabled: bool,
}

impl<'a> TextField<'a> {
    /// The field called `name`, editing `value`.
    pub fn new(name: &'a str, value: &'a str) -> Self {
        Self {
            name,
            value,
            hint: "",
            label: None,
            enabled: true,
        }
    }

    /// Shown while the field is empty.
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = hint;
        self
    }

    /// The field's name for screen readers.
    pub fn label(mut self, label: &'a str) -> Self {
        self.label = Some(label);
        self
    }

    /// Whether it can be edited.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Build the field; returns new text when the author enters it with Enter or by leaving the field. Escape puts the
    /// value back.
    pub fn show(self, ui: &mut PageUi<'_>, fields: &mut PageFields) -> Option<String> {
        let entry = fields.entry(ui, self.name, self.value, self.hint);
        if let Some(node) = entry.node {
            set_attribute(ui, node, "aria-label", self.label);
            set_attribute(ui, node, "disabled", (!self.enabled).then_some(""));
        }
        if !entry.entered {
            return None;
        }
        fields.stop_typing(self.name);
        (entry.text != self.value).then_some(entry.text)
    }

    /// Build a field that edits `text` directly with every key, such as a search box. Returns whether Enter was pressed.
    pub fn live(name: &str, text: &mut String, hint: &str, ui: &mut PageUi<'_>) -> bool {
        let response = ui.class("joy-text").id(name).input_text("##field", text);
        if let Some(node) = name_part(ui, response.node(), &[0], name) {
            set_attribute(ui, node, "placeholder", Some(hint));
        }
        response.submitted()
    }
}

/// What the author did to a field whose draft the application keeps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DraftEvent {
    /// New text typed this frame.
    pub changed: Option<String>,
    /// The author pressed Enter or left the field after typing: accept or reject the draft.
    pub commit: bool,
    /// The author pressed Escape: discard the draft.
    pub revert: bool,
    /// Up or Down in a numeric field: direction (+1 or -1) and modifier.
    pub step: Option<(f64, StepScale)>,
}

/// A field whose draft belongs to the application's document model, which decides what is valid and when to commit.
#[derive(Clone, Copy, Debug)]
pub struct DraftField<'a> {
    name: &'a str,
    text: &'a str,
    hint: &'a str,
    numeric: bool,
    error: Option<&'a str>,
}

impl<'a> DraftField<'a> {
    /// The field called `name` showing `text`: the draft if there is one, or else the value.
    pub fn new(name: &'a str, text: &'a str) -> Self {
        Self {
            name,
            text,
            hint: "",
            numeric: false,
            error: None,
        }
    }

    /// Shown while the field is empty.
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = hint;
        self
    }

    /// Show it as a number that Up and Down step.
    pub fn numeric(mut self) -> Self {
        self.numeric = true;
        self
    }

    /// Why the draft was rejected, if it was.
    pub fn error(mut self, error: Option<&'a str>) -> Self {
        self.error = error;
        self
    }

    /// Build the field and report what the author did.
    pub fn show(self, ui: &mut PageUi<'_>, fields: &mut PageFields) -> DraftEvent {
        let mut event = DraftEvent::default();
        let mut text = self.text.to_owned();
        ui.class(if self.numeric { "joy-text lab-number-value" } else { "joy-text" }).id(self.name);
        if self.error.is_some() {
            ui.class("invalid");
        }
        let response = ui.input_text("##field", &mut text);
        let Some(node) = name_part(ui, response.node(), &[0], self.name) else {
            return event;
        };
        let focused = ui.document().focused(PageUser::FIRST) == Some(node);
        set_attribute(ui, node, "placeholder", (!self.hint.is_empty()).then_some(self.hint));
        set_attribute(ui, node, "title", self.error);

        if response.changed() {
            event.changed = Some(text);
            fields.typing.insert(fields.key(self.name), String::new());
        }
        for input in fields.events_on(ui, node) {
            let PageEventKind::Key {
                key,
                ..
            } = input.kind
            else {
                continue;
            };
            let scale = StepScale::from_keys(input.mods.shift, input.mods.alt);
            match key {
                PageKey::Escape => event.revert = true,
                PageKey::Up if self.numeric => event.step = Some((1.0, scale)),
                PageKey::Down if self.numeric => event.step = Some((-1.0, scale)),
                _ => {}
            }
        }
        let typed = fields.typing.contains_key(&fields.key(self.name));
        event.commit = !event.revert && typed && (response.submitted() || !focused);
        if event.commit || event.revert {
            fields.stop_typing(self.name);
        }
        event
    }
}

impl PageFields {
    /// Take the input since the last frame. Called as a frame's build begins.
    pub(crate) fn begin_frame(&mut self, ui: &mut PageUi<'_>) {
        self.events.clear();
        self.events.extend_from_slice(self.cursor.read(ui.document()));
        self.images.begin_frame(ui);
    }

    /// The address, for an `img` or a CSS `url()`, of a picture that a document carries; `None` when it cannot be read.
    ///
    /// `source` identifies the picture, such as its data URL. `read` returns its PNG, JPEG, or WebP bytes, and runs only
    /// when the page does not hold the picture yet. The page forgets a picture once a frame goes by without this call.
    pub fn image(&mut self, ui: &mut PageUi<'_>, source: &str, read: impl FnOnce() -> Option<Vec<u8>>) -> Option<&str> {
        self.images.show(ui, source, read)
    }

    /// The address, for an `img` or a CSS `url()`, of a picture made of pixels. The page forgets a picture once a frame
    /// goes by without this call.
    pub fn picture(&mut self, ui: &mut PageUi<'_>, picture: &PagePicture) -> Option<&str> {
        self.images.show_picture(ui, picture)
    }

    /// Whether `shortcut` was pressed since the last frame, with nothing on the page having a use for it. Only the first
    /// caller to ask is told, so a host's own shortcuts come before those of the tool it hosts.
    pub fn take_shortcut(&mut self, shortcut: Shortcut) -> bool {
        take_shortcut(&mut self.keys, shortcut)
    }

    /// Whether undo or redo was pressed since the last frame, with no text field having a use for it. Like
    /// [`take_shortcut`](Self::take_shortcut), it tells only the first caller.
    pub fn take_history_step(&mut self) -> Option<HistoryStep> {
        take_history_step(&mut self.keys)
    }

    /// Put `text` on the clipboard. Browsers allow it only soon after the key press or click that asked for it.
    pub fn copy(&mut self, text: String) {
        self.copied = Some(text);
    }

    /// Let `surface` hear all pointer and keyboard input over the element `node` while it is on the page.
    pub fn add_surface(&mut self, node: PageNode, surface: SharedSurface) {
        self.surfaces.push((node, surface));
    }

    /// Give the control called `name` the keyboard at the end of this frame's build.
    pub fn request_focus(&mut self, name: &str) {
        self.focus = Some(name.to_owned());
    }

    pub(crate) fn take_focus(&mut self) -> Option<String> {
        self.focus.take()
    }

    /// Let `editor` hear what the author types in the text area `field` while it is on the page.
    pub fn extend_field(&mut self, field: PageNode, editor: SharedFieldEditor) {
        self.field_editors.push((field, editor));
    }

    /// Color stretches of a text on the page this frame. Share the same `highlights` between frames while they are
    /// unchanged, which costs the page nothing.
    pub fn highlight(&mut self, highlights: Rc<TextHighlights>) {
        self.highlights.push(highlights);
    }

    /// Hand the page the field editors and surfaces that were built, what was copied, and the text's colors when those
    /// changed.
    pub(crate) fn end_frame(&mut self, page: &mut GamePage) {
        page.set_field_editors(std::mem::take(&mut self.field_editors));
        page.set_surfaces(std::mem::take(&mut self.surfaces));
        if let Some(text) = self.copied.take() {
            page.copy_text(&text);
        }
        let highlights = std::mem::take(&mut self.highlights);
        let unchanged = (highlights.len() == self.shown_highlights.len())
            && highlights.iter().zip(&self.shown_highlights).all(|(new, shown)| Rc::ptr_eq(new, shown));
        if unchanged {
            return;
        }
        // One name colors every text on the page, and names nothing uses any more lose their color.
        let mut by_name: IndexMap<&str, Vec<PageTextRange>> =
            self.shown_highlights.iter().flat_map(|text| text.iter().map(|(name, _)| (*name, Vec::new()))).collect();
        for (name, ranges) in highlights.iter().flat_map(|text| text.iter()) {
            by_name.entry(name).or_default().extend(ranges.iter().copied());
        }
        for (name, ranges) in &by_name {
            page.highlight(name, ranges);
        }
        self.shown_highlights = highlights;
    }

    /// Whether the author pressed `node` or anything in it since the last frame.
    pub fn is_pressed(&self, ui: &mut PageUi<'_>, node: PageNode) -> bool {
        self.events_on(ui, node).iter().any(is_press)
    }

    /// Whether the popover called `name` is open.
    pub(crate) fn is_popover_open(&self, name: &str) -> bool {
        self.popover.as_deref() == Some(name)
    }

    /// Open the popover called `name`, closing any other, or close it.
    pub(crate) fn toggle_popover(&mut self, name: &str) {
        self.popover = if self.is_popover_open(name) { None } else { Some(name.to_owned()) };
    }

    /// Whether the author pressed outside `node`, or Escape, since the last frame: what closes a popover.
    pub fn dismissed(&self, ui: &mut PageUi<'_>, node: PageNode) -> bool {
        let inside = self.events_on(ui, node).iter().filter(|event| is_press(event)).count();
        let presses = self.events.iter().filter(|event| is_press(event)).count();
        let escape = |event: &PageEvent| {
            matches!(
                event.kind,
                PageEventKind::Key {
                    key: PageKey::Escape,
                    ..
                }
            )
        };
        (presses > inside) || self.events.iter().any(escape)
    }

    /// Keep the drafts of the fields built from here on apart from every other scope's: one per open document, so two
    /// documents with the same fields do not share what is typed.
    pub fn set_scope(&mut self, scope: &str) {
        if self.scope != scope {
            self.scope.clear();
            self.scope.push_str(scope);
        }
    }

    fn key(&self, name: &str) -> String {
        format!("{}{SCOPE_SEPARATOR}{name}", self.scope)
    }

    fn scope_prefix(&self) -> String {
        self.key("")
    }

    fn rejected_in_scope(&self) -> impl Iterator<Item = &RejectedDraft> {
        let prefix = self.scope_prefix();
        self.rejected.iter().filter(move |(name, _)| name.starts_with(&prefix)).map(|(_, draft)| draft)
    }

    /// Whether a press on the control called `name`, `now` in the page's seconds, is the second of a double click. Call it
    /// once for each press.
    pub fn is_double_press(&mut self, name: &str, now: f64) -> bool {
        let last = self.last_press.take();
        let double = last.is_some_and(|(pressed, at)| (pressed == name) && ((now - at) < DOUBLE_CLICK_SECONDS));
        if !double {
            self.last_press = Some((name.to_owned(), now));
        }
        self.pressed_twice = double;
        double
    }

    /// Whether the press that [`is_double_press`](Self::is_double_press) heard last was the second of a double click, so a
    /// hand that is not quite still does not drag what the double click just put back.
    pub(crate) fn pressed_twice(&self) -> bool {
        self.pressed_twice
    }

    /// The input that landed on `node` or anything in it since the last frame, oldest first.
    pub fn events_on(&self, ui: &mut PageUi<'_>, node: PageNode) -> Vec<PageEvent> {
        let tree = ui.document().tree();
        let inside = |event: &&PageEvent| {
            let mut at = Some(event.node);
            while let Some(current) = at {
                if current == node {
                    return true;
                }
                at = tree.get(current).and_then(|current| current.parent());
            }
            false
        };
        self.events.iter().filter(inside).cloned().collect()
    }

    /// Whether any number field of this scope holds an invalid draft.
    pub fn has_rejected(&self) -> bool {
        self.rejected_in_scope().next().is_some()
    }

    /// `Ok` when every number draft is valid; otherwise the message to show the author.
    pub fn require_valid(&self) -> Result<(), String> {
        if self.has_rejected() { Err(REPAIR_DRAFTS_MESSAGE.to_owned()) } else { Ok(()) }
    }

    /// The rejected draft of the number field called `name`, if any.
    pub fn rejected(&self, name: &str) -> Option<&RejectedDraft> {
        self.rejected.get(&self.key(name))
    }

    /// Every rejected draft's message, in field order, for status lines.
    pub fn messages(&self) -> Vec<&str> {
        self.rejected_in_scope().map(|draft| draft.message.as_str()).collect()
    }

    /// Drop every draft of this scope, when the document they belong to is replaced.
    pub fn clear(&mut self) {
        let prefix = self.scope_prefix();
        self.typing.retain(|name, _| !name.starts_with(&prefix));
        self.rejected.retain(|name, _| !name.starts_with(&prefix));
        self.gesture = None;
    }

    /// Drop one field's draft, when its value was replaced another way.
    pub fn discard(&mut self, name: &str) {
        let key = self.key(name);
        self.typing.shift_remove(&key);
        self.rejected.shift_remove(&key);
    }

    pub(crate) fn reject(&mut self, name: &str, draft: RejectedDraft) {
        self.rejected.insert(self.key(name), draft);
    }

    /// Drop the complaint about a number without dropping what is being typed.
    pub(crate) fn forget_rejection(&mut self, name: &str) {
        self.rejected.shift_remove(&self.key(name));
    }

    pub(crate) fn stop_typing(&mut self, name: &str) {
        self.typing.shift_remove(&self.key(name));
    }

    /// Build the text field called `name`, showing its draft or else `value`. The caller drops or keeps the draft once it
    /// is entered.
    pub(crate) fn entry(&mut self, ui: &mut PageUi<'_>, name: &str, value: &str, hint: &str) -> Entry {
        let mut text = self.typing.get(&self.key(name)).map_or_else(|| value.to_owned(), Clone::clone);
        let response = ui.class("joy-text").id(name).input_text("##field", &mut text);
        let node = name_part(ui, response.node(), &[0], name);
        let focused = node.is_some() && ui.document().focused(PageUser::FIRST) == node;
        if let Some(node) = node {
            set_attribute(ui, node, "placeholder", (!hint.is_empty()).then_some(hint));
            let escaped = |event: &PageEvent| {
                matches!(
                    event.kind,
                    PageEventKind::Key {
                        key: PageKey::Escape,
                        ..
                    }
                )
            };
            if self.events_on(ui, node).iter().any(escaped) {
                self.discard(name);
                return Entry {
                    text: value.to_owned(),
                    focused,
                    node: Some(node),
                    ..Entry::default()
                };
            }
        }
        if response.changed() {
            self.typing.insert(self.key(name), text.clone());
        }
        let typing = self.typing.contains_key(&self.key(name));
        Entry {
            text,
            entered: typing && (response.submitted() || !focused),
            submitted: response.submitted(),
            focused,
            node,
        }
    }
}

fn is_press(event: &PageEvent) -> bool {
    matches!(event.kind, PageEventKind::Press { .. })
}
