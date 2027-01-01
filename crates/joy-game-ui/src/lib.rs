// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Joy Engine game UI: HUDs, menus, and panels written as HTML and CSS and drawn over the scene on native windows and
//! browser canvases (WebGPU and WebGL 2).
//!
//! A game owns a [`GamePage`]: an authored page and the style sheets, images, and fonts it links. The game publishes
//! named values with [`GamePage::set`], which the page's markup shows (`{{score}}`, `data-if="paused"`), and reads what
//! the player did from [`GamePage::take_actions`] (`data-on-activated="start()"`). Returning the page from the app's
//! `game_page` hook makes the shell do the rest: it offers the page input before gameplay, draws it over the scene and
//! under the egui development tools, and compiles its shaders at startup.
//!
//! [Ruin](https://github.com/Azazel-Labs/Ruin) lays out and draws pages. It is an implementation detail of this crate:
//! games use the types here and never name it.

mod layer;
mod page;
mod value;

pub use page::{
    GamePage,
    GamePageError,
    PageAction,
};
pub use value::PageValue;

// Driven by the application shell and headless runner each frame; an engine contract rather than game-facing API.
#[doc(hidden)]
pub use layer::GameUiLayer;
