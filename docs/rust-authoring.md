# Rust Authoring Kit
The authoring kit is what FORM EDITOR, JOYFX EDITOR, MATERIAL LAB, and Joy Editor build their interfaces from. It is the `joy-authoring` crate (platform layer), reached through the engine's `development` module with the facade's `authoring` feature (which the editor and tools enable; games never do, so their builds carry no file dialogs or authoring widgets), and includes the [`AuthoringTool`](../crates/joy-authoring/src/authoring_tool.rs) hosting contract, so tools depend only on `joy-engine`.

Interfaces are HTML and CSS, drawn by the engine's [game UI](game-ui.md).

Keep tool UI in modules separate from document and model logic; the kit follows the same split (`lab_values.rs` holds the UI-free rules behind the page's number fields), so a UI technology change touches only UI modules.

## Editor Pages
An application owns one [`EditorPage`](../crates/joy-authoring/src/page/mod.rs) and builds its whole contents every frame from its own state, so the page and the document cannot disagree:

```rust
// Once: the shared editor styles, then the application's own.
let mut page = EditorPage::new(&[include_str!("../assets/form-editor.css")]);

// Each frame, in `App::ui`:
self.page.build(|ui, fields| {
    page::panel_heading(ui, Some("01"), "Script", |ui| {
        if Action::new("run", "Run").tip(&format!("Build now ({})", Shortcut::RUN)).clicked(ui) {
            self.session.compile();
        }
    });
    self.editor.show(ui, fields, "form-script", &mut self.session.source);
    let actions = self.viewport.build(ui, fields, "viewport");   // the renderer's picture shows through this
    CAMERA_CONTROLS.apply(&mut self.camera, &actions);
    if fields.take_shortcut(Shortcut::SAVE) {
        self.save();
    }
});

// `App::game_page`, so the shell draws it and gives it input:
Some(self.page.page())
```

- **Names.** Every control takes a name, unique within the page, which becomes its element's `id`. Style sheets, `EditorPage::rect`, and tests find it by that name.
- **Viewports.** The page is drawn over the scene, so menus and dialogs cover a preview. A `ViewportInput` builds the element it shows through and reads the camera gestures over it, and `OrbitControls` applies them to an `OrbitCamera` within the viewport's own limits.
- **Shortcuts.** `PageFields::take_shortcut` and `take_history_step` (undo and redo) tell whether the author pressed a `Shortcut` that nothing on the page had a use for, such as a field being typed in. Only the first caller is told, so a host's shortcuts come before its tool's. Ctrl and ⌘ both count as the command key, and a `Shortcut`'s text is how this platform's menus write it. `EditorPage` has the same calls for code that runs around the build, such as Escape after a dialog had its chance.
- **Styles.** [`controls.css`](../crates/joy-page-controls/assets/controls.css) holds the look of the controls, which live in `joy-page-controls` so that the development tools share them, and [`editor.css`](../crates/joy-authoring/assets/editor.css) adds viewports, panes, the script editor, and node graphs. Their colors are `--joy-color-<name>` properties set from the active palette, so use those in a tool's own sheet and every theme works. A host loads the sheets of all its tools together, so start a tool's class names with the tool's name.
- **Standalone and hosted.** A tool builds its panels in `AuthoringTool::build_page` and its document actions in `build_toolbar`. Joy Editor calls both for the active tab; standalone, the tool owns the `EditorPage` and calls them itself, under its own `page::tool_header` and `page::project_bar`.
- **Pictures.** `PageFields::image` gives the page a picture that a document carries, such as a texture map, and `PageFields::picture` one made of pixels (`PagePicture`). The page drops either once it stops showing it.
- **Raw input.** `PageFields::add_surface` gives an element every button, the wheel, keys, and pastes as they arrive ([`PageSurface`](game-ui.md#input)), as the node graph's canvas needs. `PageFields::copy` puts text on the clipboard.

## Look
Editor pages take their colors, typefaces, and measures from two editable assets: [`assets/ui/theme-default.json`](../assets/ui/theme-default.json) owns the palettes, syntax colors, and font choices; [`assets/ui/layout.json`](../assets/ui/layout.json) owns shared type sizes, spacing, and the height of controls. Cargo generates Rust constants and the style sheets' custom properties when either file changes, for native and WebAssembly builds. Edit the JSON and rebuild; no separate generation command or duplicated values are needed. Invalid values stop the build with the asset and field name.

Use the `--joy-color-*`, `--joy-type-*`, `--joy-space-*`, and `--joy-control` properties in style sheets, and `runtime::theme::active_palette` where the renderer draws in a theme color. Screen composition, tool-specific dimensions, and saved pane arrangements remain in the tools; these shared assets do not describe whole screens. Editor palettes are build-time presets: the Joy default and neutral dark and light palettes. Each editor's Theme menu (`page::theme_menu`) switches between them at run time and saves the choice. There is no hot reload. See the [UI asset guide](../assets/ui/README.md).

The default faces are Archivo for interface text, Archivo Black for titles, and JetBrains Mono for code, all under the SIL Open Font License. They are bundled in `crates/joy-ui/fonts/`, and web builds include their notices.

The page's controls cover the rest of the chrome: `Action` buttons with a `Tone`, an icon, a shortcut keycap, and a tooltip; `toggle`, `checkbox`, `choice` and `choose` (a drop-down over your own values), `menu`, `more_menu`, `popover`, `collapsible`, `dialog`, and `theme_menu`; `field_row` for a label beside a control; and `panel_heading`, `caption`, `label`, `status`, `error`, and `empty` for text. Build tool chrome from these rather than styling it per screen.

## Value Controls
These edit authored values in place and return a `PageEdit`.

| Control | Purpose |
| --- | --- |
| `PageNumber` | A number, with a slider over the authored range when its bounds are finite and distinct. Shows the authored value exactly (`lab_values::format_number`), steps with arrow keys (Shift a tenth, or one for integer fields; Alt ten steps), and validates drafts on Enter or focus loss against bounds, integrality, and an optional extra `check`. |
| `PageComponents` | XYZ (`xyz`) and RGBA (`rgba`) groups: a label, an exact field, and a short slider per bounded component. |
| `PageColor` | Linear-RGBA swatch with an sRGB picker and hex entry. Choosing converts RGB to linear within the owner's bounds and preserves alpha. `PageDisplayColor` edits colors stored as sRGB. |
| `PageSeed` | A whole-number seed with a reroll button; `rerolled_seed` is the reproducible next seed. |
| `TextField`, `DraftField` | Text entered on Enter or focus loss; a `DraftField` also shows why its text was refused. |

A `PageEdit` says whether the value `changed`, which `component` of a group did, and its `EditPhase`:
- `Continuing`: a slider drag or picker drag moved the value and is still in progress.
- `Committed`: a gesture ended, or a discrete edit happened (exact entry, arrow step, reset, picker choice). Record history now.

Values are never rounded for display. A slider writes only what the author drags it to, so a value outside its range stays untouched until then; the color picker writes only when the author changes it, never when it opens or refreshes.

### Numeric Drafts
`PageFields`, which the page hands to every control, collects invalid drafts. A rejected draft never changes the value; it stays in its field in the danger color with its message until repaired by a valid entry, a slider move, a reset, or Escape back to the accepted value. Before Apply, export, switching emitters, loading examples, or anything that would replace fields, call `fields.require_valid()` and show its message instead of continuing. Call `fields.clear()` when the document is replaced. A host gives each open document its own `set_scope`, so two tabs of one tool never share a draft.

Name fields after what they edit (a parameter, an emitter field) rather than their row, so drafts follow their field when rows are added or removed.

The mouse wheel never steps a number; the panel scrolls instead.

## Property History
`PropertyHistory<Snapshot>` is property undo/redo over snapshots the tool chooses (for example JSON of parameters and emitter settings without scripts or texture bytes), separate from script text history, keeping 30 entries. It coalesces continuous gestures through a baseline, the snapshot at the last commit point:

```rust
let edit = PageNumber::new(name, &mut value).range(min, max).show(ui, fields);
if edit.committed() {
    self.history.commit(self.property_snapshot());   // one entry per drag, entry, step, or reset
}
// Undo: restore what the history returns.
if let Some(snapshot) = self.history.undo(&self.property_snapshot()) {
    self.restore_properties(snapshot);
}
```

`reset(snapshot)` starts over (a new document, or a script edit); `rebase(snapshot)` moves the baseline after a structural edit that is not a property edit (adding or deleting a parameter or emitter). Undo and redo first check that the current snapshot is the entry's result and clear the history otherwise, so they never restore over unrecorded work.

## Editor Shell
`editor_shell` holds what hosts share besides controls: `document_glyph` and `document_tool_name` say which tool a path opens in, `StatusTone` colors a status, and `restore_theme` applies the saved palette at startup.

## Panel Layout
`PanelLayout` places a left panel, a center, and a right panel side by side in the page, so the same tool code works standalone and inside a Joy Editor tab. Widths clamp to the available space for display without changing the saved preference (the limits are left 160 to 600 points and at most 36% of the width, right 220 to 480), persist through `runtime::Storage` under the tool's key in its stable JSON shape, and resize by dragging a divider, by arrow keys on a focused divider (20 points), and back to the default on double-click. Panels collapse from `build_visibility`, or `build_toggles` inside one of the panes (never all at once; the center only when `center_collapsible`), and `set_maximized` shows only the center (`MaximizeMode::Viewport`); layouts with `MaximizeMode::None` (FORM EDITOR and JOYFX EDITOR) never maximize and offer no Maximize toggle. Maximizing never hides a tool's header or the host's chrome. Escape restores a maximized layout (`restore_on_escape`) unless a text field has the keyboard.

`build` takes a closure per pane and runs only those that show:

```rust
self.layout.build(
    ui,
    fields,
    &mut state,
    |ui, fields, state| state.compose_panel(ui, fields),
    |ui, fields, state| state.preview_panel(ui, fields),
    |ui, fields, state| state.parameters_panel(ui, fields),
);
```

## Script Editor
`ScriptEditor` is the code editor for FORM, JOYFX, and JSON text on an editor page. It fills its parent, a flex container with a size of its own. It borrows the script text each frame and owns only presentation state (the caret, scrolling, and undo history), so keep one for each script:

```rust
// Once per document view:
let mut editor = ScriptEditor::new(ScriptSyntax::particle().with_parameters(names))
    .with_catalog(joy_engine::particles::particle_language_catalog());
// Each frame:
let response = editor.show(ui, fields, "spawn-script", &mut emitter.spawn);
if response.changed { /* schedule a live apply */ }
if response.run_requested { /* Ctrl/Cmd+Enter: apply now */ }
status = response.status_text();                     // "Ln 3, Col 7 · 12 lines"
editor.set_diagnostics(vec![ScriptDiagnostic::from(&error)]);
editor.go_to_line(error.line as usize);
```

- **Highlighting** comes from `ScriptSyntax`, built from the language catalogs: `ScriptSyntax::form()` (the FORM catalog plus attribute domains, strings, `param` declarations colored as parameters wherever they are used, components after `.`, and `@` names marked invalid), `ScriptSyntax::particle()`, `ScriptSyntax::json()`, `plain()`, or `from_catalog(&catalog)`; `with_parameters` colors extra names (an effect's parameters) as parameters. `script_language_tools` holds the tokenizer and the rest of the UI-free logic.
- **Completion** opens while typing an identifier and on Ctrl+Space (every symbol, catalog order), filters by prefix and then by subsequence, moves with the arrow keys, accepts with Enter, Tab, or a click, and closes with Escape. Functions insert `name()` with the cursor between the parentheses. `with_document_symbols(provider)` also completes and describes the names the script itself declares at the cursor, ranked before built-ins; FORM editors pass `form::form_document_symbols`, which reports variables and loop names in scope, parameters, functions with their signatures (including `ref` parameters), enums with their members, `use` modules, and declared attribute names.
- **Hover documentation** shows a symbol's signatures and documentation for keywords, functions, writable fields, and read-only inputs.
- **Diagnostics** (`ScriptDiagnostic`, from `form::Diagnostic` or `particles::ParticleScriptError` with one-based lines and character columns) are underlined at their word and marked in the gutter, with the message on hover; `go_to_line` moves the cursor there, focuses, and scrolls.
- **Editing** has the page's caret, selection, IME, copy, cut, paste, and select all, and the editor's own undo history (Ctrl/Cmd+Z; redo with Ctrl/Cmd+Shift+Z or Ctrl/Cmd+Y). Text the owner replaces is one undo step; `reset_history` starts a new history when the owner switches documents or emitters. A script's `\r\n` line endings survive editing. VS Code-style line editing: Tab inserts two spaces (or indents every line of a multi-line selection), Shift+Tab and Ctrl/Cmd+[ outdent, Ctrl/Cmd+] indents, Ctrl/Cmd+/ toggles `#` line comments, Enter keeps the line's indentation (one level deeper after `{`, `(`, or `[`), and `}` typed on a blank indented line lines up with its block. Ctrl/Cmd+Enter reports `run_requested` instead of inserting a line. Trackpad scrolling follows the predominant axis, and hover popups wait until scrolling stops.
- **Keys** reach the editor before its text area through `game_ui::FieldEditor`, which any page field can use to handle keys of its own. Long scripts cost more per keystroke, because a text area is laid out whole: a few hundred lines stay well within a frame, and several thousand do not.

The catalogs are the engine's: `form::form_language_catalog()` and `particles::particle_language_catalog()`, both returning `scripting::ScriptLanguageCatalog`.

## Node Graphs
`development::graph_editor` is the canvas, node library, and inspector for node-graph tools, over the graph model in `joy_engine::node_graph`. See [Node Graphs](node-graphs.md).

## Viewport Input
`ViewportInput` is a 3D viewport on the page. `build(ui, fields, name)` adds its element, which fills the space its parent gives it, and returns where the page has it (`rect`, for the renderer's region) with what the author did since the last frame: a captured drag that orbits with the primary button and pans with Shift or any other button (the mode is fixed when the drag begins), wheel zoom in page pixels (positive toward the author), a primary click without modifiers or movement (for picking) and whether it was a double click, and F, 0, and arrow shortcuts while the viewport has the keyboard. What is built after it in the same parent lies over it: give controls and handles there `pointer-events: auto`, and leave text without it so that presses go through. Joy Editor's move gizmo is an SVG with an element per handle.

## File Dialogs
`FileDialogs` opens and saves files without blocking a frame, natively and in browsers. Start one request from the UI phase that handled the author's click, then poll every frame:

```rust
// Open (text, or OpenRequest::binary for PNG textures), with a size limit:
self.dialogs.open(OpenRequest::text("Open effect", FileFilter::new("Particle effect", &["joyfx", "json"])).maximum_bytes(6_000_000))?;
// Save text (or SaveRequest::binary for GLB exports) under a suggested name:
self.dialogs.save(SaveRequest::text("Save effect", "ember-impact.joyfx", FileFilter::new("Particle effect", &["joyfx"]), text))?;
// Every frame:
match self.dialogs.poll() {
    Some(FileDialogEvent::Opened(file)) => self.open(&file.name, file.contents.text().unwrap_or_default()),
    Some(FileDialogEvent::Saved { location, .. }) => self.status = format!("Saved {location}"),
    Some(FileDialogEvent::Failed(message)) => self.error = message,
    Some(FileDialogEvent::Cancelled) | None => {}
}
```

- **Native** builds use the system dialog through [rfd](https://crates.io/crates/rfd) 0.17.2 (the version joy-apps uses), an engine dependency limited to the platform layer: the desktop portal on Linux (libdbus is loaded at run time, falling back to zenity, so builds need no system packages), the common dialogs on Windows, and panels on macOS. The dialog's asynchronous result is polled with a no-op waker each frame. Opening reads the chosen file (refusing files over the request's limit and non-UTF-8 text); saving writes the chosen path. On a Linux desktop with neither a portal nor zenity, rfd logs the problem and the request reports `Cancelled`.
- **Browsers** open through a file input clicked during the author's gesture and read with `Blob.text()` or `Blob.arrayBuffer()`; dismissing the picker reports `Cancelled` where the browser sends the input's `cancel` event. Saving downloads the file under its suggested name through `runtime::save_text_file` or the new `runtime::save_binary_file` (binary downloads use `model/gltf-binary` for `.glb` and `image/png` for `.png`).
- One request runs at a time (`FileDialogError::Busy`), and `deliver` queues an event directly, for hosts that supply files themselves and for tests.

## Headless UI Tests
`PageDriver` runs an application in a window that no display shows, with the same frames and input routing as a real one, and works its page the way an author does: `click`, `choose`, `fill`, `type_text`, `drag`, `scroll`, and `press` or `command` for keys. It finds controls by their names, scrolls them into view first, and requires the page to take the press. `capture` saves a screenshot when `JOY_CAPTURE_DIR` is set. Without a GPU adapter `start` returns `None`, and the test skips with a note.

```rust
let Some(mut driver) = PageDriver::start(HeadlessOptions::default(), tool) else { return };
driver.fill("parameter:height", "4.2");
driver.command("KeyZ");
assert_eq!(driver.app.session().height(), 3.0);
```

`HeadlessShell` has the input calls underneath for what the driver does not cover, and its `step` still skips the interface.

