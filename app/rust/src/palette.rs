//! The colours of the Flutter app's "Cinema" theme (app/ui/lib/theme.dart):
//! indigo-black surfaces from the logo tile and an accent the user picks.
use eframe::egui::Color32;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

const fn rgb(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

pub const BACKGROUND: Color32 = rgb(0x0D0E18);
pub const PANE: Color32 = rgb(0x090A12);
/// Text fields.
pub const LOW: Color32 = rgb(0x121323);
pub const CARD: Color32 = rgb(0x181A2B);
/// Menus and dialogs.
pub const PANEL: Color32 = rgb(0x161828);
pub const HIGH: Color32 = rgb(0x1E2034);
pub const RAISED: Color32 = rgb(0x242740);
pub const TOOLTIP: Color32 = rgb(0x2A2D48);
/// Hairlines and quiet edges.
pub const OUTLINE: Color32 = rgb(0x2B2E47);
/// The edge of outlined buttons and fields.
pub const EDGE: Color32 = rgb(0x4A4E6C);
/// Solid buttons that aren't a page's main action, and their text.
pub const TONAL: Color32 = rgb(0x414659);
pub const ON_TONAL: Color32 = rgb(0xDDE1F9);
pub const MUTED: Color32 = rgb(0xAEB2CC);
pub const FAINT: Color32 = rgb(0x737896);
pub const ERROR: Color32 = rgb(0xFFB4AB);
pub const SUCCESS: Color32 = rgb(0x4CD08A);
/// The default accent, Periwinkle. Draw with `accent()`, which is the user's.
pub const ACCENT: Color32 = rgb(0x7C9CFF);
/// Dark text on a light accent. Draw with `on_accent()`.
pub const ON_ACCENT: Color32 = BACKGROUND;
/// The logo tile.
pub const TILE: Color32 = Color32::from_rgb(20, 18, 42);
/// Corner radius of cards, buttons and fields.
pub const RADIUS: u8 = 10;

/// Accents offered in Appearance.
pub const ACCENTS: [(&str, u32); 8] = [
    ("Periwinkle", 0x7C9CFF),
    ("Red", 0xE50914),
    ("Teal", 0x26A69A),
    ("Coral", 0xFF7A59),
    ("Amber", 0xFFB300),
    ("Rose", 0xE91E63),
    ("Violet", 0x9C27B0),
    ("Lime", 0x8BC34A),
];

static CHOSEN: AtomicU32 = AtomicU32::new(0x7C9CFF);
static BLACK: AtomicBool = AtomicBool::new(false);

/// Use the Appearance choices from now on.
pub fn choose(accent: u32, black: bool) {
    CHOSEN.store(accent, Relaxed);
    BLACK.store(black, Relaxed);
}

/// The accent colour the user picked.
pub fn accent() -> Color32 {
    rgb(CHOSEN.load(Relaxed))
}

/// Text on the accent: dark on light accents, white on dark ones.
pub fn on_accent() -> Color32 {
    let channel = |c: u8| {
        let c = f32::from(c) / 255.;
        if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let c = accent();
    let light = 0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b());
    // The threshold of Flutter's estimateBrightnessForColor.
    if (light + 0.05).powi(2) > 0.15 { ON_ACCENT } else { Color32::WHITE }
}

/// The page colour: indigo-black, or black for OLED screens.
pub fn background() -> Color32 {
    if BLACK.load(Relaxed) { Color32::BLACK } else { BACKGROUND }
}

/// The side margin of full-width pages, wider in big windows.
pub fn gutter(width: f32) -> f32 {
    if width >= 1100. { 48. } else { 24. }
}

/// A colour at part of its strength.
pub fn faded(color: Color32, alpha: f32) -> Color32 {
    color.gamma_multiply(alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_stays_readable_on_every_accent() {
        for (name, value) in ACCENTS {
            choose(value, false);
            let expected = if matches!(name, "Red" | "Teal" | "Rose" | "Violet") { Color32::WHITE } else { ON_ACCENT };
            assert_eq!(on_accent(), expected, "{name}");
        }
        choose(ACCENTS[0].1, false);
    }
}
