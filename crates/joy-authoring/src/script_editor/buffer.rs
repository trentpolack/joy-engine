// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! A script while it is edited: its text and selection, what the editor's keys do, and the completion list.
//!
//! The page's text area holds the text, takes typing, the mouse, input methods, and the clipboard, and moves the caret
//! within a line. The buffer hears each key first, and every change right after, so edits keep their order however many
//! arrive in one frame. Positions are bytes here and characters in `script_language_tools`.

use joy_core::scripting::{
    ScriptLanguageCatalog,
    ScriptLanguageSymbol,
};
use joy_game_ui::{
    FieldEditor,
    PageDocument,
    PageKeyEvent,
    PageModifiers,
    PageNode,
    PageUser,
};

use super::history::{
    Change,
    History,
    Selection,
};
use crate::script_language_tools::{
    self as tools,
    CompletionItem,
    LineEdit,
    ScriptSyntax,
    TokenKind,
};

/// Whose caret it is. Authoring pages have one author.
const AUTHOR: PageUser = PageUser::FIRST;

/// Text inserted for Tab.
pub(super) const INDENT: &str = "  ";

/// The bracket that closes a block, which lines up with it when typed on a blank line.
const BLOCK_END: &str = "}";

/// Names a script declares that are visible at a cursor (a character offset): variables, parameters, functions, and
/// other document symbols completion offers before the language's built-ins. `joy_form::form_document_symbols` is the
/// FORM provider.
pub type DocumentSymbolProvider = fn(&str, usize) -> Vec<ScriptLanguageSymbol>;

/// An open completion list.
#[derive(Clone, Debug)]
pub(super) struct Completion {
    /// Where the word being completed starts.
    pub start: usize,
    /// Matching items, best first.
    pub items: Vec<CompletionItem>,
    /// The highlighted row.
    pub selected: usize,
}

/// A script being edited.
#[derive(Debug, Default)]
pub(super) struct ScriptBuffer {
    /// The text area, once the page has one.
    pub field: Option<PageNode>,
    pub text: String,
    pub selection: Selection,
    /// Counts changes to the text, for what is derived from it.
    pub revision: u64,
    /// The author changed the text since the editor last told its owner.
    pub changed: bool,
    /// The author asked to run the script.
    pub run_requested: bool,
    /// The caret moved, so the view follows it.
    pub reveal: bool,
    /// Lines a Page Up or Page Down moves by.
    pub page_lines: usize,
    /// The language's highlighting, which also tells comments from code.
    pub syntax: ScriptSyntax,
    /// Built-in names; without them there is no completion.
    pub built_ins: Vec<CompletionItem>,
    pub document_symbols: Option<DocumentSymbolProvider>,
    pub completion: Option<Completion>,
    history: History,
    /// The column Up and Down keep to while they pass shorter lines, in characters.
    goal_column: Option<usize>,
}

impl ScriptBuffer {
    // -----------------------------------------------------------------------------------------------------------------
    // The owner's side
    // -----------------------------------------------------------------------------------------------------------------

    /// Take a script the owner replaced. `restart` forgets everything about the last one; otherwise the author can undo
    /// the replacement like any other change.
    pub fn replace_text(&mut self, text: &str, now: f64, restart: bool) {
        let text = normalized(text);
        if restart {
            self.history = History::default();
            self.selection = Selection::default();
            self.changed = false;
            self.run_requested = false;
        } else {
            let after = clamped(&text, self.selection);
            if let Some(change) = Change::between(&self.text, &text, self.selection, after) {
                self.history.record(change, now, false);
            }
            self.selection = after;
        }
        self.text = text;
        self.revision += 1;
        self.completion = None;
        self.goal_column = None;
    }

    /// Make the text area show the script, and the author's caret in it stand where the buffer has it.
    pub fn sync_field(&mut self, page: &mut PageDocument, field: PageNode) {
        self.field = Some(field);
        if page.value(field) != Some(self.text.as_str()) {
            page.set_value(field, &self.text);
            page.select(AUTHOR, self.selection.anchor, self.selection.caret);
        }
    }

    /// Whether the author is typing in the script.
    pub fn is_focused(&self, page: &PageDocument) -> bool {
        self.field.is_some() && (page.editing(AUTHOR) == self.field)
    }

    /// Follow a caret the mouse moved.
    pub fn follow_caret(&mut self, page: &PageDocument) {
        let Some(at) = page.selection(AUTHOR).filter(|at| Some(at.field) == self.field) else {
            return;
        };
        let selection = Selection {
            anchor: at.anchor,
            caret: at.caret,
        };
        if selection != self.selection {
            self.selection = selection;
            self.history.close();
            self.goal_column = None;
            self.update_completion(false, false);
        }
    }

