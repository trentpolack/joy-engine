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
