// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for `src/page.rs`.

use super::*;

const PAGE_PATH: &str = "assets/ui/shop.html";
const WINDOW: Vec2 = Vec2::new(400.0, 300.0);

/// Where nothing on the test page is drawn.
const EMPTY: Vec2 = Vec2::new(390.0, 290.0);

const PAGE: &str = r#"<link rel="stylesheet" href="shop.css">
<p id="gold">{{gold}} gold</p>
<p id="readout" class="readout">HULL</p>
<button id="buy" data-on-activated="buy('shield', 2, true)">BUY</button>
<input id="name" data-value="name">
<a id="home" href="/">HOME</a>"#;

const STYLES: &str =
    "body { margin: 0 } p { margin: 0 } .readout { pointer-events: none } #buy { transform: translate(80px, 120px) }";

fn read(path: &str) -> Result<&'static str, String> {
    match path {
        PAGE_PATH => Ok(PAGE),
        "assets/ui/shop.css" => Ok(STYLES),
        _ => Err(format!("{path} is missing")),
    }
}

fn open() -> GamePage {
    let mut page = GamePage::open(PAGE_PATH, read).expect("the page opens");
    page.layout(WINDOW);
    page
}

/// Press and release on the element with `id`; returns whether the page took the press.
fn click(page: &mut GamePage, id: &str) -> bool {
    let position = page.element_center(id).expect("the element is shown");
    let taken = page.pointer_press(position);
    page.pointer_release(position);
    taken
}

#[test]
fn published_values_show_before_and_after_a_reload() {
    let mut page = open();
    assert_eq!(page.problems(), Vec::<String>::new());
    page.set("gold", 1250_u32);
    page.layout(WINDOW);
    assert_eq!(page.text("gold").as_deref(), Some("1250 gold"));

    // Text is never markup.
    page.set("gold", "<b>no</b>");
    page.layout(WINDOW);
    assert_eq!(page.text("gold").as_deref(), Some("<b>no</b> gold"));

    // An edited page starts from the published values, and an unreadable one leaves the old page up.
    page.reload(|path| if path == PAGE_PATH { Ok("<p id=gold>{{gold}}!</p>") } else { Err("gone") }).expect("reloads");
    page.layout(WINDOW);
    assert_eq!(page.text("gold").as_deref(), Some("<b>no</b>!"));
    let error = page.reload(|_| Err::<&str, _>("gone")).expect_err("nothing to read");
    assert_eq!(error.to_string(), "The page assets/ui/shop.html could not be read: gone");
    assert_eq!(page.text("gold").as_deref(), Some("<b>no</b>!"));
}

#[test]
fn a_press_is_one_action_and_stays_off_gameplay() {
    let mut page = open();
    assert!(click(&mut page, "buy"), "the page takes presses on its elements");

    // A frame that is never drawn starts again; the action still arrives once.
    page.begin_frame(0.1);
    page.begin_frame(0.2);
    let buy = PageAction {
        name: "buy".to_owned(),
        arguments: vec!["shield".into(), 2.0.into(), true.into()],
    };
    assert_eq!(page.take_actions(), vec![buy]);
    page.layout(WINDOW);
    page.begin_frame(0.3);
    assert_eq!(page.take_actions(), Vec::new());

    // Readouts and empty space leave the press to the game.
    assert!(!click(&mut page, "readout"));
    assert!(!page.pointer_press(EMPTY));
}

#[test]
fn fields_and_links_reach_the_shell() {
    let mut page = open();
    assert!(!page.is_typing());
    click(&mut page, "name");
    page.layout(WINDOW);
    assert!(page.is_typing(), "a focused field keeps keys from gameplay");

    click(&mut page, "home");
    page.begin_frame(0.1);
    assert_eq!(page.take_links(), vec!["/".to_owned()]);
    assert!(page.take_links().is_empty());
}

/// Opening a page reports no missing values, because none could be published yet; drawing it reports the ones that
/// still are, which is how a misspelled name shows up.
#[test]
fn only_values_missing_from_a_drawn_page_are_reported() {
    let mut page = GamePage::open(PAGE_PATH, |_| Ok::<_, String>("<p>{{gold}}</p><p>{{glod}}</p>")).expect("opens");
    page.set("gold", 5);
    let problems = page.bindings.flush(&mut page.document);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("glod"), "{problems:?}");
    assert!(page.bindings.flush(&mut page.document).is_empty(), "each is reported once");
}

