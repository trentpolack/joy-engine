// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The authoring page: editors and tools drawn as HTML and CSS through Joy Engine's game UI.
//!
//! An [`EditorPage`] is one document with one region, which the application builds from its own state every frame with
//! [`PageUi`] and the controls here, which come from `joy-page-controls`. Their look lives in that crate's
//! `assets/controls.css`, whose colors come from the active [`Palette`](joy_ui::theme::Palette); `assets/editor.css` adds
//! what only editors have, and the application adds a style sheet of its own.
//!
//! The page is drawn over the scene. A [`ViewportInput`](crate::ViewportInput) is the element a renderer's picture shows
//! through; the page's menus and dialogs cover it.
//!
//! Every control takes a name, which becomes its element's `id`: style sheets, [`EditorPage::rect`], and tests find it by
//! that. Names must be unique within the page.

use joy_core::math::{
    Rect,
    Vec2,
};
use joy_game_ui::GamePage;
use joy_page_controls::{
    ControlPage,
    PageStyles,
};
use joy_storage::Storage;

pub use joy_page_controls::{
    Action,
    DialogChoice,
    Divider,
    DraftEvent,
    DraftField,
    HistoryStep,
    PageColor,
    PageComponents,
    PageDisplayColor,
    PageEdit,
    PageFields,
    PageNumber,
    PagePicture,
    PageResponse,
    PageSeed,
    PageUi,
    Shortcut,
    TextField,
    Tone,
    caption,
    checkbox,
    choice,
    choice_index,
    choice_with_tips,
    choose,
    choose_with_tips,
    collapsible,
    dialog,
    dialog_actions,
    drawn_rect,
    element,
    empty,
    error,
    field_row,
    icons,
    label,
    menu,
    menu_item,
    more_menu,
    name_element,
    panel_heading,
    popover,
    set_attribute,
    status,
    toggle,
};
pub(crate) use joy_page_controls::{
    DOUBLE_CLICK_DISTANCE,
    DOUBLE_CLICK_SECONDS,
    DRAG_THRESHOLD,
    TextHighlights,
    page_size,
    shortcut_letter,
};

use crate::editor_shell::THEME_STORAGE_KEY;

/// The page's name, which its problems are reported under.
const PAGE_NAME: &str = "editor";
/// The element applications build.
const ROOT: &str = "app";

/// An application's page. Return [`page`](Self::page) from `App::game_page` and call [`build`](Self::build) once per
/// frame, in `App::ui`.
pub struct EditorPage {
    page: ControlPage,
}

impl EditorPage {
    /// A page styled by the shared style sheets and then `styles`, the CSS of the application and of every tool it hosts.
    pub fn new(styles: &[&str]) -> Self {
        // Nested like the shared sheets' rules, so they outrank the widget library's.
        let styles = format!(".workspace {{\n{}\n}}", styles.join("\n"));
        let sheets = [
            PageStyles {
                file: "editor.css",
                text: include_str!("../../assets/editor.css"),
            },
            PageStyles {
                file: "script.css",
                text: include_str!("../../assets/script.css"),
            },
            PageStyles {
                file: "tool.css",
                text: &styles,
            },
        ];
        Self {
            page: ControlPage::new(PAGE_NAME, &[ROOT], &sheets),
        }
    }

    /// The page, for the shell and for tests.
    pub fn page(&mut self) -> &mut GamePage {
        self.page.page()
    }

    /// Build the whole page for this frame in the active palette's colors. `build` receives the page and the drafts of
    /// its fields, and returns whatever the application wants from the pass.
    pub fn build<Output>(&mut self, build: impl FnOnce(&mut PageUi<'_>, &mut PageFields) -> Output) -> Output {
        let output = self.page.region(ROOT, &joy_ui::theme::active_palette(), build);
        self.page.finish();
        output
    }

    /// Where the control or slot called `name` was last drawn, in logical points; `None` when it is not on the page.
    pub fn rect(&self, name: &str) -> Option<Rect> {
        self.page.rect(name)
    }

    /// [`PageFields::take_shortcut`] for code that runs before or after the page is built.
    pub fn take_shortcut(&mut self, shortcut: Shortcut) -> bool {
        self.page.take_shortcut(shortcut)
    }

    /// [`PageFields::take_history_step`] for code that runs before or after the page is built.
    pub fn take_history_step(&mut self) -> Option<HistoryStep> {
        self.page.take_history_step()
    }

    /// Whether the page covers `point` (logical points), so what is under it should ignore the pointer there.
    pub fn covers(&self, point: Vec2) -> bool {
        self.page.covers(point)
    }

    /// Whether the author is typing into one of the page's fields.
    pub fn is_typing(&self) -> bool {
        self.page.is_typing()
    }

    /// The fields' drafts.
    pub fn fields(&mut self) -> &mut PageFields {
        self.page.fields()
    }
}

/// The header of a tool's own window: its `title` and `version`, then what `build` adds.
pub fn tool_header(ui: &mut PageUi<'_>, title: &str, version: &str, build: impl FnOnce(&mut PageUi<'_>)) {
    ui.class("tool-header bar").id("tool-header").element("header", |ui| {
        ui.class("tool-title").element("h1", |ui| ui.text(title));
        ui.class("tool-version").text(version);
        build(ui);
    });
}

/// The open document's bar under a tool's header, which `build` fills.
pub fn project_bar(ui: &mut PageUi<'_>, build: impl FnOnce(&mut PageUi<'_>)) {
    ui.class("project-bar bar").id("project-bar").element("div", build);
}

/// The square before the open document's name.
pub fn project_marker(ui: &mut PageUi<'_>) {
    ui.class("project-marker").id("marker").element("i", |_| {});
}

/// A dot that says the document has edits no file has yet.
pub fn unsaved_dot(ui: &mut PageUi<'_>) {
    let (dot, ()) = element(ui, "i", "unsaved-dot", "unsaved-dot", |_| {});
    ui.tooltip(&dot, "Unsaved edits");
}

/// A thin line between groups of controls in a bar. `name` tells it from others beside it.
pub fn rule(ui: &mut PageUi<'_>, name: &str) {
    ui.class("rule").id(name).element("i", |_| {});
}

/// The menu of every bundled palette, called `name`; choosing one restyles the page, and remembers it in `storage`.
pub fn theme_menu(ui: &mut PageUi<'_>, name: &str, storage: Option<&Storage>) {
    menu(ui, name, "Theme", |ui| {
        let active = joy_ui::theme::active_palette();
        for palette in joy_ui::theme::palettes::ALL {
            let chosen = menu_item(ui, &format!("{name}:{}", palette.name), palette.name, "", palette == active);
            if chosen {
                joy_ui::theme::set_palette(palette);
                if let Some(storage) = storage {
                    // A preference that cannot be stored still applies for this session.
                    let _ = storage.save(THEME_STORAGE_KEY, palette.name);
                }
            }
        }
    });
}
