# Game UI
`joy_engine::game_ui` draws HUDs, menus, and panels written as HTML and CSS over a game's scene. [Ruin](https://github.com/Azazel-Labs/Ruin) lays out and draws the pages on the engine's own wgpu device, in native windows and on browser canvases, with WebGPU or WebGL 2. Pages are not web views: there is no browser engine and no JavaScript, and Rust supplies all behavior. Development tools stay on egui, which draws over the page.

Enable the facade's `game-ui` feature to use it:

```toml
joy-engine = { workspace = true, features = ["game-ui"] }
```

## A Page
The game owns a `GamePage`, publishes named values to it, and reads back the actions the player took. Returning the page from `App::game_page` is all the shell needs to give it input, run its clock, and draw it.

```rust
use joy_engine::game_ui::GamePage;

// In the game's constructor. The page finds `hud.css` beside it.
let mut assets = joy_engine::game_assets!["assets/ui/hud.html", "assets/ui/hud.css"];
let page = GamePage::open("assets/ui/hud.html", |path| assets.read(path))?;

// In the App implementation.
fn input(&mut self, frame: &mut Frame<'_>) -> AppResult {
    for action in self.page.take_actions() {
        if action.name == START_ACTION {
            self.session.start();
        }
    }
    Ok(())
}

fn presentation(&mut self, _frame: &mut Frame<'_>) -> AppResult {
    self.page.set("score", self.session.score);
    self.page.set("playing", self.session.playing);
    Ok(())
}

fn game_page(&mut self) -> Option<&mut GamePage> {
    Some(&mut self.page)
}
```

```html
<link rel="stylesheet" href="hud.css">
<div class="score" data-if="playing">SCORE {{score}}</div>
<button data-if="!playing" data-on-activated="start()">START</button>
```

Values are flags, numbers, and text. Setting an unchanged value costs a comparison, so publish every frame. The page shows nothing for a name until it is first set. A name still missing when the page is drawn is logged, which catches typos, so give values that come later an initial one.

| Markup | Effect |
| --- | --- |
| `{{score}}` | Shows a value as text; never as markup. |
| `data-if="paused"` | Hides the element while the expression is false. |
| `data-class-low="hull < 25"` | Adds the class `low` while the expression is true. |
| `data-style-width="hull + '%'"` | Sets a style property. |
| `data-attr-title="name"` | Sets an attribute. |
| `data-on-activated="buy('shield', 2)"` | Queues the action `buy` with its arguments on a click, a tap, or Enter. The parentheses are required. |

Hiding sets the `hidden` attribute, which a `display` rule overrides. Pages that lay out with flexbox should start with `[hidden] { display: none !important; }`.

SPACE SCUFFLES in the JoyGames workspace is a complete example: `assets/ui/hud.html`, `assets/ui/hud.css`, and `src/ui/hud.rs`.

## Layout, Scale, and Fonts
Sizes are in CSS pixels, which are the engine's logical pixels, from the top left of the window. Display density changes only how sharply the page is drawn. Page white is SDR white on HDR displays, as it is for egui. Transitions and animations run on the shell's clock and keep running while a game pauses.

Pages can name the engine's bundled families: `Archivo` (weights 400, 500, 600, and 700), `Archivo Black`, and `JetBrains Mono`. `Inter` is the default.

## Input
Input goes from the top layer down: egui, the page, then gameplay. An element under the pointer takes the press, so a click on a menu never fires a weapon. Give readouts `pointer-events: none` to let presses through to the game. Releases always reach every layer, so nothing stays held. While the player types into a page's field, gameplay input is suspended.

Links (`<a href="…">`) open in the same tab in browsers. Native builds log and ignore them.

## Editing and Testing
Call `GamePage::reload` with the same reader when `GameAssets::poll_changes` reports an edit, and native development builds show it without restarting. Values, focus, and scrolling carry over, and a page that cannot be read leaves the old one up. Mistakes in the markup and styles are logged with their file, line, and column, and the rest of the page keeps working.

Tests can require `GamePage::problems()` to be empty, read elements with `text` and `element_center`, and play through a page with `HeadlessShell::press_pointer`, `release_pointer`, and `step_with_ui`, which also draws the page into captures.

## Current Limits
- One page per app. Put a game's screens in one document and switch them with `data-if` or classes.
- Lists are not published values yet.
- Gamepads do not move focus through pages yet.
- In browsers, page text fields do not open the on-screen keyboard or reach the clipboard.

## Size and Licensing
The feature is opt-in because of its download cost: it added 11.5 MB to SPACE SCUFFLES' browser build, or 4.5 MB gzipped (4.6 to 9.0 MB). Nearly all of it is Ruin's CSS, layout, and paint code, which has no switches to leave parts out; its Inter font is about 0.3 MB of the gzipped size. Builds without the feature link none of it.

Ruin is licensed under MIT-0. It embeds the Inter font (SIL Open Font License) and code and data under the MIT, BSD-3-Clause, Unicode, and W3C licenses, which require their notices to accompany binaries. `crates/joy-game-ui/THIRD-PARTY-NOTICES.txt` holds them all. Web builds of games that use the feature append it to their `THIRD-PARTY-NOTICES.txt`; ship the file beside native builds that use it.

Ruin's version is pinned exactly. When updating it, compare `cargo tree` with and without the feature and its `Notices.md` against the notices file. Keep Ruin's own `webgl` feature off: it links a second wgpu, and WebGL 2 already works through the engine's.
