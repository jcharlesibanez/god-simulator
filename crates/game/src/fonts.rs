//! Typefaces: Roman inscriptional capitals (Cinzel) for oceans, continents
//! and headings, and EB Garamond (upright and italic) for smaller places.
//! Both are under the SIL Open Font License (see assets/fonts/*-OFL.txt) and
//! are compiled into the executable, so there are no files to ship alongside it.

use bevy_egui::egui::{self, FontData, FontDefinitions, FontFamily, FontId, TextStyle};
use std::sync::Arc;

/// Font family names used across the UI.
pub const ROMAN: &str = "roman";
pub const GARAMOND: &str = "garamond";
pub const GARAMOND_ITALIC: &str = "garamond-italic";

/// A font of the named family.
// Rust: `FontFamily::Name` holds an Arc<str>; `.into()` converts the &str into one.
pub fn font(family: &str, size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(family.into()))
}

/// Registers the typefaces with egui and makes headings Roman.
pub fn install(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    // Rust: include_bytes! embeds the file's bytes into the program at compile time, as a &'static [u8; N].
    let files: [(&str, &'static [u8]); 3] = [
        ("cinzel", include_bytes!("../assets/fonts/Cinzel.ttf")),
        ("eb-garamond", include_bytes!("../assets/fonts/EBGaramond.ttf")),
        ("eb-garamond-italic", include_bytes!("../assets/fonts/EBGaramond-Italic.ttf")),
    ];
    for (name, bytes) in files {
        // Rust: Arc shares one copy of the font data between egui's internals without copying the bytes.
        defs.font_data.insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    }
    // Each family falls back to egui's default fonts for any character the typeface lacks (symbols, emoji).
    let fallback = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    // Rust: a closure building a family's font list: its own typeface first, then the fallbacks.
    let family = |first: &str| {
        let mut v = vec![first.to_owned()];
        v.extend(fallback.iter().cloned());
        v
    };
    defs.families.insert(FontFamily::Name(ROMAN.into()), family("cinzel"));
    defs.families.insert(FontFamily::Name(GARAMOND.into()), family("eb-garamond"));
    defs.families.insert(FontFamily::Name(GARAMOND_ITALIC.into()), family("eb-garamond-italic"));
    ctx.set_fonts(defs);
    // Headings (panel titles, window headings) in Roman capitals.
    ctx.all_styles_mut(|style| {
        style.text_styles.insert(TextStyle::Heading, font(ROMAN, 21.0));
    });
}