#[test]
fn authoring_mistakes_are_reported_and_the_rest_works() {
    let source =
        "<link rel=stylesheet href=missing.css><style>p { colour: red }</style><p id=a>{{1 +}}</p><p id=b>{{b}}</p>";
    let mut page = GamePage::open(PAGE_PATH, |path| if path == PAGE_PATH { Ok(source) } else { Err("no such file") })
        .expect("a page with mistakes still opens");
    let problems = page.problems().join("\n");
    for expected in ["missing.css", "colour", "1 +"] {
        assert!(problems.contains(expected), "{expected} is not in:\n{problems}");
    }
    page.set("b", "fine");
    page.layout(WINDOW);
    assert_eq!(page.text("b").as_deref(), Some("fine"));
}

/// Tests drive pages with no modifier keys held.
const PLAIN: PageModifiers = PageModifiers::NONE;

#[test]
fn lists_repeat_markup_and_rows_say_which_one_was_pressed() {
    let markup = r#"<p data-for="item, row in stock"><button data-attr-id="'buy-' + row" data-on-activated="buy(item.id)">{{item.name}}</button></p>"#;
    let mut page = GamePage::open(PAGE_PATH, |_| Ok::<_, String>(markup)).expect("the page opens");
    let item = |id: &str, name: &str| PageValue::record([("id", id.into()), ("name", name.into())]);
    page.set("stock", PageValue::list([item("lamp", "Lamp"), item("map", "Map")]));
    page.layout(WINDOW);
    assert_eq!(page.text("buy-1").as_deref(), Some("Map"));

    click(&mut page, "buy-1");
    page.begin_frame(0.0);
    let actions = page.take_actions();
    assert_eq!(actions[0].arguments, vec![PageValue::from("map")]);

    page.set("stock", PageValue::list([item("lamp", "Lamp")]));
    page.layout(WINDOW);
    assert_eq!(page.text("buy-1"), None);
    assert_eq!(page.problems(), Vec::<String>::new());
}

#[test]
fn fields_hand_their_edits_back_once() {
    let markup = r#"<input id="name" data-value="name"><input id="muted" type="checkbox" data-checked="muted">"#;
    let mut page = GamePage::open(PAGE_PATH, |_| Ok::<_, String>(markup)).expect("the page opens");
    page.set("name", "");
    page.set("muted", false);
    page.layout(WINDOW);

    page.focus("name");
    page.type_text("Ada");
    click(&mut page, "muted");
    page.begin_frame(0.0);
    assert_eq!(page.value("name"), Some(&PageValue::from("Ada")));
    let edits = page.take_edits();
    assert_eq!(edits, vec![("muted".to_owned(), true.into()), ("name".to_owned(), "Ada".into())]);

    // Publishing what the field already shows is not an edit, and neither is the game's own change.
    page.set("name", "Grace");
    page.press_key("Tab", PLAIN);
    page.begin_frame(0.1);
    assert_eq!(page.take_edits(), Vec::new());
}

#[test]
fn regions_built_from_code_report_presses_and_survive_a_reload() {
    let read = |_: &str| Ok::<_, String>("<main id=\"panel\"></main>");
    let mut page = GamePage::open(PAGE_PATH, read).expect("the page opens");
    let build = |page: &mut GamePage| {
        page.build("panel", |ui| {
            let (row, ()) = ui.class("row").element("button", |ui| {
                ui.text("Lamp");
            });
            row.clicked()
        })
    };
    assert_eq!(build(&mut page), Some(false));
    page.layout(WINDOW);
    assert_eq!(page.text("panel").as_deref(), Some("Lamp"));

    let rect = page.element_rect("panel").expect("the panel is laid out");
    let inside = rect.min + Vec2::splat(6.0);
    page.pointer_press(inside);
    page.pointer_release(inside);
    assert_eq!(build(&mut page), Some(true));
    assert_eq!(build(&mut page), Some(false), "a press is reported once");

    page.reload(read).expect("reloads");
    assert_eq!(build(&mut page), Some(false));
    page.layout(WINDOW);
    assert_eq!(page.text("panel").as_deref(), Some("Lamp"));
    assert_eq!(page.build("missing", |_| ()), None);
}

