// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for `src/script_editor/`: typing, commands, and history on a page laid out without a renderer.

use joy_core::math::Vec2;
use joy_game_ui::PageModifiers;

use super::*;
use crate::page::EditorPage;

const WINDOW: Vec2 = Vec2::new(640.0, 360.0);
const FIELD: &str = "test-script";

const PLAIN: PageModifiers = PageModifiers::NONE;
const SHIFT: PageModifiers = PageModifiers::NONE.with_shift(true);
const CONTROL: PageModifiers = PageModifiers::NONE.with_ctrl(true);

struct Harness {
    page: EditorPage,
    editor: ScriptEditor,
    text: String,
    time: f64,
}

impl Harness {
    fn new(editor: ScriptEditor, text: &str) -> Self {
        let mut harness = Self {
            page: EditorPage::new(&[]),
            editor,
            text: text.to_owned(),
            time: 0.0,
        };
        harness.frame();
        harness
    }

    fn form(text: &str) -> Self {
        let editor = ScriptEditor::new(ScriptSyntax::form()).with_catalog(joy_form::form_language_catalog());
        Self::new(editor, text)
    }

    fn frame(&mut self) -> ScriptEditorResponse {
        self.time += 1.0 / 60.0;
        self.page.page().begin_frame(self.time);
        let (editor, text) = (&mut self.editor, &mut self.text);
        let response = self.page.build(|ui, fields| editor.show(ui, fields, FIELD, text));
        self.page.page().layout(WINDOW);
        response
    }

    fn press(&mut self, key: &str, modifiers: PageModifiers) -> ScriptEditorResponse {
        self.page.page().press_key(key, modifiers);
        self.frame()
    }

    fn write(&mut self, text: &str) -> ScriptEditorResponse {
        self.page.page().type_text(text);
        self.frame()
    }

    fn click(&mut self, point: Vec2) {
        self.page.page().pointer_move(point);
        self.page.page().pointer_press(point);
        self.page.page().pointer_release(point);
    }

    /// Whether the text on the page has its colors.
    fn is_colored(&self) -> bool {
        self.editor.highlights.as_ref().is_some_and(|cached| cached.ranges.iter().any(|(_, ranges)| !ranges.is_empty()))
    }

    fn go_to_line(&mut self, line: usize) {
        self.editor.go_to_line(line);
        self.frame();
    }
}

#[test]
fn typing_opens_completion_and_functions_insert_calls_with_the_cursor_inside() {
    let catalog = joy_fx::particle_language_catalog();
    let symbols = catalog.symbols.len();
    let editor = ScriptEditor::new(ScriptSyntax::particle()).with_catalog(catalog);
    let mut harness = Harness::new(editor, "size = ");

    // The blank body below a short script still takes the keyboard.
    harness.click(Vec2::new(200.0, 340.0));
    assert!(harness.frame().focused);
    harness.press("End", PLAIN);
    assert!(harness.is_colored());
    harness.write("s");
    harness.write("m");
    assert!(harness.is_colored(), "colors stay while typing");
    assert!(harness.editor.completion_open(), "typing a word opens completion");
    assert_eq!(harness.editor.completion_labels()[0], "smoothstep");

    let accepted = harness.press("Enter", PLAIN);
    assert!(accepted.changed);
    assert_eq!(harness.text, "size = smoothstep()");
    assert_eq!(accepted.column, 19, "the cursor sits between the parentheses");
    assert!(!harness.editor.completion_open());

    // Ctrl+Space opens the full list without a prefix; Escape closes it.
    harness.press(" ", CONTROL);
    assert_eq!(harness.editor.completion_labels().len(), symbols);
    harness.press("Escape", PLAIN);
    assert!(!harness.editor.completion_open());
    assert_eq!(harness.text, "size = smoothstep()", "requests and dismissals never edit");

    // A press on the list accepts that row, and the script keeps the keyboard.
    harness.press(" ", CONTROL);
    let word = harness.editor.completion_labels()[1].clone();
    let field = harness.page.rect(FIELD).unwrap();
    let caret = field.min.x + PADDING_LEFT + (18.0 * CHARACTER_WIDTH);
    let row = field.min.y + PADDING_TOP + LINE_HEIGHT + POPUP_GAP + (COMPLETION_ROW_HEIGHT * 1.5);
    harness.click(Vec2::new(caret + 40.0, row));
    let clicked = harness.frame();
    assert!(clicked.changed && clicked.focused);
    assert!(harness.text.starts_with(&format!("size = smoothstep({word}")), "{}", harness.text);
}

#[test]
fn pasted_text_and_comments_leave_enter_alone() {
    let mut harness = Harness::form("");
    harness.editor.request_focus();
    harness.frame();

    harness.page.page().paste("box");
    harness.frame();
    assert!(!harness.editor.completion_open(), "a paste does not open completion");
    for key in [" ", "#", " ", "b", "o"] {
        harness.write(key);
    }
    assert!(!harness.editor.completion_open(), "nor does a comment");
    harness.press("Enter", PLAIN);
    assert_eq!(harness.text, "box # bo\n");
    harness.write("b");
    assert!(harness.editor.completion_open());
}

