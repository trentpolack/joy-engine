// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The shared script editor: a text area on the authoring page with catalog-driven syntax highlighting, line numbers
//! with the active line marked, completion while typing and on Ctrl+Space with call insertion, hover documentation for
//! keywords, functions, fields, and inputs, diagnostics underlined and marked in the gutter, Ctrl/Cmd+Enter to run, an
//! undo history of its own, and VS Code-style line editing.
//!
//! The owner keeps the script's text and lends it to [`ScriptEditor::show`] every frame. `buffer` holds the script while
//! it is edited and decides what keys do; this module builds what the author sees.

mod buffer;
mod history;

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use joy_core::scripting::{
    ScriptLanguageCatalog,
    ScriptLanguageSymbol,
    ScriptSymbolKind,
};
use joy_game_ui::{
    PageFocusFrom,
    PageNode,
    PageTextRange,
    PageUi,
    PageUser,
    SharedFieldEditor,
};

pub use self::buffer::DocumentSymbolProvider;
use self::buffer::{
    Completion,
    ScriptBuffer,
    byte_at,
    character_at,
};
use crate::page::{
    self,
    PageFields,
};
use crate::script_language_tools::{
    self as tools,
    DiagnosticSeverity,
    ScriptDiagnostic,
    ScriptSyntax,
    TokenKind,
};

const AUTHOR: PageUser = PageUser::FIRST;

// ---------------------------------------------------------------------------------------------------------------------
// Measurements, in logical pixels
// ---------------------------------------------------------------------------------------------------------------------

/// Script font size. Keep code denser than body copy so the editor reads as a workstation, not a form.
const FONT_SIZE: f32 = 12.0;

/// Every line's height, whatever it holds, so a line's place follows from its number.
const LINE_HEIGHT: f32 = 20.0;

/// How far JetBrains Mono's characters advance.
const CHARACTER_WIDTH: f32 = FONT_SIZE * 0.6;

/// Columns between tab stops.
const TAB_COLUMNS: usize = 4;

/// The space around the text, and the gutter's around its numbers.
const PADDING_TOP: f32 = 12.0;
const PADDING_LEFT: f32 = 8.0;
const GUTTER_PADDING: f32 = 18.0;
const MINIMUM_GUTTER_WIDTH: f32 = 36.0;

/// Lines and columns kept in view around the caret.
const REVEAL_LINES: f32 = 1.0;
const REVEAL_COLUMNS: f32 = 4.0;

/// A completion row's height, and how many show before the list scrolls.
const COMPLETION_ROW_HEIGHT: f32 = 22.0;
const COMPLETION_ROWS: usize = 8;

/// The room a popup wants below its line; with less, it opens above when there is more there.
const POPUP_ROOM: f32 = 280.0;
const POPUP_GAP: f32 = 3.0;

/// How long the pointer rests on a word before its documentation shows, in seconds.
const HOVER_SECONDS: f64 = 0.35;

/// How long documentation waits after the view scrolled, in seconds, so popups never flicker over lines sliding past.
const SCROLL_SETTLE_SECONDS: f64 = 0.25;

// ---------------------------------------------------------------------------------------------------------------------
// Names shared with the style sheet
// ---------------------------------------------------------------------------------------------------------------------

const ERROR_HIGHLIGHT: &str = "script-error";
const WARNING_HIGHLIGHT: &str = "script-warning";

/// Every `::highlight()` the style sheet colors scripts with.
pub(crate) const HIGHLIGHTS: [&str; 9] = [
    "script-comment",
    "script-function",
    "script-number",
    "script-keyword",
    "script-parameter",
    "script-operator",
    "script-invalid",
    ERROR_HIGHLIGHT,
    WARNING_HIGHLIGHT,
];

/// The stretches of one script that each of [`HIGHLIGHTS`] colors, in that order.
pub(crate) type ScriptHighlights = [Vec<PageTextRange>; HIGHLIGHTS.len()];

/// What the editor did this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptEditorResponse {
    /// Whether the author changed the text.
    pub changed: bool,
    /// Ctrl/Cmd+Enter was pressed to run the script.
    pub run_requested: bool,
    /// The author is typing in the script.
    pub focused: bool,
    /// One-based cursor line.
    pub line: usize,
    /// One-based cursor column, in characters.
    pub column: usize,
    /// Number of lines.
    pub line_count: usize,
}

