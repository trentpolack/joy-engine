// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! A page whose regions are built from code with the controls in this crate.

use joy_core::math::{
    Rect,
    Vec2,
};
use joy_game_ui::{
    GamePage,
    PageUi,
};
use joy_ui::theme::{
    Palette,
    STYLE_TOKENS,
};

use crate::controls::ELEMENT_ID;
use crate::fields::PageFields;
use crate::shortcut::{
    HistoryStep,
    Shortcut,
    take_history_step,
    take_shortcut,
};

/// The class of what fills a region, which every style rule is nested under.
const WORKSPACE: &str = "workspace";
/// The class the style sheet lays regions out by: each fills the page, later ones over earlier ones.
const REGION: &str = "page-region";
/// The class of an open menu's or drop-down's popup in the widget library.
const POPUP: &str = "ru-popup";
/// The page's own files, beside the style sheets its owner adds.
const PAGE_FILE: &str = "page.html";
const TOKEN_STYLES: &str = "tokens.css";
const SHARED_STYLES: &str = "controls.css";
/// The icon the style sheet draws a menu of more actions with.
const MORE_ICON: &str = "more.svg";

/// A style sheet a page's owner adds after the shared one.
#[derive(Clone, Copy, Debug)]
pub struct PageStyles<'a> {
    /// Its file name, which problems in it are reported under.
    pub file: &'a str,
    /// The CSS. Nest its rules under `.workspace`, or the widget library's own outrank them.
    pub text: &'a str,
}

/// A page with named regions, each built from code every frame. Elements let the pointer through to what is under the
/// page unless the style sheets give them `pointer-events: auto`, as they do panels and popups.
///
/// Within a frame, build each region with [`region`](Self::region), in any order and at any time, and then call
/// [`finish`](Self::finish) once, before the page is drawn. A region that is not built keeps what it showed.
pub struct ControlPage {
    page: GamePage,
    fields: PageFields,
    /// The frame's input has been read from the page.
    begun: bool,
}

impl ControlPage {
    /// A page called `name` with empty `regions`, styled by the shared style sheet and then `styles`.
    pub fn new(name: &str, regions: &[&str], styles: &[PageStyles<'_>]) -> Self {
        let link = |file: &str| format!("<link rel=\"stylesheet\" href=\"{file}\">");
        let links: String =
            [TOKEN_STYLES, SHARED_STYLES].into_iter().chain(styles.iter().map(|sheet| sheet.file)).map(link).collect();
        let bodies: String =
            regions.iter().map(|region| format!("<div {ELEMENT_ID}=\"{region}\" class=\"{REGION}\"></div>")).collect();
        let markup = format!(
            "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>{name}</title>{links}</head>\
             <body>{bodies}</body></html>"
        );

        let read = |path: &str| {
            let file = path.rsplit('/').next().unwrap_or(path);
            match file {
                PAGE_FILE => Ok(markup.clone()),
                TOKEN_STYLES => Ok(STYLE_TOKENS.to_owned()),
                SHARED_STYLES => Ok(include_str!("../assets/controls.css").to_owned()),
                MORE_ICON => Ok(include_str!("../assets/more.svg").to_owned()),
                _ => styles
                    .iter()
                    .find(|sheet| sheet.file == file)
                    .map(|sheet| sheet.text.to_owned())
                    .ok_or("not one of the page's files"),
            }
        };
        let page = GamePage::open(&format!("{name}/{PAGE_FILE}"), read).expect("the embedded page is readable");
        Self {
            page,
            fields: PageFields::default(),
            begun: false,
        }
    }

    /// The page, for the shell and for tests.
    pub fn page(&mut self) -> &mut GamePage {
        &mut self.page
    }

    /// Build the whole of the region called `id` for this frame in `palette`'s colors. `build` receives the region and
    /// the drafts of the page's fields; its output is returned. Panics when the page has no such region.
    pub fn region<Output>(
        &mut self,
        id: &str,
        palette: &Palette,
        build: impl FnOnce(&mut PageUi<'_>, &mut PageFields) -> Output,
    ) -> Output {
        let fields = &mut self.fields;
        let begins = !std::mem::replace(&mut self.begun, true);
        if begins {
            fields.keys = std::mem::take(self.page.unused_keys());
        }
        let colors = palette.style();
        let output = self.page.build(id, |ui| {
            if begins {
                fields.begin_frame(ui);
            }
            ui.id(WORKSPACE).class(WORKSPACE).style(&colors);
            let (_, output) = ui.element("div", |ui| build(ui, fields));
            output
        });
        output.expect("the page has the region")
    }

    /// Empty the region called `id`, so that it costs nothing while its owner has nothing to show.
    pub fn clear_region(&mut self, id: &str) {
        self.page.build(id, |_| {});
    }

    /// End the frame: hand the page what its fields asked for, such as the keyboard focus and copied text.
    pub fn finish(&mut self) {
        self.begun = false;
        *self.page.unused_keys() = std::mem::take(&mut self.fields.keys);
        self.fields.end_frame(&mut self.page);
        if let Some(name) = self.fields.take_focus() {
            self.page.focus(&name);
        }
    }

    /// Where the control or slot called `name` was last drawn, in logical points; `None` when it is not on the page.
    pub fn rect(&self, name: &str) -> Option<Rect> {
        self.page.element_rect(name)
    }

    /// [`PageFields::take_shortcut`] for code that runs before or after the page is built.
    pub fn take_shortcut(&mut self, shortcut: Shortcut) -> bool {
        take_shortcut(self.page.unused_keys(), shortcut)
    }

    /// [`PageFields::take_history_step`] for code that runs before or after the page is built.
    pub fn take_history_step(&mut self) -> Option<HistoryStep> {
        take_history_step(self.page.unused_keys())
    }

    /// Whether the page covers `point` (logical points), so what is under it should ignore the pointer there.
    pub fn covers(&self, point: Vec2) -> bool {
        self.page.covers(point)
    }

    /// Whether someone is typing into one of the page's fields.
    pub fn is_typing(&self) -> bool {
        self.page.is_typing()
    }

    /// Whether a drop-down or menu is open and has the keyboard.
    pub fn is_choosing(&self) -> bool {
        self.page.focus_is_within(POPUP)
    }

    /// The fields' drafts.
    pub fn fields(&mut self) -> &mut PageFields {
        &mut self.fields
    }
}

#[cfg(test)]
#[path = "control_page.test.rs"]
mod tests;
