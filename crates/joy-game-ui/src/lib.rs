// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Joy Engine game UI: HUDs, menus, and panels written as HTML and CSS and drawn over the scene on native windows and
//! browser canvases (WebGPU and WebGL 2).
//!
//! A game owns a [`GamePage`]: an authored page and the style sheets, images, and fonts it links. The game publishes
//! named values with [`GamePage::set`], which the page's markup shows (`{{score}}`, `data-if="paused"`), and reads what
//! the player did from [`GamePage::take_actions`] (`data-on-activated="start()"`). Returning the page from the app's
//! `game_page` hook makes the shell do the rest: it offers the page input before gameplay, draws it over the scene and
//! under the development tools, which are a page of the engine's own, and compiles its shaders at startup.
//!
//! [Ruin](https://github.com/Azazel-Labs/Ruin) lays out and draws pages. It is an implementation detail of this crate:
//! games use the types here and never name it.

mod field_editor;
mod layer;
mod page;
mod surface;
mod value;

pub use field_editor::{
    FieldEditor,
    SharedFieldEditor,
};
pub use page::{
    GamePage,
    GamePageError,
    PageAction,
    PageLayer,
    PageRect,
};
pub use surface::{
    PageSurface,
    SharedSurface,
    SurfaceEvent,
};
pub use value::PageValue;

/// What [`GamePage::build`] hands its closure: each call adds a widget or an element after the last one, in the manner of
/// egui's `Ui`.
pub use ruin::im::Ui as PageUi;

/// What a code-built region reads of the page it is in ([`PageUi::document`]): its elements and the input they took.
pub use ruin::document::{
    Document as PageDocument,
    Event as PageEvent,
    EventCursor as PageEventCursor,
    EventKind as PageEventKind,
    FocusFrom as PageFocusFrom,
    Key as PageKey,
    KeyEvent as PageKeyEvent,
    NodeId as PageNode,
    TextRange as PageTextRange,
    User as PageUser,
};

/// A mouse button, for surfaces and for driving pages from tests and tools.
pub use ruin::document::Button as PageButton;

/// Modifier keys held with input, for surfaces and for driving pages from tests and tools.
pub use ruin::document::Modifiers as PageModifiers;

/// A picture a page shows from pixels rather than from a file ([`PageDocument::set_image`]).
pub use ruin::image::Image as PageImage;

/// Which of a page's text is drawn from outlines that stay sharp when they are scaled ([`PageDocument::set_text_fields`]).
pub use ruin::text::TextFields as PageTextFields;

/// The vocabulary of [`PageUi`]'s widgets: what they return and the options they take.
pub use ruin::im::{
    Column,
    DragSpec,
    Level as LogLevel,
    Prop,
    PropsView,
    Response as PageResponse,
    Selected,
    SpinSpec,
    Toasts,
};

// Driven by the application shell and headless runner each frame; an engine contract rather than game-facing API.
#[doc(hidden)]
pub use layer::GameUiLayer;