    /// Put the caret at the start of one-based `line`.
    pub fn go_to_line(&mut self, page: &mut PageDocument, line: usize) {
        let caret = byte_at(&self.text, tools::line_start(&self.text, line));
        self.select(page, Selection::at(caret));
    }

    /// The caret's one-based line and column, in characters.
    pub fn line_and_column(&self) -> (usize, usize) {
        tools::line_and_column(&self.text, character_at(&self.text, self.selection.caret))
    }

    /// Replace the word being completed with the list's item in `row`.
    pub fn accept_completion(&mut self, page: &mut PageDocument, row: usize) {
        let Some(mut completion) = self.completion.take() else {
            return;
        };
        if row >= completion.items.len() {
            return;
        }
        let item = completion.items.swap_remove(row);
        let caret = completion.start + byte_at(&item.insert, item.cursor);
        self.replace(
            page,
            completion.start..self.selection.caret.max(completion.start),
            &item.insert,
            Selection::at(caret),
        );
        self.completion = None;
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Keys
    // -----------------------------------------------------------------------------------------------------------------

    /// Ctrl or Cmd with `key`.
    fn shortcut(&mut self, page: &mut PageDocument, key: &PageKeyEvent<'_>) -> bool {
        let shift = key.mods.shift;
        match (key.key, key.code) {
            ("Enter", _) => self.run_requested = true,
            (" ", _) if key.mods.ctrl && !self.built_ins.is_empty() => self.update_completion(false, true),
            ("[" | "{", _) | (_, "BracketLeft") => self.shift_lines(page, true),
            ("]" | "}", _) | (_, "BracketRight") => self.shift_lines(page, false),
            ("/", _) | (_, "Slash") if self.syntax.line_comment().is_some() => self.toggle_comment(page),
            ("Home", _) if key.mods.ctrl => self.move_caret(page, 0, shift),
            ("End", _) if key.mods.ctrl => self.move_caret(page, self.text.len(), shift),
            ("ArrowUp", _) if key.mods.meta => self.move_caret(page, 0, shift),
            ("ArrowDown", _) if key.mods.meta => self.move_caret(page, self.text.len(), shift),
            _ => match shortcut_letter(key) {
                Some('z') if shift => self.redo(page),
                Some('z') => self.undo(page),
                Some('y') => self.redo(page),
                _ => return false,
            },
        }
        true
    }

    /// What `key` does to an open completion list.
    fn completion_key(&mut self, page: &mut PageDocument, key: &str) -> bool {
        let Some(completion) = &mut self.completion else {
            return false;
        };
        let count = completion.items.len();
        let selected = completion.selected;
        match key {
            "ArrowDown" => completion.selected = (selected + 1) % count,
            "ArrowUp" => completion.selected = (selected + count - 1) % count,
            "Enter" | "Tab" => self.accept_completion(page, selected),
            "Escape" => self.completion = None,
            _ => return false,
        }
        true
    }

    /// Tab: indent the selected lines, or insert an indent at the caret.
    fn indent(&mut self, page: &mut PageDocument) {
        let range = self.selection.range();
        if self.text[range.clone()].contains('\n') {
            self.shift_lines(page, false);
        } else {
            let caret = range.start + INDENT.len();
            self.replace(page, range, INDENT, Selection::at(caret));
        }
    }

    fn insert_line(&mut self, page: &mut PageDocument) {
        let range = self.selection.range();
        let line = tools::newline_with_indent(&self.text, character_at(&self.text, range.start), INDENT);
        let caret = range.start + line.len();
        self.replace(page, range, &line, Selection::at(caret));
    }

    fn shift_lines(&mut self, page: &mut PageDocument, outdent: bool) {
        let (anchor, caret) = self.selected_characters();
        let edit = tools::shift_lines(&self.text, anchor, caret, INDENT, outdent);
        self.apply_line_edit(page, &edit);
    }

    fn toggle_comment(&mut self, page: &mut PageDocument) {
        let Some(prefix) = self.syntax.line_comment() else {
            return;
        };
        let (anchor, caret) = self.selected_characters();
        let edit = tools::toggle_line_comment(&self.text, anchor, caret, prefix);
        self.apply_line_edit(page, &edit);
    }

    fn selected_characters(&self) -> (usize, usize) {
        (character_at(&self.text, self.selection.anchor), character_at(&self.text, self.selection.caret))
    }

    fn apply_line_edit(&mut self, page: &mut PageDocument, edit: &LineEdit) {
        let after = Selection {
            anchor: byte_at(&edit.text, edit.anchor),
            caret: byte_at(&edit.text, edit.cursor),
        };
        match Change::between(&self.text, &edit.text, self.selection, after) {
            Some(change) => {
                let replaced = change.at..(change.at + change.removed.len());
                self.replace(page, replaced, &change.inserted, after);
            }
            None => self.select(page, after),
        }
    }

    fn undo(&mut self, page: &mut PageDocument) {
        if let Some(change) = self.history.undo() {
            self.restore(page, change.at, &change.inserted, &change.removed, change.before);
        }
    }

    fn redo(&mut self, page: &mut PageDocument) {
        if let Some(change) = self.history.redo() {
            self.restore(page, change.at, &change.removed, &change.inserted, change.after);
        }
    }

    /// Put `text` in place of `current` at `at`, as the history has it.
    fn restore(&mut self, page: &mut PageDocument, at: usize, current: &str, text: &str, selection: Selection) {
        write(page, at..(at + current.len()), text, selection);
        self.take_text(page);
    }

    /// Up, Down, and the page keys: move the caret by `lines`, keeping its column where the line is long enough.
    fn move_lines(&mut self, page: &mut PageDocument, lines: isize, extend: bool) {
        let (line, column) = self.line_and_column();
        let goal = *self.goal_column.get_or_insert(column);
        let last = tools::line_count(&self.text);
        let target = line.saturating_add_signed(lines);
        let caret = if target == 0 {
            0
        } else if target > last {
            self.text.len()
        } else {
            byte_at(&self.text, tools::character_at(&self.text, target, goal))
        };
        self.move_caret(page, caret, extend);
        self.goal_column = Some(goal);
    }

    fn move_caret(&mut self, page: &mut PageDocument, caret: usize, extend: bool) {
        let anchor = if extend { self.selection.anchor } else { caret };
        self.select(
            page,
            Selection {
                anchor,
                caret,
            },
        );
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Edits
    // -----------------------------------------------------------------------------------------------------------------

    /// Move the selection, which ends the run of typing.
    fn select(&mut self, page: &mut PageDocument, selection: Selection) {
        page.select(AUTHOR, selection.anchor, selection.caret);
        self.selection = selection;
        self.history.close();
        self.goal_column = None;
        self.completion = None;
        self.reveal = true;
    }

    /// Replace `range` with `text` as one step of the history, leaving `after` selected.
    fn replace(&mut self, page: &mut PageDocument, range: std::ops::Range<usize>, text: &str, after: Selection) {
        let before = self.selection;
        write(page, range, text, after);
        let old = self.take_text(page);
        if let Some(change) = Change::between(&old, &self.text, before, self.selection) {
            self.history.record(change, page.time(), false);
        }
    }

    /// Read the text area back after an edit; returns the text before it.
    fn take_text(&mut self, page: &PageDocument) -> String {
        let text = self.field.and_then(|field| page.value(field)).unwrap_or_default().to_owned();
        let old = std::mem::replace(&mut self.text, text);
        if let Some(at) = page.selection(AUTHOR) {
            self.selection = Selection {
                anchor: at.anchor,
                caret: at.caret,
            };
        }
        self.changed = true;
        self.revision += 1;
        self.completion = None;
        self.goal_column = None;
        self.reveal = true;
        old
    }

    /// Whether the byte at `position` is part of a comment. Comments end with their line.
    fn is_comment(&self, position: usize) -> bool {
        let line_start = self.text[..position].rfind('\n').map_or(0, |line_break| line_break + 1);
        let line = self.text[line_start..].lines().next().unwrap_or_default();
        let tokens = self.syntax.tokenize(line);
        tokens.iter().any(|token| (token.kind == TokenKind::Comment) && token.range.contains(&(position - line_start)))
    }

    /// Open, follow, or close the completion list for the word at the caret. `typed` text and an `explicit` request open
    /// it; a caret that leaves the word closes it.
    fn update_completion(&mut self, typed: bool, explicit: bool) {
        if self.built_ins.is_empty() || !self.selection.is_empty() {
            self.completion = None;
            return;
        }
        let caret = character_at(&self.text, self.selection.caret);
        let (start_character, word) = tools::word_before(&self.text, caret);
        let start = byte_at(&self.text, start_character);
        let same_word = self.completion.as_ref().is_some_and(|completion| completion.start == start);
        let follows = (typed || same_word) && !word.is_empty() && !self.is_comment(start);
        if !(explicit || follows) {
            self.completion = None;
            return;
        }

        let mut items = Vec::new();
        if let Some(provider) = self.document_symbols {
            let declared = ScriptLanguageCatalog {
                id: String::new(),
                symbols: provider(&self.text, start_character),
            };
            items = tools::completion_items(&declared);
        }
        items.extend(self.built_ins.iter().cloned());
        let matches = tools::filter_completions(&items, &word);
        let selected = self.completion.take().filter(|_| same_word).map_or(0, |completion| completion.selected);
        self.completion = (!matches.is_empty()).then(|| Completion {
            start,
            selected: selected.min(matches.len() - 1),
            items: matches.into_iter().map(|index| items[index].clone()).collect(),
        });
    }
}

impl FieldEditor for ScriptBuffer {
    fn key(&mut self, page: &mut PageDocument, key: &PageKeyEvent<'_>) -> bool {
        self.follow_caret(page);
        let shift = key.mods.shift;
        if (key.mods == PageModifiers::NONE) && self.completion_key(page, key.key) {
            return true;
        }
        if key.mods.shortcut() {
            return self.shortcut(page, key);
        }
        if key.mods.alt || key.mods.alt_graph {
            return false;
        }

        let page_lines = self.page_lines.max(1) as isize;
        match key.key {
            "Enter" => self.insert_line(page),
            "Tab" if shift => self.shift_lines(page, true),
            "Tab" => self.indent(page),
            "ArrowUp" => self.move_lines(page, -1, shift),
            "ArrowDown" => self.move_lines(page, 1, shift),
            "PageUp" => self.move_lines(page, -page_lines, shift),
            "PageDown" => self.move_lines(page, page_lines, shift),
            _ => return false,
        }
        true
    }

    fn edited(&mut self, page: &mut PageDocument) {
        let Some(field) = self.field else {
            return;
        };
        if page.value(field) == Some(self.text.as_str()) {
            let before = self.selection;
            self.follow_caret(page);
            self.reveal |= self.selection != before;
            return;
        }

        let before = self.selection;
        // The word stays the one being completed while it grows.
        let completion = self.completion.take();
        let old = self.take_text(page);
        self.completion = completion;
        let Some(mut change) = Change::between(&old, &self.text, before, self.selection) else {
            return;
        };
        // A paste is longer than the one character a key types, and Enter after it should start a line.
        let mut inserted = change.inserted.chars();
        let first = inserted.next().filter(|_| inserted.next().is_none());
        let typed = first.is_some_and(|character| character.is_ascii_alphanumeric() || (character == '_'));

        if change.removed.is_empty() && (change.inserted == BLOCK_END) {
            let bracket = self.selection.caret - BLOCK_END.len();
            let outdent = tools::closing_brace_outdent(&old, character_at(&old, bracket), INDENT);
            if outdent > 0 {
                let after = Selection::at(self.selection.caret - outdent);
                write(page, (bracket - outdent)..bracket, "", after);
                self.take_text(page);
                if let Some(both) = Change::between(&old, &self.text, before, self.selection) {
                    change = both;
                }
            }
        }
        self.history.record(change, page.time(), true);
        self.update_completion(typed, false);
    }
}

/// Write `text` over `range` of the field being typed in, and select `after`.
fn write(page: &mut PageDocument, range: std::ops::Range<usize>, text: &str, after: Selection) {
    page.select(AUTHOR, range.start, range.end);
    page.insert_text(AUTHOR, text);
    page.select(AUTHOR, after.anchor, after.caret);
}

/// `text` as a text area holds it: line breaks are `\n`, and there are no other control characters but tabs.
fn normalized(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    if text.contains(is_dropped) { text.replace(is_dropped, "") } else { text }
}

fn is_dropped(character: char) -> bool {
    character.is_control() && !matches!(character, '\n' | '\t')
}

/// The nearest selection to `selection` that `text` has.
fn clamped(text: &str, selection: Selection) -> Selection {
    let clamp = |at: usize| text.floor_char_boundary(at);
    Selection {
        anchor: clamp(selection.anchor),
        caret: clamp(selection.caret),
    }
}

/// The byte where character `index` starts (the end of the text past the last one).
pub(super) fn byte_at(text: &str, index: usize) -> usize {
    text.char_indices().nth(index).map_or(text.len(), |(byte, _)| byte)
}

/// How many characters come before `byte`.
pub(super) fn character_at(text: &str, byte: usize) -> usize {
    text[..text.floor_char_boundary(byte)].chars().count()
}

/// The Latin letter of a shortcut, from the key's place on layouts that type another script.
fn shortcut_letter(key: &PageKeyEvent<'_>) -> Option<char> {
    let single = |text: &str| {
        let mut characters = text.chars();
        characters.next().filter(|letter| letter.is_ascii_alphabetic() && characters.next().is_none())
    };
    let letter = single(key.key).or_else(|| key.code.strip_prefix("Key").and_then(single))?;
    Some(letter.to_ascii_lowercase())
}
