// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Pictures an editor shows, kept by the page only while it shows them: files from its documents, such as texture maps,
//! and pixels it made itself, such as the thumbnails of a node graph.

use std::fmt;
use std::hash::{
    DefaultHasher,
    Hash,
    Hasher,
};
use std::sync::Arc;
use std::sync::atomic::{
    AtomicU64,
    Ordering,
};

use indexmap::IndexMap;
use joy_game_ui::{
    PageImage,
    PageUi,
};

/// Tells pictures apart, so a page knows the ones it holds.
static NEXT_PICTURE: AtomicU64 = AtomicU64::new(0);

/// A picture made of pixels, for [`PageFields::picture`](super::PageFields::picture). Clones share the pixels.
#[derive(Clone)]
pub struct PagePicture {
    id: u64,
    image: Arc<PageImage>,
}

impl PagePicture {
    /// A picture of straight-alpha sRGB RGBA8 `pixels`, rows from the top; `None` when they do not fill `size`.
    pub fn from_rgba(size: [u32; 2], pixels: Vec<u8>) -> Option<Self> {
        let image = PageImage::from_rgba8(size[0], size[1], pixels).ok()?;
        Some(Self {
            id: NEXT_PICTURE.fetch_add(1, Ordering::Relaxed),
            image: Arc::new(image),
        })
    }
}

/// Two pictures are equal when one is a clone of the other.
impl PartialEq for PagePicture {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl fmt::Debug for PagePicture {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("PagePicture").field(&self.id).finish()
    }
}

/// The pictures the page holds, by their addresses in it.
#[derive(Default)]
pub(super) struct PageImages {
    images: IndexMap<String, HeldImage>,
}

struct HeldImage {
    /// It could be read.
    loaded: bool,
    /// The page has shown it since the last frame began.
    shown: bool,
}

impl PageImages {
    /// Let the page forget every picture that the last frame did not show.
    pub(super) fn begin_frame(&mut self, ui: &mut PageUi<'_>) {
        self.images.retain(|address, image| {
            let shown = std::mem::take(&mut image.shown);
            if image.loaded && !shown {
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
        let address = format!("document-image-{:016x}", hasher.finish());
        self.hold(ui, address, |ui, address| {
            read().is_some_and(|bytes| ui.document().load_image(address, &bytes).is_ok())
        })
    }

    /// The address of `picture`, giving the page its pixels the first time it shows.
    pub(super) fn show_picture(&mut self, ui: &mut PageUi<'_>, picture: &PagePicture) -> Option<&str> {
        self.hold(ui, format!("picture-{}", picture.id), |ui, address| {
            ui.document().set_image(address, Arc::clone(&picture.image));
            true
        })
    }

    fn hold(
        &mut self,
        ui: &mut PageUi<'_>,
        address: String,
        load: impl FnOnce(&mut PageUi<'_>, &str) -> bool,
    ) -> Option<&str> {
        let entry = self.images.entry(address);
        let index = entry.index();
        entry
            .or_insert_with_key(|address| HeldImage {
                loaded: load(ui, address),
                shown: true,
            })
            .shown = true;
        let (address, image) = self.images.get_index(index)?;
        image.loaded.then_some(address.as_str())
    }
}