impl ScriptEditorResponse {
    /// The status line text, such as `Ln 3, Col 7 · 12 lines`.
    pub fn status_text(&self) -> String {
        format!(
            "Ln {}, Col {} · {} {}",
            self.line,
            self.column,
            self.line_count,
            if self.line_count == 1 { "line" } else { "lines" }
        )
    }
}

/// A code editor for one script.
#[derive(Debug)]
pub struct ScriptEditor {
    catalog: Option<ScriptLanguageCatalog>,
    diagnostics: Vec<ScriptDiagnostic>,
    /// The script, shared with the page, which gives it the author's input.
    buffer: Rc<RefCell<ScriptBuffer>>,
    /// The owner's text when last seen, to tell when the owner replaced it.
    source: Option<String>,
    pending_line: Option<usize>,
    focus_requested: bool,
    highlights: Option<CachedHighlights>,
    /// The scrolling element, and how far it is scrolled, which outlives the element.
    view: Option<PageNode>,
    scroll: (f32, f32),
    scrolled_at: f64,
    /// Frames left to scroll the caret into view: what a new line adds can be scrolled to only once it is laid out.
    reveal_frames: u8,
    hover: Option<Hover>,
    /// The page's gutter numbers, and how many lines they are for.
    numbers: String,
    numbered_lines: usize,
}

/// Highlights, and the text and the node holding it that they were made for.
#[derive(Debug)]
struct CachedHighlights {
    revision: u64,
    node: Option<PageNode>,
    ranges: Rc<ScriptHighlights>,
}

/// What the pointer rests on.
#[derive(Clone, Debug, PartialEq)]
struct Hover {
    /// What is there, in bytes of the text, and the line it is on.
    range: Range<usize>,
    line: usize,
    /// When the pointer got there, in the page's seconds.
    since: f64,
    content: HoverContent,
}

#[derive(Clone, Debug, PartialEq)]
enum HoverContent {
    Diagnostic(String),
    Symbol(ScriptLanguageSymbol),
}

/// Where a script is on the page, in logical pixels.
#[derive(Clone, Copy, Debug)]
struct Geometry {
    /// The scrolling element's rectangle.
    view: egui::Rect,
    /// The page's size.
    page: egui::Vec2,
    gutter: f32,
    scroll: (f32, f32),
}

impl ScriptEditor {
    /// An editor highlighting with `syntax`. Keep one for each script: it holds the author's caret, scrolling, and undo
    /// history.
    pub fn new(syntax: ScriptSyntax) -> Self {
        let mut editor = Self {
            catalog: None,
            diagnostics: Vec::new(),
            buffer: Rc::default(),
            source: None,
            pending_line: None,
            focus_requested: false,
            highlights: None,
            view: None,
            scroll: (0.0, 0.0),
            scrolled_at: f64::NEG_INFINITY,
            reveal_frames: 0,
            hover: None,
            numbers: String::new(),
            numbered_lines: 0,
        };
        editor.set_syntax(syntax);
        editor
    }

    /// Enable completion and hover documentation from `catalog` (FORM or JOYFX).
    pub fn with_catalog(mut self, catalog: ScriptLanguageCatalog) -> Self {
        self.buffer.borrow_mut().built_ins = tools::completion_items(&catalog);
        self.catalog = Some(catalog);
        self
    }

    /// Also complete and describe the names the script itself declares, ranked before built-ins. Requires a catalog.
    pub fn with_document_symbols(self, provider: DocumentSymbolProvider) -> Self {
        self.buffer.borrow_mut().document_symbols = Some(provider);
        self
    }

    /// Replace the highlighting rules, for example when an effect's parameter names change.
    pub fn set_syntax(&mut self, syntax: ScriptSyntax) {
        self.buffer.borrow_mut().syntax = syntax;
        self.highlights = None;
    }

    /// Show these diagnostics (replacing earlier ones); an empty list clears them.
    pub fn set_diagnostics(&mut self, diagnostics: Vec<ScriptDiagnostic>) {
        if self.diagnostics != diagnostics {
            self.diagnostics = diagnostics;
            self.highlights = None;
            self.hover = None;
        }
    }