/// A surface that writes down what it hears and uses every key but Escape.
#[derive(Default)]
struct Notebook(Vec<String>);

impl crate::PageSurface for Notebook {
    fn input(&mut self, _page: &mut Document, event: &SurfaceEvent<'_>) -> bool {
        self.0.push(match event {
            SurfaceEvent::Move {
                at,
            } => format!("move {} {}", at.x, at.y),
            SurfaceEvent::Press {
                button,
                modifiers,
                ..
            } => format!("press {button:?}{}", if modifiers.alt { " with Alt" } else { "" }),
            SurfaceEvent::Release {
                button,
                ..
            } => format!("release {button:?}"),
            SurfaceEvent::Wheel {
                delta,
                ..
            } => format!("wheel {} {}", delta.x, delta.y),
            SurfaceEvent::Key(key) => format!("{} {}", if key.down { "down" } else { "up" }, key.key),
            SurfaceEvent::Paste(text) => format!("paste {text}"),
            SurfaceEvent::FileDrop(path) => format!("file {}", path.display()),
            SurfaceEvent::Cancel => "cancel".to_owned(),
        });
        !matches!(event, SurfaceEvent::Key(key) if key.key == "Escape")
    }
}

#[test]
fn a_surface_hears_every_button_and_the_keys_nothing_else_uses() {
    const MARKUP: &str = r#"<style>body { margin: 0 } #map { width: 200px; height: 100px }</style>
<div id="map" tabindex="0"><i id="pin">x</i></div><input id="name"><button id="buy">BUY</button>"#;
    let mut page = GamePage::open(PAGE_PATH, |_| Ok::<_, String>(MARKUP)).expect("the page opens");
    page.isolate_clipboard();
    page.layout(WINDOW);
    let notebook = Rc::new(RefCell::new(Notebook::default()));
    let map = page.document.element_by_id("map").expect("the map is on the page");
    page.set_surfaces(vec![(map, notebook.clone())]);
    let heard = || std::mem::take(&mut notebook.borrow_mut().0);

    // A drag keeps going to the surface past its edge, until the last button is up.
    page.set_modifiers(PageModifiers::NONE.with_alt(true));
    assert!(page.button_press(Vec2::new(5.0, 5.0), Button::Secondary));
    page.set_modifiers(PageModifiers::NONE);
    assert!(page.pointer_move(EMPTY));
    assert!(page.button_release(EMPTY, Button::Secondary));
    assert!(!page.pointer_move(EMPTY) && !page.button_press(EMPTY, Button::Middle));
    assert_eq!(heard(), ["press Secondary with Alt", "move 390 290", "release Secondary"]);

    // The press gave it the keyboard, which it keeps from the page; what it leaves goes on.
    assert!(page.press_key("Tab", PageModifiers::NONE));
    assert_eq!(page.focused().as_deref(), Some("map"));
    assert!(!page.press_key("Escape", PageModifiers::NONE));
    assert_eq!(heard(), ["down Tab", "up Tab", "down Escape", "up Escape"]);
    page.copy_text("copied");
    assert!(page.press_key("v", PageModifiers::NONE.with_ctrl(true)));
    assert_eq!(heard(), ["paste copied", "up v"]);

    // A field being typed in has the keys, wherever the pointer is.
    click(&mut page, "name");
    page.pointer_move(Vec2::new(5.0, 5.0));
    page.press_key("Delete", PageModifiers::NONE);
    assert!(page.type_text("a") && page.paste("b"));
    assert_eq!(heard(), ["move 5 5", "up Delete"]);

    // Otherwise the pointer over a surface is enough, and the wheel there is its own.
    page.document.focus(PLAYER, None, FocusFrom::Script);
    assert!(page.press_key("Delete", PageModifiers::NONE) && page.wheel(Vec2::new(0.0, 12.0)));
    assert_eq!(heard(), ["down Delete", "up Delete", "wheel 0 12"]);
}
