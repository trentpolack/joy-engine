# Game UI
`joy_engine::game_ui` draws HUDs, menus, and panels written as HTML and CSS over a game's scene. [Ruin](https://github.com/Azazel-Labs/Ruin) lays out and draws the pages on the engine's own wgpu device, in native windows and on browser canvases, with WebGPU or WebGL 2. Pages are not web views: there is no browser engine and no JavaScript, and Rust supplies all behavior. The games, the examples, Joy Editor and its tools, and the development tools over a running game are pages.

Enable the facade's `game-ui` feature to use it:

```toml
joy-engine = { workspace = true, features = ["game-ui"] }
```

## A Page
The game owns an `AuthoredPage`, which opens a `GamePage` from the game's own assets. It publishes named values to the page and reads back the actions the player took. Returning the page from `App::game_page` is all the shell needs to give it input, run its clock, and draw it.

```rust
use joy_engine::game_ui::{AuthoredPage, GamePage};

// In the game's constructor. The page finds `hud.css` beside it.
let assets = joy_engine::game_assets!["assets/ui/hud.html", "assets/ui/hud.css"];
let page = AuthoredPage::open("assets/ui/hud.html", assets)?;

// In the App implementation.
fn input(&mut self, frame: &mut Frame<'_>) -> AppResult {
    for action in self.page.take_actions() {
        if action.name == START_ACTION {
            self.session.start();
        }
    }
    Ok(())
}

fn presentation(&mut self, frame: &mut Frame<'_>) -> AppResult {
    self.page.poll_reload(f64::from(frame.time.elapsed_seconds));
    self.page.set("score", self.session.score);
    self.page.set("playing", self.session.playing);
    Ok(())
}

fn game_page(&mut self) -> Option<&mut GamePage> {
    Some(&mut self.page)
}
```

```html
<html lang="en">
  <head><link rel="stylesheet" href="hud.css"></head>
  <body>
    <div class="score" data-if="playing">SCORE {{score}}</div>
    <button data-if="!playing" data-on-activated="start()">START</button>
  </body>
</html>
```

Write the `<html>` and `<body>` elements out. In a page without them, a single outermost element becomes the root, and its `font-size` then sets `rem` for the whole page.

Values are flags, numbers, text, lists, and records. Setting an unchanged value costs a comparison, so publish every frame. The page shows nothing for a name until it is first set. A name still missing when the page is drawn is logged, which catches typos, so give values that come later an initial one.

| Markup | Effect |
| --- | --- |
| `{{score}}` | Shows a value as text; never as markup. |
| `data-if="paused"` | Hides the element while the expression is false. |
| `data-class-low="hull < 25"` | Adds the class `low` while the expression is true. |
| `data-style-width="hull + '%'"` | Sets a style property. |
| `data-attr-title="name"` | Sets an attribute. |
| `data-for="item, row in stock"` | Repeats the element for each item of a list; `{{item.name}}` reads a record's field. Add `data-key="item.id"` when rows move. |
| `data-value="volume"`, `data-checked="muted"` | Ties a text field, slider, select, or checkbox to a value, both ways. |
| `data-on-activated="buy('shield', 2)"` | Queues the action `buy` with its arguments on a click, a tap, or Enter. The parentheses are required. |

Publish a list as `PageValue::list(rows)` with each row made by `PageValue::record([("name", item.name.as_str().into())])`. `GamePage::take_edits` returns the values the player changed through fields since the last call; read it before publishing the same names again.

A `data-for` inside another `data-for` is not bound, so its markup shows as written. Publish one flat list, name fields such as `first` and `second` on each record, or build the panel from code.

Hiding sets the `hidden` attribute, which a `display` rule overrides. Pages that lay out with flexbox should start with `[hidden] { display: none !important; }`.

SPACE SCUFFLES in the JoyGames workspace is a complete example: `assets/ui/hud.html`, `assets/ui/hud.css`, and `src/ui/hud.rs`. [SDF Collisions](../examples/sdf-collisions/README.md) is a smaller one in this repository.

## Panels Built From Code
Some panels follow the game's own data too closely for markup: an inspector with a different control for every property, or a tree of unknown depth. `GamePage::build` fills one element of a page from a closure that runs every frame, in the manner of egui:

```rust
self.page.build("inspector", |ui| {
    for light in &mut scene.lights {
        ui.scope(light.id, |ui| {
            ui.class("heading").element("h3", |ui| ui.text(&light.name));
            ui.slider("Intensity", &mut light.intensity, 0.0..=10.0);
        });
    }
});
```

Everything it builds is an element, so the page's style sheet decides how it looks. Widgets keep their elements, focus, and scrolling between frames, and a frame that builds the same content changes nothing. `GamePage::element_rect` gives an element's place in the window, for drawing a viewport into a space the page leaves.

An application whose page is its whole frame sets `GamePage::set_layer(PageLayer::OverInterface)`. The page's menus and dialogs then cover the egui areas that fill the spaces it leaves, and the page hears the pointer first. Joy Editor and its tools work this way; the [authoring kit](rust-authoring.md) supplies their page, style sheet, and controls.

