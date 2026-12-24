//! The theme, Couchmates mark and original dusk artwork.
use couchmates_desktop::{fonts, palette};
use eframe::egui::*;

/// Page and section titles.
pub fn title(size: f32) -> FontId {
    fonts::heading(size)
}
/// Applies to every page, menu and popup.
pub fn theme(ctx: &Context) {
    ctx.all_styles_mut(style);
}
fn style(style: &mut Style) {
    use couchmates_desktop::palette::{CARD, OUTLINE, RADIUS, RAISED};
    for key in [TextStyle::Body, TextStyle::Button] {
        style.text_styles.insert(key, FontId::proportional(15.));
    }
    style.text_styles.insert(TextStyle::Heading, title(24.));
    style.spacing.item_spacing = vec2(12., 9.);
    style.spacing.button_padding = vec2(14., 8.);
    let v = &mut style.visuals;
    v.override_text_color = Some(Color32::from_rgb(236, 237, 245));
    v.panel_fill = palette::background();
    v.window_fill = CARD;
    v.window_stroke = Stroke::new(1., OUTLINE);
    v.window_corner_radius = CornerRadius::same(RADIUS + 2);
    v.menu_corner_radius = CornerRadius::same(RADIUS + 2);
    v.extreme_bg_color = Color32::from_rgb(0x12, 0x13, 0x23);
    v.selection.bg_fill = Color32::from_rgb(0x3A, 0x47, 0x80);
    v.selection.stroke = Stroke::new(1.5, palette::accent());
    for w in [
        &mut v.widgets.active,
        &mut v.widgets.hovered,
        &mut v.widgets.inactive,
        &mut v.widgets.noninteractive,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(RADIUS);
        w.expansion = 0.;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1., OUTLINE);
    v.widgets.hovered.bg_stroke = Stroke::new(1., palette::accent());
    v.widgets.inactive.weak_bg_fill = CARD;
    v.widgets.inactive.bg_fill = CARD;
    v.widgets.hovered.weak_bg_fill = RAISED;
    v.widgets.active.weak_bg_fill = RAISED;
    v.widgets.open.weak_bg_fill = RAISED;
}
/// The couch-cradle mark (a sofa holding a play button), as in the Flutter
/// app's couch_mark.dart and tool/make_logo.py.
pub fn mark(p: &Painter, center: Pos2, size: f32) {
    let at = |x: f32, y: f32| center + vec2(x - 50., y - 50.) * (size / 100.);
    for (x0, y0, x1, y1, r) in [
        (8., 34., 22., 74., 3.),
        (78., 34., 92., 74., 3.),
        (8., 60., 92., 74., 3.),
        (15., 70., 23., 82., 1.),
        (77., 70., 85., 82., 1.),
    ] {
        p.rect_filled(Rect::from_min_max(at(x0, y0), at(x1, y1)), r * size / 100., palette::accent());
    }
    p.add(Shape::convex_polygon(vec![at(40., 20.), at(40., 50.), at(66., 35.)], palette::accent(), Stroke::NONE));
}
/// Drop symbols the bundled fonts can't draw (emoji in stream names), which
/// otherwise show as empty boxes, and tidy the spacing left behind.
pub fn plain(text: &str) -> String {
    let kept: String = text
        .chars()
        .map(|c| if (c as u32) >= 0x2190 && !c.is_alphanumeric() && c != '·' { ' ' } else { c })
        .filter(|c| !matches!(*c as u32, 0xFE00..=0xFE0F | 0x200D))
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}
