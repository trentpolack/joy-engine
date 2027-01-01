// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! A game page opened from the game's own assets, which follows edits to them in native development builds.

use std::ops::{
    Deref,
    DerefMut,
};

use joy_game_ui::{
    GamePage,
    GamePageError,
};

use crate::game_assets::GameAssets;

/// A page file that is not text, such as a typeface: its project-relative path and contents.
pub type EmbeddedFile = (&'static str, &'static [u8]);

/// A [`GamePage`] together with the files it is authored in.
///
/// It behaves as the page it holds, and [`poll_reload`](Self::poll_reload) shows edits to those files while the game
/// runs. Browser and release builds read only the embedded files and never reload.
pub struct AuthoredPage {
    page: GamePage,
    path: &'static str,
    assets: GameAssets,
    files: &'static [EmbeddedFile],
}

impl AuthoredPage {
    /// Open the page at `path`, reading it and the style sheets it links from `assets`:
    ///
    /// ```ignore
    /// let assets = joy_engine::game_assets!["assets/ui/hud.html", "assets/ui/hud.css"];
    /// let page = AuthoredPage::open("assets/ui/hud.html", assets)?;
    /// ```
    pub fn open(path: &'static str, assets: GameAssets) -> Result<Self, GamePageError> {
        Self::open_with_files(path, assets, &[])
    }

    /// [`open`](Self::open) a page that also uses `files`, such as typefaces, which asset tables do not hold.
    pub fn open_with_files(
        path: &'static str,
        mut assets: GameAssets,
        files: &'static [EmbeddedFile],
    ) -> Result<Self, GamePageError> {
        let page = GamePage::open(path, |path| read(&mut assets, files, path))?;
        Ok(Self {
            page,
            path,
            assets,
            files,
        })
    }

    /// Advance the reload clock by `elapsed_seconds` and show edits to the page's files, keeping its published values
    /// and what the player was doing. A file that cannot be read leaves the page as it was and is logged.
    pub fn poll_reload(&mut self, elapsed_seconds: f64) {
        if self.assets.poll_changes(elapsed_seconds).is_empty() {
            return;
        }
        match self.page.reload(|path| read(&mut self.assets, self.files, path)) {
            Ok(()) => log::info!("Reloaded {}.", self.path),
            Err(error) => log::warn!("{error}"),
        }
    }
}

impl Deref for AuthoredPage {
    type Target = GamePage;

    fn deref(&self) -> &GamePage {
        &self.page
    }
}

impl DerefMut for AuthoredPage {
    fn deref_mut(&mut self) -> &mut GamePage {
        &mut self.page
    }
}

/// The contents of one of the page's files: an embedded file, or text from the asset table.
fn read(assets: &mut GameAssets, files: &[EmbeddedFile], path: &str) -> Result<Vec<u8>, String> {
    if let Some((_, contents)) = files.iter().find(|(name, _)| *name == path) {
        return Ok(contents.to_vec());
    }
    assets.read(path).map(String::into_bytes).map_err(|error| error.to_string())
}
