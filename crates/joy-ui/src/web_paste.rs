// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The browser clipboard for HTML and CSS pages (`joy-game-ui`): text the author pastes while typing in a page's field,
//! and writes from its copy and cut shortcuts.
//!
//! Browsers hand over pasted text only in their own `paste` event, which winit's canvas listener prevents by cancelling
//! the key press. [`PasteListener`] stops the shortcut before winit hears it, but only while a page field is being typed
//! in, so games keep every key otherwise.

use std::cell::{
    Cell,
    RefCell,
};
use std::rc::Rc;

use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

use crate::platform::is_apple_platform;

/// Hears text pasted while a page's field has the keyboard. Removes its listeners when dropped.
pub struct PasteListener {
    typing: Rc<Cell<bool>>,
    pasted: Rc<RefCell<Vec<String>>>,
    shortcut: Option<Closure<dyn FnMut(web_sys::KeyboardEvent)>>,
    paste: Option<Closure<dyn FnMut(web_sys::ClipboardEvent)>>,
}

impl PasteListener {
    /// Start listening. Nothing is taken from the browser until [`set_typing`](Self::set_typing) says so.
    pub fn new() -> Self {
        let typing: Rc<Cell<bool>> = Rc::default();
        let pasted: Rc<RefCell<Vec<String>>> = Rc::default();
        let apple = is_apple_platform();

        let is_typing = typing.clone();
        let shortcut: Closure<dyn FnMut(web_sys::KeyboardEvent)> =
            Closure::new(move |event: web_sys::KeyboardEvent| {
                let paste = is_paste_shortcut(&event, apple);
                if paste && is_typing.get() && canvas_focused() {
                    event.stop_immediate_propagation();
                }
            });

        let (is_typing, texts) = (typing.clone(), pasted.clone());
        let paste: Closure<dyn FnMut(web_sys::ClipboardEvent)> = Closure::new(move |event: web_sys::ClipboardEvent| {
            if !is_typing.get() || !canvas_focused() {
                return;
            }
            // The page takes it, so a page beneath does not paste too.
            event.stop_immediate_propagation();
            event.prevent_default();
            if let Some(text) = event.clipboard_data().and_then(|data| data.get_data("text/plain").ok())
                && !text.is_empty()
            {
                texts.borrow_mut().push(text);
            }
        });

        if let Some(window) = web_sys::window() {
            let _ =
                window.add_event_listener_with_callback_and_bool("keydown", shortcut.as_ref().unchecked_ref(), true);
            let _ = window.add_event_listener_with_callback_and_bool("paste", paste.as_ref().unchecked_ref(), true);
        }
        Self {
            typing,
            pasted,
            shortcut: Some(shortcut),
            paste: Some(paste),
        }
    }

    /// Record whether the page has a field being typed in, as of the last frame.
    pub fn set_typing(&self, typing: bool) {
        self.typing.set(typing);
    }

    /// What was pasted since the last call, oldest first.
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.pasted.borrow_mut())
    }
}

impl Default for PasteListener {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for PasteListener {
    fn drop(&mut self) {
        let Some(window) = web_sys::window() else {
            return;
        };
        if let Some(listener) = self.shortcut.take() {
            let _ =
                window.remove_event_listener_with_callback_and_bool("keydown", listener.as_ref().unchecked_ref(), true);
        }
        if let Some(listener) = self.paste.take() {
            let _ =
                window.remove_event_listener_with_callback_and_bool("paste", listener.as_ref().unchecked_ref(), true);
        }
    }
}

/// Whether a canvas (the game or tool surface) is the web page's focused element, rather than a form field of the site.
fn canvas_focused() -> bool {
    web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.active_element())
        .is_some_and(|element| element.tag_name().eq_ignore_ascii_case("canvas"))
}

/// Whether a key press is the platform's paste shortcut (⌘V on Apple platforms, Ctrl+V elsewhere, without Alt). The
/// physical key counts too, so non-Latin layouts still match.
fn is_paste_shortcut(event: &web_sys::KeyboardEvent, apple: bool) -> bool {
    let command = if apple { event.meta_key() } else { event.ctrl_key() };
    command && !event.alt_key() && (event.key().eq_ignore_ascii_case("v") || event.code() == "KeyV")
}

/// Put `text` on the browser's clipboard. Call it while handling the key press or click that asked for it. It needs a
/// secure context (HTTPS or localhost); elsewhere the clipboard stays as it is.
pub fn write_clipboard(text: &str) {
    if let Some(window) = web_sys::window() {
        let _ = window.navigator().clipboard().write_text(text);
    }
}
