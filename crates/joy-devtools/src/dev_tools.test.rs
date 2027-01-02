// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Unit tests for `src/dev_tools.rs`: the console and the statistics on the page.

use joy_input::key;

use super::*;
use crate::dev_page::tests::Harness;

#[test]
fn the_console_types_completes_runs_and_recalls() {
    let mut harness = Harness::new();
    harness.frame(|_| {});
    assert!(harness.plain_key(key::BACKQUOTE));
    harness.frame(|_| {});
    harness.frame(|_| {});
    assert!(harness.tools.is_typing(), "opening the console gives its line the keyboard");

    harness.page().type_text("r.scr");
    harness.frame(|_| {});
    assert!(harness.plain_key(key::TAB));
    harness.frame(|_| {});
    harness.page().type_text("75");
    harness.plain_key("Enter");
    harness.frame(|_| {});
    harness.frame(|_| {});
    assert_eq!(harness.tools.console_variables().float(render_variables::SCREEN_PERCENTAGE), Some(75.0));
    assert!(harness.tools.is_typing(), "the line keeps the keyboard after a command");
    assert_eq!(harness.page().text("console-output-1").as_deref(), Some("r.ScreenPercentage = 75"));

    assert!(harness.plain_key(key::ARROW_UP));
    harness.frame(|_| {});
    assert!(harness.plain_key(key::ESCAPE));
    harness.frame(|_| {});
    assert!(!harness.shows("dev-console") && !harness.tools.is_typing());
    harness.assert_healthy();
}

#[test]
fn long_output_stays_at_its_end_until_someone_scrolls_up() {
    let mut harness = Harness::new();
    harness.plain_key(key::BACKQUOTE);
    for _ in 0..100 {
        harness.tools.console().execute("help");
    }
    for _ in 0..3 {
        harness.frame(|_| {});
    }
    let newest = |harness: &mut Harness| {
        let last = harness.tools.console().output().count() - 1;
        let line = harness.page().element_rect(&format!("console-output-{last}")).expect("the line exists");
        let output = harness.page().element_rect("console-output").expect("the console is open");
        line.center().y < output.max.y
    };
    assert!(newest(&mut harness));

    let over = harness.page().element_center("console-output").expect("the console is open");
    harness.page().pointer_move(over);
    harness.page().wheel(Vec2::new(0.0, -400.0));
    for _ in 0..3 {
        harness.frame(|_| {});
    }
    harness.tools.console().print(LineKind::Info, "later");
    harness.frame(|_| {});
    harness.frame(|_| {});
    assert!(!newest(&mut harness), "new lines do not pull the output down while someone reads above");
}

#[test]
fn the_statistics_show_published_values_and_switch_console_variables() {
    let mut harness = Harness::new();
    harness.tools.set("enemies", "12");
    harness.frame(|_| {});
    harness.click("dev-open-stats");
    for _ in 0..3 {
        harness.frame(|_| {});
    }
    let body = harness.page().text("stats-body").expect("the panel is open");
    assert!(body.contains("enemies") && body.contains("12"), "{body}");

    harness.click("stats-rendering");
    harness.frame(|_| {});
    harness.frame(|_| {});
    let profile = format!("stats-{}", render_variables::PROFILE);
    harness.page().reveal(&profile);
    harness.frame(|_| {});
    harness.click(&profile);
    harness.frame(|_| {});
    assert_eq!(harness.tools.console_variables().bool(render_variables::PROFILE), Some(true));

    harness.tools.console().execute("stat unit");
    harness.tools.console().execute(&format!("{} 1", render_variables::BUFFER_OVERVIEW));
    harness.frame(|_| {});
    harness.frame(|_| {});
    assert!(harness.shows("stat-overlay"));
    harness.assert_healthy();
}

#[test]
fn holding_statistics_freezes_resources_but_not_runtime_values() {
    let mut harness = Harness::new();
    harness.diagnostics.triangles = 12345;
    harness.frame(|_| {});
    harness.click("dev-open-stats");
    for _ in 0..3 {
        harness.frame(|_| {});
    }
    harness.click("stats-hold");
    harness.frame(|_| {});
    harness.diagnostics.triangles = 67890;
    harness.tools.set("status", "still playing");
    for _ in 0..20 {
        harness.frame(|_| {});
    }
    harness.page().reveal("stats-resources");
    harness.frame(|_| {});
    harness.click("stats-resources");
    harness.frame(|_| {});
    let body = harness.page().text("stats-body").unwrap();
    assert!(body.contains("still playing") && body.contains("12345") && !body.contains("67890"), "{body}");

    harness.page().reveal("stats-hold");
    harness.frame(|_| {});
    harness.click("stats-hold");
    for _ in 0..20 {
        harness.frame(|_| {});
    }
    let body = harness.page().text("stats-body").unwrap();
    assert!(body.contains("67890") && !body.contains("12345"), "{body}");
    harness.assert_healthy();
}