#[test]
fn run_shortcut_go_to_line_and_status() {
    let mut harness = Harness::form("param width = 2\nbox(width, 1, 1)\n# end");
    harness.editor.set_diagnostics(vec![ScriptDiagnostic::error(2, 5, "Unknown parameter")]);
    harness.go_to_line(3);
    let response = harness.frame();
    assert_eq!((response.line, response.column, response.line_count), (3, 1, 3));
    assert_eq!(response.status_text(), "Ln 3, Col 1 · 3 lines");

    let run = harness.press("Enter", CONTROL);
    assert!(run.run_requested && !run.changed, "Ctrl/Cmd+Enter runs without inserting a line");
    assert!(!harness.frame().run_requested, "a request is reported once");
    assert_eq!(harness.editor.diagnostics().len(), 1);
}

#[test]
fn vs_code_line_shortcuts_edit_lines_as_one_change() {
    let original = "if true {\nbox(1, 1, 1)\n}";
    let mut harness = Harness::form(original);
    harness.go_to_line(2);

    // Tab on a line inserts an indent; Shift+Tab removes it again.
    harness.press("Tab", PLAIN);
    assert_eq!(harness.text, "if true {\n  box(1, 1, 1)\n}");
    assert!(harness.press("Tab", SHIFT).changed);
    assert_eq!(harness.text, original, "Shift+Tab outdents instead of leaving the script");

    // Ctrl/Cmd+/ toggles a line comment.
    harness.press("/", CONTROL);
    assert_eq!(harness.text, "if true {\n# box(1, 1, 1)\n}");
    harness.press("/", CONTROL);
    assert_eq!(harness.text, original);

    // Enter after an opening brace indents the new line, and `}` there lines up with the block.
    harness.go_to_line(1);
    harness.press("End", PLAIN);
    harness.press("Enter", PLAIN);
    assert_eq!(harness.text, "if true {\n  \nbox(1, 1, 1)\n}");
    harness.write("}");
    assert_eq!(harness.text, "if true {\n}\nbox(1, 1, 1)\n}");
    harness.press("z", CONTROL);
    assert_eq!(harness.text, "if true {\n  \nbox(1, 1, 1)\n}", "the brace and its outdent are one step");
    harness.press("y", CONTROL);

    // Enter on an unindented line still inserts a plain line break.
    harness.press("Enter", PLAIN);
    assert_eq!(harness.text, "if true {\n}\n\nbox(1, 1, 1)\n}");
}

#[test]
fn undo_steps_follow_words_and_commands_and_end_with_the_document() {
    let mut harness = Harness::form("");
    harness.editor.request_focus();
    harness.frame();

    // Every key of several that one frame takes counts, in order.
    for key in ["l", "e", "t", " ", "é"] {
        harness.page.page().type_text(key);
    }
    harness.page.page().press_key("Enter", PLAIN);
    harness.page.page().type_text("b");
    harness.frame();
    assert_eq!(harness.text, "let é\nb");
    harness.press("Backspace", PLAIN);
    for expected in ["let é\nb", "let é\n", "let é", "let ", "", ""] {
        harness.press("z", CONTROL);
        assert_eq!(harness.text, expected);
    }
    for expected in ["let ", "let é"] {
        harness.press("z", CONTROL.with_shift(true));
        assert_eq!(harness.text, expected);
    }

    // What the owner writes is a step too, so an author can take it back.
    harness.text = "let replaced".to_owned();
    assert!(!harness.frame().changed, "the owner's own text is not reported back to it");
    harness.press("z", CONTROL);
    assert_eq!(harness.text, "let é");

    // Another document starts over: undoing there must not bring this one back.
    harness.editor.reset_history();
    harness.text = "# other\r\n# file".to_owned();
    harness.frame();
    assert!(!harness.press("z", CONTROL).changed);
    assert_eq!(harness.text, "# other\r\n# file");
    harness.go_to_line(2);
    harness.write("!");
    assert_eq!(harness.text, "# other\r\n!# file", "a file keeps its line endings");
}

#[test]
fn every_open_page_draws_its_scripts_colors() {
    // Each color splits the text into more runs of glyphs.
    let runs = |harness: &mut Harness| {
        harness.frame();
        harness.page.build(|ui, _| {
            let drawn = &ui.document().current().expect("the page is laid out").display_list;
            format!("{drawn:?}").matches("Glyphs").count()
        })
    };
    let script = "param width = 2 # meters";
    let mut plain = Harness::new(ScriptEditor::new(ScriptSyntax::plain()), script);
    let (mut first, mut second) = (Harness::form(script), Harness::form(script));
    assert!(runs(&mut first) > runs(&mut plain));
    assert_eq!(runs(&mut first), runs(&mut second));
}
