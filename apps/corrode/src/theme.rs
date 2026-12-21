//! Colors and sizes. Everything visual that isn't layout lives here, so the
//! look can change in one place.

use eframe::egui::{self, Color32, FontFamily, FontId, TextStyle};

/// Corrode's accent: the ghost's pastel pink. Used sparingly.
pub const ACCENT: Color32 = Color32::from_rgb(244, 184, 200);
/// Symbols on the accent color.
pub const ON_ACCENT: Color32 = Color32::from_rgb(40, 28, 32);
/// The user's message bubbles: a quiet gray.
pub const BUBBLE: Color32 = Color32::from_rgb(52, 52, 56);
pub const BG: Color32 = Color32::from_rgb(26, 26, 26);
pub const SIDEBAR: Color32 = Color32::from_rgb(33, 33, 33);
pub const CARD: Color32 = Color32::from_rgb(42, 42, 42);
pub const CARD_STROKE: Color32 = Color32::from_rgb(60, 60, 60);
pub const HOVER: Color32 = Color32::from_rgb(44, 44, 44);
pub const PRESSED: Color32 = Color32::from_rgb(56, 56, 56);
pub const CARD_HOVER: Color32 = Color32::from_rgb(50, 50, 50);
pub const CHIP: Color32 = Color32::from_rgb(52, 52, 52);
pub const CHIP_HOVER: Color32 = Color32::from_rgb(62, 62, 62);
pub const CODE_BG: Color32 = Color32::from_rgb(46, 46, 46);
pub const TEXT: Color32 = Color32::from_rgb(232, 232, 232);
pub const WEAK: Color32 = Color32::from_rgb(140, 140, 140);
/// Destructive actions such as deleting: a soft red, not a loud one.
pub const DANGER: Color32 = Color32::from_rgb(235, 112, 104);
pub const GREEN: Color32 = Color32::from_rgb(90, 180, 110);
pub const LINK: Color32 = Color32::from_rgb(110, 160, 240);
pub const DIVIDER: Color32 = Color32::from_rgb(46, 46, 46);

/// Width of the conversation column, like a book page: easier to read.
pub const COLUMN_WIDTH: f32 = 760.0;

/// Apply the theme once at start.
pub fn apply(ctx: &egui::Context) {
    // `all_styles_mut` changes the style for light and dark mode alike.
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (
                TextStyle::Heading,
                FontId::new(26.0, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(15.0, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(14.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Small,
                FontId::new(12.5, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(13.5, FontFamily::Monospace),
            ),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        // egui's built-in animations (fold-outs, popups) take this long.
        style.animation_time = 0.18;

        let v = &mut style.visuals;
        v.dark_mode = true;
        v.panel_fill = BG;
        v.window_fill = CARD;
        v.extreme_bg_color = CARD;
        v.faint_bg_color = SIDEBAR;
        v.hyperlink_color = LINK;
        v.selection.bg_fill = ACCENT.gamma_multiply(0.30);
        v.selection.stroke.color = ACCENT;
        v.widgets.noninteractive.fg_stroke.color = TEXT;
        // ComboBox and other built-in widgets look like our chips.
        v.widgets.inactive.weak_bg_fill = CHIP;
        v.widgets.inactive.bg_fill = CHIP;
        v.widgets.inactive.bg_stroke = egui::Stroke::NONE;
        v.widgets.hovered.bg_stroke = egui::Stroke::NONE;
        v.widgets.hovered.bg_fill = CHIP_HOVER;
        v.widgets.hovered.weak_bg_fill = CHIP_HOVER;
        v.widgets.active.weak_bg_fill = PRESSED;
        v.popup_shadow = egui::Shadow::NONE;
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = 8.into();
        }
    });
}
