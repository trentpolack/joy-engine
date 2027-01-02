// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Controls for pages that are built from code: buttons, exact number fields with sliders, choices, menus, dialogs, and
//! text fields that keep a draft, with the style sheet that gives them Joy Engine's look.
//!
//! A [`ControlPage`] is one HTML and CSS page with named regions. Its owner builds each region from its own state every
//! frame with [`PageUi`] and the controls here. The colors come from a [`Palette`](joy_ui::theme::Palette), and an owner
//! adds style sheets of its own.
//!
//! Every control takes a name, which becomes its element's `id`: style sheets, [`ControlPage::rect`], and tests find it
//! by that. Names must be unique within the page.
//!
//! Joy Editor and its tools use these through `joy-authoring`, and the development tools through `joy-devtools`. Games
//! author their HUDs as markup instead; see `docs/game-ui.md`.

mod control_page;
mod controls;
mod fields;
mod images;
pub mod lab_values;
mod numbers;
mod shortcut;

pub use control_page::{
    ControlPage,
    PageStyles,
};
pub use controls::{
    Action,
    DialogChoice,
    Divider,
    StatusTone,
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
    page_size,
    panel_heading,
    popover,
    set_attribute,
    status,
    toggle,
};
pub use fields::{
    DraftEvent,
    DraftField,
    PageFields,
    TextField,
    TextHighlights,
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
pub use shortcut::{
    HistoryStep,
    Shortcut,
    shortcut_letter,
};

/// How far a press moves before it drags rather than clicks, in logical points.
pub const DRAG_THRESHOLD: f32 = 4.0;
/// Two clicks within this many seconds are a double click.
pub const DOUBLE_CLICK_SECONDS: f64 = 0.4;
/// Two clicks within this distance, in logical points, are a double click.
pub const DOUBLE_CLICK_DISTANCE: f32 = 6.0;
