//! Fonts bundled into the binary, so text looks the same on every machine
//! (system variable fonts may not expose their weights to GPUI).
//!
//! To bundle another family: drop its static TTF/OTF files (one per weight /
//! style) plus its licence under `assets/fonts/<family>/`, add a
//! [`FontFamily`] entry to [`BUNDLED`], and reference its `name` from
//! `theme.rs`.

use gpui::App;
use std::borrow::Cow;

pub struct FontFamily {
    /// Family name as stored in the font files (what `font()` looks up).
    pub name: &'static str,
    pub files: &'static [&'static [u8]],
}

macro_rules! font_files {
    ($dir:literal: $($file:literal),+ $(,)?) => {
        &[$(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/fonts/", $dir, "/", $file))),+]
    };
}

pub const INTER: FontFamily = FontFamily {
    name: "Inter",
    files: font_files!("inter":
        "Inter-Regular.ttf",
        "Inter-Italic.ttf",
        "Inter-SemiBold.ttf",
        "Inter-SemiBoldItalic.ttf",
        "Inter-Bold.ttf",
        "Inter-BoldItalic.ttf",
    ),
};

pub const BUNDLED: &[FontFamily] = &[INTER];

/// Registers every bundled font with GPUI's text system.
pub fn register(cx: &mut App) {
    let files = BUNDLED
        .iter()
        .flat_map(|f| f.files.iter().map(|b| Cow::Borrowed(*b)))
        .collect();
    if let Err(e) = cx.text_system().add_fonts(files) {
        log::warn!("bundled fonts unavailable: {e}");
    }
}