## Development Tools
Development builds draw the engine's tools over a game on a page of their own: the dock with STATS and the game's TUNE and JOY-ENGINE panels, the [console](console-and-profiling.md), and the `stat` overlays. `Frame::dev_tools` owns that page, and the shell gives it input before the game's page:

```rust
fn input(&mut self, frame: &mut Frame<'_>) -> AppResult {
    #[cfg(feature = "devtools")]
    self.dev_editors.show(frame.dev_tools, dev_editors_options);
    // ...
}

fn presentation(&mut self, frame: &mut Frame<'_>) -> AppResult {
    // Publish the dock's height, so the page can keep its bottom-right corner clear. Zero in production.
    self.page.set("dock", frame.dev_tools.dock_height());
    Ok(())
}
```

Playing goes on beside an open panel. The tools take the pointer only where they are drawn, and the keyboard only while someone types in them, chooses from a menu, or moves through a panel with Tab. Escape closes the open panel, and Ctrl+Z (Command on macOS) undoes in it. `DevTools::covers` tells whether the tools are under a point, for hover effects, and `DevTools::set_bottom_inset` lifts the dock above a game's own footer. Builds without the `devtools` feature have none of this, and the same calls do nothing.

## Layout, Scale, and Fonts
Sizes are in CSS pixels, which are the engine's logical pixels, from the top left of the window. Display density changes only how sharply the page is drawn. Page white is SDR white on HDR displays. Transitions and animations run on the shell's clock and keep running while a game pauses.

Pages can name the engine's bundled families: `Archivo` (weights 400, 500, 600, and 700), `Archivo Black`, and `JetBrains Mono`. `Inter` is the default. A page that brings its own typefaces names them in `@font-face` rules and opens with `AuthoredPage::open_with_files`, which takes their embedded bytes. Keep each font's license beside it as `assets/ui/fonts/*.txt`: web builds add those files to their notices.

## Input
Input goes from the top layer down: the development tools, the page, then gameplay. An element under the pointer takes the press, so a click on a menu never fires a weapon. Give readouts `pointer-events: none` to let presses through to the game. Scrolling over such an element stays with the page too; what is left reaches gameplay as `InputManager::scroll`. Releases always reach every layer, so nothing stays held. `GamePage::covers` tells whether the page takes the pointer at a point, for hover effects in the scene. While the player types into a page's field, gameplay input is suspended.

A field that needs keys of its own, such as a code editor's Tab, takes a `FieldEditor` through `GamePage::set_field_editors`. It sees each key press before the field does, and hears when the text changed. `GamePage::highlight` colors ranges of a field's text for the style sheet's `::highlight(name)` rules. Keep those rules in a sheet of their own, smaller than 2 KB: Ruin 0.222 shares larger sheets between open pages and loses their highlight names, so only the first page would have its colors.

An element that is more like a canvas than a control, such as a map or a node graph, takes a `PageSurface` through `GamePage::set_surfaces`. It hears every button, hovering, the wheel, keys going down and up, pastes, and dropped files, in the order they arrive, and keeps hearing a drag that leaves it. It has the keyboard once it is pressed, and while the pointer is over it for keys that nothing else uses, but never while a field is being typed in.

Links (`<a href="…">`) open in the same tab in browsers. Native builds log and ignore them.

## Editing and Testing
Call `AuthoredPage::poll_reload` every frame, and native development builds show edits to the page's files without restarting. Values, focus, and scrolling carry over, and a page that cannot be read leaves the old one up. Mistakes in the markup and styles are logged with their file, line, and column, and the rest of the page keeps working.

Tests can require `GamePage::problems()` to be empty, read elements with `text` and `element_center`, and play through a page with `HeadlessShell::press_pointer`, `release_pointer`, and `step_with_ui`, which also draws the page into captures.

## Current Limits
- One page per app, beside the development tools' own. Put a game's screens in one document and switch them with `data-if` or classes.
- Gamepads do not move focus through pages yet.
- In browsers, page text fields do not open the on-screen keyboard.

## Size and Licensing
The feature is opt-in because of its download cost: it added 11.5 MB to SPACE SCUFFLES' browser build, or 4.5 MB gzipped (4.6 to 9.0 MB). Nearly all of it is Ruin's CSS, layout, and paint code, which has no switches to leave parts out; its Inter font is about 0.3 MB of the gzipped size. Builds without the feature link none of it.

Ruin is licensed under MIT-0. It embeds the Inter font (SIL Open Font License) and code and data under the MIT, BSD-3-Clause, Unicode, and W3C licenses, which require their notices to accompany binaries. `crates/joy-game-ui/THIRD-PARTY-NOTICES.txt` holds them all. Web builds of games that use the feature append it to their `THIRD-PARTY-NOTICES.txt`; ship the file beside native builds that use it.

Ruin's version is pinned exactly. When updating it, compare `cargo tree` with and without the feature and its `Notices.md` against the notices file. Keep Ruin's own `webgl` feature off: it links a second wgpu, and WebGL 2 already works through the engine's.
