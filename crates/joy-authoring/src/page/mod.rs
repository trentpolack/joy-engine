// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The authoring page: editors and tools drawn as HTML and CSS through Joy Engine's game UI.
//!
//! An [`EditorPage`] is one document with one region, which the application builds from its own state every frame with
//! [`PageUi`] and this module's controls. The look lives in `assets/editor.css`, whose colors come from the active
//! [`Palette`], plus a style sheet of the application's own.
//!
//! The page is drawn over the scene. A [`ViewportInput`](crate::ViewportInput) is the element a renderer's picture shows
//! through; the page's menus and dialogs cover it.
//!
//! Every control takes a name, which becomes its element's `id`: style sheets, [`EditorPage::rect`], and tests find it by
//! that. Names must be unique within the page.

mod controls;
mod fields;
mod images;
mod numbers;
mod scene_effects;

use joy_core::math::Vec2;
use joy_game_ui::{
    GamePage,
    PageLayer,
};
use joy_ui::theme::Palette;

pub use controls::{
    Action,
    DialogChoice,
    Divider,
    Tone,
    caption,
    checkbox,
    choice,
    choice_with_tips,
    collapsible,
    dialog,
    dialog_actions,
    drawn_rect,
    element,
    empty,
    error,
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
    theme_menu,
    toggle,
};
pub(crate) use controls::{
    page_size,
    shortcut_letter,
};
pub use fields::{
    DraftEvent,
    DraftField,
    PageFields,
    TextField,
};
pub use images::PagePicture;
pub use joy_game_ui::{
    PageResponse,
    PageUi,
};
pub use numbers::{
    PageColor,
    PageComponents,
    PageDisplayColor,
    PageEdit,
    PageNumber,
    PageSeed,
};
pub use scene_effects::scene_effects;

/// How far a press moves before it drags rather than clicks, in logical points.
pub(crate) const DRAG_THRESHOLD: f32 = 4.0;
/// Two clicks this close, in seconds and logical points, are a double click.
pub(crate) const DOUBLE_CLICK_SECONDS: f64 = 0.4;
pub(crate) const DOUBLE_CLICK_DISTANCE: f32 = 6.0;

/// The page's path, which its problems are reported under.
const PAGE_PATH: &str = "editor/editor.html";
/// The style sheet every authoring page shares.
const SHARED_STYLES: &str = "editor/editor.css";
const SCRIPT_STYLES: &str = "editor/script.css";
/// The application's own style sheet.
const TOOL_STYLES: &str = "editor/tool.css";
/// The icon the style sheet draws a menu of more actions with.
const MORE_ICON: &str = "editor/more.svg";
/// The element applications build.
const ROOT: &str = "app";
/// The class of what fills it, which every style rule is nested under.
const WORKSPACE: &str = "workspace";
/// What the style sheets call the palette's colors, before their names.
const COLOR_PROPERTY: &str = "--joy-color-";

/// An application's page. Return [`page`](Self::page) from `App::game_page` and call [`build`](Self::build) once per
/// frame, before the app's egui pass.
pub struct EditorPage {
    page: GamePage,
    fields: PageFields,
}

impl EditorPage {
    /// A page styled by the shared editor style sheet and then `styles`, the CSS of the application and of every tool it
    /// hosts.
    pub fn new(styles: &[&str]) -> Self {
        // Nested like the shared sheet's rules, so they outrank the widget library's.
        let styles = format!(".{WORKSPACE} {{\n{}\n}}", styles.join("\n"));
        let read = |path: &str| match path {
            PAGE_PATH => Ok(include_str!("../../assets/editor.html").to_owned()),
            SHARED_STYLES => Ok(include_str!("../../assets/editor.css").to_owned()),
            SCRIPT_STYLES => Ok(include_str!("../../assets/script.css").to_owned()),
            TOOL_STYLES => Ok(styles.clone()),
            MORE_ICON => Ok(include_str!("../../assets/more.svg").to_owned()),
            _ => Err("not part of the editor page"),
        };
        let mut page = GamePage::open(PAGE_PATH, read).expect("the embedded page is readable");
        page.set_layer(PageLayer::OverInterface);
        Self {
            page,
            fields: PageFields::default(),
        }
    }

    /// The page, for the shell and for tests.
    pub fn page(&mut self) -> &mut GamePage {
        &mut self.page
    }

    /// Build the whole page for this frame in the active palette's colors. `build` receives the page and the drafts of
    /// its fields, and returns whatever the application wants from the pass.
    pub fn build<Output>(&mut self, build: impl FnOnce(&mut PageUi<'_>, &mut PageFields) -> Output) -> Output {
        let fields = &mut self.fields;
        let colors = palette_style(&joy_ui::theme::active_palette());
        let output = self.page.build(ROOT, |ui| {
            fields.begin_frame(ui);
            ui.id(WORKSPACE).class(WORKSPACE).style(&colors);
            let (_, output) = ui.element("div", |ui| build(ui, fields));
            output
        });
        self.fields.end_frame(&mut self.page);
        if let Some(name) = self.fields.take_focus() {
            self.page.focus(&name);
        }
        output.expect("the page has its root element")
    }

    /// Where the control or slot called `name` was last drawn, in logical points; `None` when it is not on the page.
    pub fn rect(&self, name: &str) -> Option<egui::Rect> {
        let rect = self.page.element_rect(name)?;
        Some(egui::Rect::from_min_size(egui::pos2(rect.min.x, rect.min.y), egui::vec2(rect.size.x, rect.size.y)))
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
        &mut self.fields
    }
}

/// The custom properties that give the style sheets `palette`'s colors.
fn palette_style(palette: &Palette) -> String {
    let declaration = |(name, color): (&str, egui::Color32)| {
        let [red, green, blue, _] = color.to_array();
        format!("{COLOR_PROPERTY}{}: #{red:02x}{green:02x}{blue:02x}", name.replace('_', "-"))
    };
    palette.named_colors().into_iter().map(declaration).collect::<Vec<_>>().join("; ")
}

#[cfg(test)]
#[path = "page.test.rs"]
mod tests;
