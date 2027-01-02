// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Text fields that do more than hold text, such as a code editor with its own keys, completion, and undo history.
//!
//! A page handles input as it arrives, before the app builds its next frame, so an app cannot change what a key does
//! from its build alone. A [`FieldEditor`] is called in between, in input order, however many keys one frame takes.

use std::cell::RefCell;
use std::rc::Rc;

use ruin::Document;
use ruin::document::{
    KeyEvent,
    NodeId,
    User,
};

/// What extends one text field while its author types in it. Set with [`GamePage::set_field_editors`].
///
/// [`GamePage::set_field_editors`]: crate::GamePage::set_field_editors
pub trait FieldEditor {
    /// A key goes down in the field. Return `true` to keep it: then neither the field nor anything else acts on it.
    fn key(&mut self, page: &mut Document, key: &KeyEvent<'_>) -> bool;

    /// The field took input that can have changed its text or selection. Input that did neither is reported too.
    fn edited(&mut self, page: &mut Document);
}

/// A field editor shared by the page, which calls it with input, and the code that builds its field.
pub type SharedFieldEditor = Rc<RefCell<dyn FieldEditor>>;

/// The page's field editors, by their fields.
#[derive(Default)]
pub(crate) struct FieldEditors(Vec<(NodeId, SharedFieldEditor)>);

impl FieldEditors {
    pub(crate) fn set(&mut self, editors: Vec<(NodeId, SharedFieldEditor)>) {
        self.0 = editors;
    }

    /// The editor of the field being typed in.
    fn active(&self, page: &Document) -> Option<SharedFieldEditor> {
        let field = page.editing(User::FIRST)?;
        self.0.iter().find(|(node, _)| *node == field).map(|(_, editor)| Rc::clone(editor))
    }

    /// Offer `key` going down to the active editor; returns whether it kept it.
    pub(crate) fn key(&self, page: &mut Document, key: &KeyEvent<'_>) -> bool {
        key.down && self.active(page).is_some_and(|editor| editor.borrow_mut().key(page, key))
    }

    pub(crate) fn edited(&self, page: &mut Document) {
        if let Some(editor) = self.active(page) {
            editor.borrow_mut().edited(page);
        }
    }
}