    /// The diagnostics shown.
    pub fn diagnostics(&self) -> &[ScriptDiagnostic] {
        &self.diagnostics
    }

    /// Move the cursor to the start of one-based `line`, focus the editor, and scroll the line into view next frame.
    pub fn go_to_line(&mut self, line: usize) {
        self.pending_line = Some(line.max(1));
        self.focus_requested = true;
    }

    /// Focus the editor next frame.
    pub fn request_focus(&mut self) {
        self.focus_requested = true;
    }

    /// Start a new undo history with the cursor at the start, for a document or emitter switch.
    pub fn reset_history(&mut self) {
        self.source = None;
    }

    /// Whether the completion list is open.
    pub fn completion_open(&self) -> bool {
        self.buffer.borrow().completion.is_some()
    }

    /// Labels of the completion list as shown, best first.
    pub fn completion_labels(&self) -> Vec<String> {
        let buffer = self.buffer.borrow();
        let items = buffer.completion.iter().flat_map(|completion| &completion.items);
        items.map(|item| item.label.clone()).collect()
    }

    /// Build the editor for `text`, filling its parent, and apply the author's edits. `name` is the text area's DOM id.
    pub fn show(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        name: &str,
        text: &mut String,
    ) -> ScriptEditorResponse {
        let now = ui.document().time();
        self.take_owner_text(text, now);
        let line_count = self.number_lines();
        let gutter = gutter_width(line_count);
        let columns = self.longest_line();

        // Elements. Sizes are set here rather than left to the text, so the view can scroll to a line before the page
        // is laid out with it.
        // Editors that take turns in one place have elements of their own, so each keeps its scrolling.
        let identity = Rc::as_ptr(&self.buffer) as usize;
        let (frame, (view, gutter_node, field)) =
            ui.class("joy-script").id(("script", identity)).element("div", |ui| {
                let (view, (gutter_node, field)) = ui.class("joy-script-view").id("view").element("div", |ui| {
                    let height = (line_count as f32 * LINE_HEIGHT) + (PADDING_TOP * 2.0);
                    let width = gutter + (columns as f32 * CHARACTER_WIDTH) + (PADDING_LEFT * 2.0) + CHARACTER_WIDTH;
                    ui.style(&format!(
                    "height: {height}px; min-width: {width}px; font-size: {FONT_SIZE}px; line-height: {LINE_HEIGHT}px; \
                     tab-size: {TAB_COLUMNS}"
                ));
                    let (_, parts) = ui.class("joy-script-body").id("body").element("div", |ui| {
                        let gutter_node = self.build_gutter(ui, gutter);
                        let (active, ()) = ui.class("joy-script-active").id("active").element("div", |_| {});
                        self.place_line(ui, active.node());
                        ui.style(&format!("padding: {PADDING_TOP}px {PADDING_LEFT}px"));
                        let (field, ()) = page::element(ui, "textarea", "joy-script-text", name, |_| {});
                        (gutter_node, field.node())
                    });
                    parts
                });
                (view.node(), gutter_node, field)
            });
        page::set_attribute(ui, field, "aria-label", Some("Script"));
        page::set_attribute(ui, field, "spellcheck", Some("false"));

        self.take_input(ui, field);
        let geometry = self.scroll_view(ui, view, gutter);
        // The line numbers stay at the left while the text scrolls sideways under them.
        ui.document().set_translate(gutter_node, Some((self.scroll.0, 0.0)));
        self.build_popups(ui, fields, frame.node(), geometry);
        fields.extend_field(field, Rc::clone(&self.buffer) as SharedFieldEditor);
        fields.highlight_script(self.highlight(ui, field));

        self.report(ui, text, line_count)
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Text and input
    // -----------------------------------------------------------------------------------------------------------------

    /// Take the owner's text when it is not what the editor last saw there.
    fn take_owner_text(&mut self, text: &str, now: f64) {
        if self.source.as_deref() == Some(text) {
            return;
        }
        let restart = self.source.is_none();
        self.buffer.borrow_mut().replace_text(text, now, restart);
        self.source = Some(text.to_owned());
        if restart {
            self.scroll = (0.0, 0.0);
            self.view = None;
            self.hover = None;
        }
    }

    /// Catch up with the author's mouse, and carry out what the application asked of the editor.
    fn take_input(&mut self, ui: &mut PageUi<'_>, field: PageNode) {
        let document = ui.document();
        let mut buffer = self.buffer.borrow_mut();
        buffer.sync_field(document, field);
        if self.focus_requested {
            self.focus_requested = !focus(document, &mut buffer, field);
        }
        if !self.focus_requested
            && let Some(line) = self.pending_line.take()
        {
            buffer.go_to_line(document, line);
        }
        buffer.follow_caret(document);
        if std::mem::take(&mut buffer.reveal) {
            self.reveal_frames = 2;
            self.hover = None;
        }
    }

    /// Give the owner what the author did.
    fn report(&mut self, ui: &mut PageUi<'_>, text: &mut String, line_count: usize) -> ScriptEditorResponse {
        let mut buffer = self.buffer.borrow_mut();
        let changed = std::mem::take(&mut buffer.changed);
        if changed {
            // A file keeps its own line endings.
            *text = if text.contains("\r\n") { buffer.text.replace('\n', "\r\n") } else { buffer.text.clone() };
            self.source = Some(text.clone());
        }
        let (line, column) = buffer.line_and_column();
        ScriptEditorResponse {
            changed,
            run_requested: std::mem::take(&mut buffer.run_requested),
            focused: buffer.is_focused(ui.document()),
            line,
            column,
            line_count,
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Lines
    // -----------------------------------------------------------------------------------------------------------------

    /// Bring the gutter's numbers up to date; returns how many lines there are.
    fn number_lines(&mut self) -> usize {
        let count = tools::line_count(&self.buffer.borrow().text);
        if self.numbered_lines != count {
            self.numbered_lines = count;
            self.numbers = (1..=count).map(|line| line.to_string()).collect::<Vec<_>>().join("\n");
        }
        count
    }

    fn longest_line(&self) -> usize {
        self.buffer.borrow().text.split('\n').map(columns_in).max().unwrap_or_default()
    }

    /// The line numbers, the active one marked, and a mark beside each line with a diagnostic.
    fn build_gutter(&mut self, ui: &mut PageUi<'_>, width: f32) -> PageNode {
        ui.style(&format!("width: {width}px; padding: {PADDING_TOP}px 10px {PADDING_TOP}px 0"));
        let (gutter, ()) = ui.class("joy-script-gutter").id("gutter").element("div", |ui| {
            ui.class("joy-script-numbers").id("numbers").text(&self.numbers);
            let (line, _) = self.buffer.borrow().line_and_column();
            let current = ui.class("joy-script-number").id("current").text(line.to_string());
            self.place_line(ui, current.node());
            for (index, diagnostic) in self.diagnostics.iter().enumerate() {
                let warning = diagnostic.severity == DiagnosticSeverity::Warning;
                ui.class(if warning { "joy-script-mark warning" } else { "joy-script-mark" });
                let top = line_top(diagnostic.line.clamp(1, self.numbered_lines));
                ui.style(&format!("top: {top}px; height: {LINE_HEIGHT}px"));
                ui.id(("mark", index)).element("i", |_| {});
            }
        });
        gutter.node()
    }

    /// Move `node` to the active line, without laying the page out again.
    fn place_line(&self, ui: &mut PageUi<'_>, node: PageNode) {
        let (line, _) = self.buffer.borrow().line_and_column();
        ui.document().set_translate(node, Some((0.0, line_top(line))));
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Scrolling
    // -----------------------------------------------------------------------------------------------------------------

    /// Scroll to the caret after it moved, and keep the view where it was when its element is new.
    fn scroll_view(&mut self, ui: &mut PageUi<'_>, view: PageNode, gutter: f32) -> Option<Geometry> {
        let rect = page::drawn_rect(ui, view)?;
        let page = page::page_size(ui)?;
        let document = ui.document();
        document.scroll_range(view)?;

        if self.view == Some(view) {
            let scroll = document.scroll_offset(view);
            if scroll != self.scroll {
                self.scroll = scroll;
                self.scrolled_at = document.time();
            }
        } else {
            self.view = Some(view);
            document.scroll_to(view, self.scroll);
        }

        if self.reveal_frames > 0 {
            self.reveal_frames -= 1;
            let target = self.scroll_to_caret(rect.size(), gutter);
            document.scroll_to(view, target);
            self.scroll = document.scroll_offset(view);
        }
        self.buffer.borrow_mut().page_lines = ((rect.height() / LINE_HEIGHT) as usize).saturating_sub(1);
        Some(Geometry {
            view: rect,
            page,
            gutter,
            scroll: self.scroll,
        })
    }

    /// Where a view of `size` scrolls to show the caret: no further than it must, or to the middle from far away.
    fn scroll_to_caret(&self, size: egui::Vec2, gutter: f32) -> (f32, f32) {
        let buffer = self.buffer.borrow();
        let (line, _) = buffer.line_and_column();
        let (x, y) = (column_x(&buffer.text, buffer.selection.caret), line_top(line));
        let (left, top) = self.scroll;

        let margin = LINE_HEIGHT * REVEAL_LINES;
        let (highest, lowest) = ((y + LINE_HEIGHT + margin) - size.y, y - margin);
        let far = (top > (lowest + size.y)) || (top < (highest - size.y));
        let top = if far { y - ((size.y - LINE_HEIGHT) * 0.5) } else { top.max(highest).min(lowest) };

        let margin = CHARACTER_WIDTH * REVEAL_COLUMNS;
        let width = size.x - gutter;
        let left = left.max((x + PADDING_LEFT + margin) - width).min(x - margin);
        (left.max(0.0), top.max(0.0))
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Highlighting
    // -----------------------------------------------------------------------------------------------------------------

    /// What the style sheet colors, made again only after the text, the rules, or the diagnostics changed.
    fn highlight(&mut self, ui: &mut PageUi<'_>, field: PageNode) -> Rc<ScriptHighlights> {
        let buffer = self.buffer.borrow();
        // A new text area has no text until the page has laid it out.
        let node = text_node(ui, field, &buffer.text);
        if let Some(cached) = &self.highlights
            && (cached.revision, cached.node) == (buffer.revision, node)
        {
            return Rc::clone(&cached.ranges);
        }

        let mut ranges = ScriptHighlights::default();
        if let Some(node) = node {
            for token in buffer.syntax.tokenize(&buffer.text) {
                if let Some(highlight) = token_highlight(token.kind) {
                    ranges[highlight].push(PageTextRange::new(node, token.range));
                }
            }
            for diagnostic in &self.diagnostics {
                let name = match diagnostic.severity {
                    DiagnosticSeverity::Error => ERROR_HIGHLIGHT,
                    DiagnosticSeverity::Warning => WARNING_HIGHLIGHT,
                };
                let highlight = HIGHLIGHTS.iter().position(|known| *known == name);
                let range = underlined(&buffer.text, diagnostic);
                if let Some(highlight) = highlight.filter(|_| !range.is_empty()) {
                    ranges[highlight].push(PageTextRange::new(node, range));
                }
            }
        }
        let ranges = Rc::new(ranges);
        self.highlights = Some(CachedHighlights {
            revision: buffer.revision,
            node,
            ranges: Rc::clone(&ranges),
        });
        ranges
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Popups
    // -----------------------------------------------------------------------------------------------------------------

    /// The completion list, or what the pointer rests on.
    fn build_popups(&mut self, ui: &mut PageUi<'_>, fields: &PageFields, frame: PageNode, geometry: Option<Geometry>) {
        let Some(geometry) = geometry else {
            return;
        };
        ui.class("joy-script-popups").id(("script-popups", frame)).element("div", |ui| {
            let completion = self.buffer.borrow().completion.clone();
            match completion {
                Some(completion) => {
                    self.hover = None;
                    self.completion_list(ui, fields, &completion, geometry);
                }
                None => self.documentation(ui, geometry),
            }
        });
    }

    fn completion_list(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &PageFields,
        completion: &Completion,
        geometry: Geometry,
    ) {
        let mut buffer = self.buffer.borrow_mut();
        ui.style(&geometry.popup_style(&buffer.text, completion.start));
        let mut pressed = None;
        ui.class("joy-script-completion").id("completion").element("div", |ui| {
            let height = COMPLETION_ROW_HEIGHT * completion.items.len().min(COMPLETION_ROWS) as f32;
            ui.style(&format!("height: {height}px"));
            let (list, ()) = ui.class("joy-script-options").id("options").element("div", |ui| {
                for (row, item) in completion.items.iter().enumerate() {
                    let selected = row == completion.selected;
                    ui.class(if selected { "joy-script-option selected" } else { "joy-script-option" });
                    ui.style(&format!("height: {COMPLETION_ROW_HEIGHT}px"));
                    let (option, ()) = ui.id(row).element("div", |ui| {
                        ui.class(&format!("joy-script-kind {}", kind_class(item.kind))).text(kind_badge(item.kind));
                        ui.class("joy-script-option-label").text(&item.label);
                        ui.class("joy-script-option-detail").text(&item.detail);
                    });
                    // Chosen on the press, before the list would close with the script losing the keyboard to it.
                    if fields.is_pressed(ui, option.node()) {
                        pressed = Some(row);
                    }
                }
            });
            keep_row_visible(ui, list.node(), completion.selected, height);
            let documentation = &completion.items[completion.selected].documentation;
            if !documentation.is_empty() {
                ui.class("joy-script-option-documentation").id("documentation").text(documentation);
            }
        });

        let document = ui.document();
        if let (Some(row), Some(field)) = (pressed, buffer.field) {
            focus(document, &mut buffer, field);
            buffer.accept_completion(document, row);
        } else if !buffer.is_focused(document) {
            buffer.completion = None;
        }
    }

    /// Documentation for the word, or the message of the diagnostic, that the pointer has rested on.
    fn documentation(&mut self, ui: &mut PageUi<'_>, geometry: Geometry) {
        let now = ui.document().time();
        let hovered = self.hovered(ui, geometry, now);
        let same = |last: &Hover| {
            hovered.as_ref().is_some_and(|new| (&new.range, &new.content) == (&last.range, &last.content))
        };
        if !self.hover.as_ref().is_some_and(same) {
            self.hover = hovered;
        }
        let Some(hover) = self.hover.as_ref().filter(|hover| (now - hover.since) >= HOVER_SECONDS) else {
            return;
        };

        ui.style(&geometry.popup_style(&self.buffer.borrow().text, hover.range.start));
        ui.class("joy-script-documentation").id("hover").element("div", |ui| match &hover.content {
            HoverContent::Diagnostic(message) => {
                ui.class("joy-script-message").text(message);
            }
            HoverContent::Symbol(symbol) => {
                ui.class("joy-script-signature").text(tools::symbol_heading(symbol));
                ui.class("joy-script-symbol-kind").text(kind_label(symbol.kind));
                ui.class("joy-script-symbol-text").text(&symbol.documentation);
            }
        });
    }

    /// What is under the pointer; diagnostics come before the words they are about.
    fn hovered(&self, ui: &mut PageUi<'_>, geometry: Geometry, now: f64) -> Option<Hover> {
        if (now - self.scrolled_at) < SCROLL_SETTLE_SECONDS {
            return None;
        }
        let buffer = self.buffer.borrow();
        let field = buffer.field?;
        let pointer = ui.document().pointer(AUTHOR)?;
        let point = egui::pos2(pointer.x, pointer.y);
        if !geometry.view.contains(point) || !is_over_script(ui, self.view?) {
            return None;
        }

        let inside = point - geometry.view.min;
        let line = ((inside.y + geometry.scroll.1 - PADDING_TOP) / LINE_HEIGHT).floor();
        if (line < 0.0) || (line as usize >= self.numbered_lines) {
            return None;
        }
        let line = line as usize + 1;
        let hover = |range: Range<usize>, content: HoverContent| Hover {
            range,
            line,
            since: now,
            content,
        };
        let message = |diagnostic: &ScriptDiagnostic| {
            let (line, column) = (diagnostic.line, diagnostic.column);
            HoverContent::Diagnostic(format!("Line {line}, column {column}: {}", diagnostic.message))
        };

        let mut on_line = self.diagnostics.iter().filter(|diagnostic| diagnostic.line == line);
        if inside.x < geometry.gutter {
            return on_line.next().map(|diagnostic| hover(underlined(&buffer.text, diagnostic), message(diagnostic)));
        }

        let x = (inside.x + geometry.scroll.0) - geometry.gutter - PADDING_LEFT;
        let at = byte_at_x(&buffer.text, line, x)?;
        let marked = on_line.find(|diagnostic| underlined(&buffer.text, diagnostic).contains(&at));
        if let Some(diagnostic) = marked {
            return Some(hover(underlined(&buffer.text, diagnostic), message(diagnostic)));
        }
        let catalog = self.catalog.as_ref()?;
        let index = character_at(&buffer.text, at);
        let (characters, word) = tools::word_at(&buffer.text, index)?;
        let range = byte_at(&buffer.text, characters.start)..byte_at(&buffer.text, characters.end);
        // The line's layout decides, for characters wider than the code font's.
        let node = text_node(ui, field, &buffer.text)?;
        let drawn = ui.document().text_rects(&PageTextRange::new(node, range.clone()));
        if !drawn.iter().any(|rect| (rect.x..(rect.x + rect.w)).contains(&point.x)) {
            return None;
        }
        let declared = buffer
            .document_symbols
            .and_then(|provider| provider(&buffer.text, index).into_iter().find(|symbol| symbol.name == word));
        let symbol = declared.or_else(|| catalog.symbol(&word).cloned())?;
        Some(hover(range, HoverContent::Symbol(symbol)))
    }
}

impl Geometry {
    /// Places a popup at the text at byte `at`: below its line, or above when there is more room.
    fn popup_style(&self, text: &str, at: usize) -> String {
        let (line, _) = tools::line_and_column(text, character_at(text, at));
        let x = self.view.min.x + self.gutter + PADDING_LEFT + column_x(text, at) - self.scroll.0;
        let top = self.view.min.y + line_top(line) - self.scroll.1;
        let bottom = top + LINE_HEIGHT;
        let left = x.max(self.view.min.x).round();
        let (above, below) = (top, self.page.y - bottom);
        if (below < POPUP_ROOM) && (above > below) {
            format!("left: {left}px; bottom: {}px", (self.page.y - top + POPUP_GAP).round())
        } else {
            format!("left: {left}px; top: {}px", (bottom + POPUP_GAP).round())
        }
    }
}

/// Give the script the keyboard, with the caret where the author left it. Returns whether the page let it.
fn focus(document: &mut joy_game_ui::PageDocument, buffer: &mut ScriptBuffer, field: PageNode) -> bool {
    let selection = buffer.selection;
    document.focus(AUTHOR, Some(field), PageFocusFrom::Script);
    document.select(AUTHOR, selection.anchor, selection.caret);
    buffer.is_focused(document)
}

/// Scroll the completion list so `row` shows in its `height`.
fn keep_row_visible(ui: &mut PageUi<'_>, list: PageNode, row: usize, height: f32) {
    let document = ui.document();
    let top = COMPLETION_ROW_HEIGHT * row as f32;
    let (_, scroll) = document.scroll_offset(list);
    let target = scroll.max(top + COMPLETION_ROW_HEIGHT - height).min(top);
    // Only the keys move the row, so the wheel can look around the list until they do.
    if target != scroll && document.attr(list, SHOWN_ROW) != Some(&row.to_string()) {
        document.scroll_to(list, (0.0, target));
    }
    page::set_attribute(ui, list, SHOWN_ROW, Some(&row.to_string()));
}

/// The completion row last scrolled to.
const SHOWN_ROW: &str = "data-row";

/// Whether the pointer is on something in `view`, and not on a popup or dialog over it.
fn is_over_script(ui: &mut PageUi<'_>, view: PageNode) -> bool {
    let document = ui.document();
    let mut at = document.hovered(AUTHOR);
    while let Some(node) = at {
        if node == view {
            return true;
        }
        at = document.tree().get(node).and_then(|node| node.parent());
    }
    false
}

/// The node holding the text that text area `field` shows, when it is `text`: what highlights are ranges of.
fn text_node(ui: &mut PageUi<'_>, field: PageNode, text: &str) -> Option<PageNode> {
    if text.is_empty() {
        return None;
    }
    let tree = ui.document().tree();
    tree.descendants(field).find(|node| tree.get(*node).and_then(|node| node.text()) == Some(text))
}

/// Where one-based `line` starts, from the top of the script.
fn line_top(line: usize) -> f32 {
    PADDING_TOP + (line.saturating_sub(1) as f32 * LINE_HEIGHT)
}

fn gutter_width(lines: usize) -> f32 {
    let digits = lines.to_string().len().max(2) as f32;
    ((digits * CHARACTER_WIDTH) + GUTTER_PADDING).max(MINIMUM_GUTTER_WIDTH)
}

/// The column after `character`, which starts in `column`.
fn next_column(column: usize, character: char) -> usize {
    if character == '\t' { (column / TAB_COLUMNS + 1) * TAB_COLUMNS } else { column + 1 }
}

fn columns_in(line: &str) -> usize {
    line.chars().fold(0, next_column)
}

/// How far from the start of its line byte `at` is.
fn column_x(text: &str, at: usize) -> f32 {
    let before = &text[..text.floor_char_boundary(at)];
    let start = before.rfind('\n').map_or(0, |end| end + 1);
    columns_in(&before[start..]) as f32 * CHARACTER_WIDTH
}

/// The byte of the character drawn `x` from the start of one-based `line`; `None` past its end.
fn byte_at_x(text: &str, line: usize, x: f32) -> Option<usize> {
    let content = text.split('\n').nth(line - 1)?;
    let start = content.as_ptr() as usize - text.as_ptr() as usize;
    let mut column = 0;
    for (offset, character) in content.char_indices() {
        column = next_column(column, character);
        if x < (column as f32 * CHARACTER_WIDTH) {
            return (x >= 0.0).then_some(start + offset);
        }
    }
    None
}

/// The bytes to underline for `diagnostic`: its word, or the last character of a line it is at the end of.
fn underlined(text: &str, diagnostic: &ScriptDiagnostic) -> Range<usize> {
    let characters = diagnostic.character_range(text);
    let range = byte_at(text, characters.start)..byte_at(text, characters.end);
    if !text[range.clone()].trim().is_empty() {
        return range;
    }
    let line = text[..range.start].rfind('\n').map_or(0, |end| end + 1);
    let content = text[line..range.start].trim_end();
    let last = content.char_indices().next_back().map_or(0, |(offset, _)| offset);
    (line + last)..(line + content.len())
}

/// The place in [`HIGHLIGHTS`] of what colors a token, if anything does.
fn token_highlight(kind: TokenKind) -> Option<usize> {
    let name = match kind {
        TokenKind::Comment => "script-comment",
        TokenKind::String | TokenKind::Function => "script-function",
        TokenKind::Number => "script-number",
        TokenKind::Keyword | TokenKind::Boolean => "script-keyword",
        TokenKind::Parameter => "script-parameter",
        TokenKind::Operator => "script-operator",
        TokenKind::Invalid => "script-invalid",
        TokenKind::Whitespace | TokenKind::Property | TokenKind::Variable => return None,
    };
    HIGHLIGHTS.iter().position(|known| *known == name)
}

fn kind_badge(kind: ScriptSymbolKind) -> &'static str {
    match kind {
        ScriptSymbolKind::Keyword => "K",
        ScriptSymbolKind::Function => "ƒ",
        ScriptSymbolKind::Variable => "V",
        ScriptSymbolKind::Property => "P",
    }
}

fn kind_label(kind: ScriptSymbolKind) -> &'static str {
    match kind {
        ScriptSymbolKind::Keyword => "keyword",
        ScriptSymbolKind::Function => "function",
        ScriptSymbolKind::Variable => "read-only input",
        ScriptSymbolKind::Property => "writable field",
    }
}

fn kind_class(kind: ScriptSymbolKind) -> &'static str {
    match kind {
        ScriptSymbolKind::Keyword => "keyword",
        ScriptSymbolKind::Function => "function",
        ScriptSymbolKind::Variable => "variable",
        ScriptSymbolKind::Property => "property",
    }
}

#[cfg(test)]
#[path = "script_editor.test.rs"]
mod tests;
