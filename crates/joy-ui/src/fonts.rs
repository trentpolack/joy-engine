// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! The engine's bundled typefaces, shared by the egui [`theme`](crate::theme) and game UI pages so each file is embedded
//! once. All are under the SIL Open Font License 1.1; the license texts sit beside the files in `fonts/`, and browser
//! builds ship them in `THIRD-PARTY-NOTICES.txt`.

/// Archivo's CSS family name.
pub const FAMILY_ARCHIVO: &str = "Archivo";
/// Archivo Black's CSS family name.
pub const FAMILY_ARCHIVO_BLACK: &str = "Archivo Black";
/// JetBrains Mono's CSS family name.
pub const FAMILY_JETBRAINS_MONO: &str = "JetBrains Mono";

// Archivo and Archivo Black, the HTML tools' type. Medium and Bold are official static weights from
// Omnibus-Type/Archivo.
pub(crate) const ARCHIVO_REGULAR: &[u8] = include_bytes!("../fonts/Archivo-Regular.ttf");
pub(crate) const ARCHIVO_MEDIUM: &[u8] = include_bytes!("../fonts/Archivo-Medium.ttf");
pub(crate) const ARCHIVO_SEMIBOLD: &[u8] = include_bytes!("../fonts/Archivo-SemiBold.ttf");
pub(crate) const ARCHIVO_BOLD: &[u8] = include_bytes!("../fonts/Archivo-Bold.ttf");
pub(crate) const ARCHIVO_BLACK: &[u8] = include_bytes!("../fonts/ArchivoBlack-Regular.ttf");
// Unmodified JetBrains Mono Regular (https://github.com/JetBrains/JetBrainsMono): a tall-x-height code face that stays
// legible at the console's and editors' small sizes.
pub(crate) const JETBRAINS_MONO_REGULAR: &[u8] = include_bytes!("../fonts/JetBrainsMono-Regular.ttf");

/// One embedded font file.
#[derive(Clone, Copy, Debug)]
pub struct FontFace {
    /// CSS family name; faces of one family differ by weight.
    pub family: &'static str,
    /// CSS weight, 400 for regular.
    pub weight: u16,
    /// The TrueType file's bytes.
    pub data: &'static [u8],
}

/// Every bundled face.
pub const FACES: [FontFace; 6] = [
    FontFace {
        family: FAMILY_ARCHIVO,
        weight: 400,
        data: ARCHIVO_REGULAR,
    },
    FontFace {
        family: FAMILY_ARCHIVO,
        weight: 500,
        data: ARCHIVO_MEDIUM,
    },
    FontFace {
        family: FAMILY_ARCHIVO,
        weight: 600,
        data: ARCHIVO_SEMIBOLD,
    },
    FontFace {
        family: FAMILY_ARCHIVO,
        weight: 700,
        data: ARCHIVO_BOLD,
    },
    FontFace {
        family: FAMILY_ARCHIVO_BLACK,
        weight: 400,
        data: ARCHIVO_BLACK,
    },
    FontFace {
        family: FAMILY_JETBRAINS_MONO,
        weight: 400,
        data: JETBRAINS_MONO_REGULAR,
    },
];
