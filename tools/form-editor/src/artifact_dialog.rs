// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The Save and Export dialog (UI module): an explicit format, a file name, and
//! where the file goes. Contents are produced only when the author confirms; the platform's save dialog (natively) or
//! a download (browsers) then writes them through the authoring kit's `FileDialogs`. Escape, Cancel, ✕, or a click
//! outside closes it without writing. Cancelling the platform's save dialog keeps this dialog open and writes nothing,
//! and a failed write keeps it open with the error.

use joy_engine::development::page::{
    self,
    Action,
    PageFields,
    PageUi,
    TextField,
    Tone,
};

use crate::page_controls::{
    guidance,
    limit_length,
    pressed_backdrop,
    set_enabled,
};
use crate::session::{
    ArtifactFormat,
    EXPORT_FORMATS,
    SAVE_FORMATS,
};

/// Longest file name the dialog takes, in characters.
const NAME_LIMIT: usize = 160;

/// The dialog's name on the page, and its file name field's.
const DIALOG: &str = "artifact";
const NAME_CONTROL: &str = "artifact-name";

/// Which dialog is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArtifactKind {
    /// Save editable source (`.form`) or the FORM instance (`.forminst`).
    Save,
    /// Export the last accepted build.
    Export,
}

impl ArtifactKind {
    /// The dialog title and confirm button.
    pub fn title(self) -> &'static str {
        match self {
            Self::Save => "Save",
            Self::Export => "Export",
        }
    }

    /// The formats offered.
    pub fn formats(self) -> &'static [ArtifactFormat] {
        match self {
            Self::Save => &SAVE_FORMATS,
            Self::Export => &EXPORT_FORMATS,
        }
    }
}

/// The author confirmed a write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtifactRequest {
    /// Save or Export.
    pub kind: ArtifactKind,
    /// The chosen format.
    pub format: ArtifactFormat,
    /// The file name, with the format's extension.
    pub name: String,
}

/// One Save/Export dialog.
#[derive(Clone, Debug, Default)]
pub struct ArtifactDialog {
    kind: Option<ArtifactKind>,
    format: usize,
    name: String,
    error: Option<String>,
    writing: bool,
}

impl ArtifactDialog {
    /// Open with the first format selected and `stem` as the file name.
    pub fn open(&mut self, kind: ArtifactKind, stem: &str) {
        if self.kind.is_some() {
            return;
        }
        self.kind = Some(kind);
        self.format = 0;
        self.name = format!("{stem}.{}", kind.formats()[0].id);
        self.error = None;
        self.writing = false;
    }

    /// Whether the dialog is open.
    pub fn is_open(&self) -> bool {
        self.kind.is_some()
    }

    /// The open dialog's kind.
    pub fn kind(&self) -> Option<ArtifactKind> {
        self.kind
    }

    /// Choose a format by its extension (tests and keyboard flows).
    pub fn select_format(&mut self, id: &str) {
        if let Some(kind) = self.kind
            && let Some(index) = kind.formats().iter().position(|format| format.id == id)
        {
            self.format = index;
            self.name = with_extension(&self.name, kind.formats()[index].id);
        }
    }

    /// The write finished; close.
    pub fn completed(&mut self) {
        self.kind = None;
        self.writing = false;
    }

    /// The platform dialog was cancelled; stay open without an error.
    pub fn cancelled(&mut self) {
        self.writing = false;
    }

    /// Producing or writing failed; stay open with the message.
    pub fn failed(&mut self, message: impl Into<String>) {
        self.writing = false;
        self.error = Some(message.into());
    }

    /// Validate the name and return the request to write, or show why not.
    pub fn confirm(&mut self) -> Option<ArtifactRequest> {
        let kind = self.kind?;
        if self.writing {
            return None;
        }
        let format = kind.formats()[self.format];
        let mut name = self.name.trim().to_owned();
        if name.is_empty() || name.contains(['/', '\\', '\0']) {
            self.error = Some("Enter a file name without folder separators.".into());
            return None;
        }
        if !name.to_lowercase().ends_with(&format!(".{}", format.id)) {
            name.push('.');
            name.push_str(format.id);
        }
        self.error = None;
        self.writing = true;
        Some(ArtifactRequest {
            kind,
            format,
            name,
        })
    }

    /// Build the dialog when open; returns a confirmed request. `export_note` describes the build exports use.
    pub fn build(
        &mut self,
        ui: &mut PageUi<'_>,
        fields: &mut PageFields,
        export_note: &str,
    ) -> Option<ArtifactRequest> {
        // The page keeps the dialog while it is closed, so that closing it gives the keyboard back.
        let kind = self.kind.unwrap_or(ArtifactKind::Save);
        let mut open = self.is_open();
        let was_open = open;
        let writing = self.writing;
        let mut submitted = false;
        let mut cancelled = false;
        page::dialog(ui, DIALOG, kind.title(), &mut open, |ui| {
            let formats = kind.formats();
            ui.class("form-field").id("format").element("div", |ui| {
                ui.class("field-label").text("Format");
                let options = formats.iter().map(|format| (format.id, format.label));
                if let Some(id) = page::choice(ui, "artifact-format", formats[self.format].id, options) {
                    self.select_format(id);
                }
                guidance(ui, formats[self.format].description);
            });
            ui.class("form-field").id("name").element("div", |ui| {
                ui.class("field-label").text("File name");
                submitted = TextField::live(NAME_CONTROL, &mut self.name, "", ui);
                limit_length(ui, NAME_CONTROL, NAME_LIMIT);
                guidance(
                    ui,
                    if cfg!(target_arch = "wasm32") {
                        "Your browser controls the download folder. In Safari, choose “Ask for each download” in \
                         Settings → General → File download location to pick a folder each time."
                    } else {
                        "Choose the folder and file name in the save dialog."
                    },
                );
            });
            if kind == ArtifactKind::Export {
                guidance(ui, export_note);
            }
            if let Some(error) = &self.error {
                page::error(ui, "artifact-error", error);
            }
            ui.class("dialog-actions").id("actions").element("div", |ui| {
                cancelled = Action::new("artifact-cancel", "Cancel").enabled(!writing).clicked(ui);
                let confirm = Action::new("artifact-confirm", kind.title()).tone(Tone::Primary).enabled(!writing);
                submitted |= confirm.clicked(ui);
            });
        });
        if !was_open {
            return None;
        }
        set_enabled(ui, &format!("{DIALOG}-close"), !writing);

        // Escape, ×, and a press outside cancel like the Cancel button, except while a write is underway.
        if submitted {
            return self.confirm();
        }
        if !writing && (!open || cancelled || pressed_backdrop(ui, fields, DIALOG)) {
            self.kind = None;
        }
        None
    }
}

/// Replace a known artifact extension (or append one) for a newly chosen format.
fn with_extension(name: &str, extension: &str) -> String {
    let lower = name.to_lowercase();
    let stem = [".forminst", ".formlab", ".form", ".glb", ".obj", ".ply", ".json"]
        .iter()
        .find(|known| lower.ends_with(*known))
        .map_or(name, |known| &name[..name.len() - known.len()]);
    format!("{stem}.{extension}")
}
