// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Pictures an editor shows from its documents, such as texture maps, kept by the page only while it shows them.

use std::hash::{
    DefaultHasher,
    Hash,
    Hasher,
};

use indexmap::IndexMap;
use joy_game_ui::PageUi;

/// The pictures the page holds, by a hash of what each was read from.
#[derive(Default)]
pub(super) struct PageImages {
    images: IndexMap<u64, PageImage>,
}

struct PageImage {
    /// The page's address for it; `None` when it could not be read.
    address: Option<String>,
    /// The page has shown it since the last frame began.
    shown: bool,
}

impl PageImages {
    /// Let the page forget every picture that the last frame did not show.
    pub(super) fn begin_frame(&mut self, ui: &mut PageUi<'_>) {
        self.images.retain(|_, image| {
            let shown = std::mem::take(&mut image.shown);
            if let Some(address) = image.address.as_ref().filter(|_| !shown) {
                ui.document().remove_image(address);
            }
            shown
        });
    }

    /// The address of the picture read from `source`, giving the page its bytes the first time it shows.
    pub(super) fn show(
        &mut self,
        ui: &mut PageUi<'_>,
        source: &str,
        read: impl FnOnce() -> Option<Vec<u8>>,
    ) -> Option<&str> {
        let mut hasher = DefaultHasher::new();
        source.hash(&mut hasher);
        let key = hasher.finish();

        let image = self.images.entry(key).or_insert_with(|| {
            let address = format!("document-image-{key:016x}");
            let loaded = read().is_some_and(|bytes| ui.document().load_image(&address, &bytes).is_ok());
            PageImage {
                address: loaded.then_some(address),
                shown: true,
            }
        });
        image.shown = true;
        image.address.as_deref()
    }
}
