//! Use the Mac's own system fonts (SF Pro, SF Mono) when they're there.
//!
//! They are read from macOS at start, not shipped with Corrode. SF Pro is a
//! *variable* font: one file with every weight, picked with the "wght" axis.
//! That gives us real bold text instead of just brighter text.

use eframe::egui::{
    self, FontData, FontFamily,
    epaint::text::{FontInsert, FontPriority, InsertFontFamily, VariationCoords},
};

const SF_PRO: &str = "/System/Library/Fonts/SFNS.ttf";
const SF_MONO: &str = "/System/Library/Fonts/SFNSMono.ttf";

/// Weight for bold text on the "wght" axis (400 = regular, 700 = bold).
const BOLD_WEIGHT: f32 = 640.0;

/// Install the system fonts. Returns `true` if SF Pro was found.
pub fn install(ctx: &egui::Context) -> bool {
    let mut found = false;
    for (name, path, family) in [
        ("sf-pro", SF_PRO, FontFamily::Proportional),
        ("sf-mono", SF_MONO, FontFamily::Monospace),
    ] {
        // `if let Ok(..)`: if the file is missing we just keep egui's font.
        if let Ok(bytes) = std::fs::read(path) {
            found |= family == FontFamily::Proportional;
            ctx.add_font(FontInsert::new(
                name,
                FontData::from_owned(bytes),
                vec![InsertFontFamily {
                    family,
                    // In front of egui's fonts. Those stay as fallback,
                    // e.g. for emoji that SF Pro doesn't have.
                    priority: FontPriority::Highest,
                }],
            ));
        }
    }
    found
}

/// Variation settings that make text bold.
pub fn bold() -> VariationCoords {
    VariationCoords::new([("wght", BOLD_WEIGHT)])
}
