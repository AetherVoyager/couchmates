//! Buttons in the Flutter app's shapes: the white Play, the glass ones over
//! artwork, and the filled, outlined and text buttons of pages and dialogs.
//! Sizes are those Flutter uses on Windows, which are smaller than on phones.
use crate::{fonts, icons, palette};
use eframe::egui::{
    Color32, CursorIcon, FontId, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};

struct Shape {
    fill: Color32,
    ink: Color32,
    edge: Color32,
    hover: Color32,
    height: f32,
    icon: f32,
    /// Space beside the content: left with an icon, left without, right.
    pad: [f32; 3],
    font: FontId,
}

fn draw(ui: &mut Ui, icon: Option<char>, text: &str, shape: Shape) -> Response {
    let enabled = ui.is_enabled();
    let galley = ui.painter().layout_no_wrap(text.to_owned(), shape.font.clone(), shape.ink);
    let gap = if text.is_empty() { 0. } else { 8. };
    let lead = if icon.is_some() { shape.pad[0] + shape.icon + gap } else { shape.pad[1] };
    let (r, hit) = ui.allocate_exact_size(vec2(lead + galley.size().x + shape.pad[2], shape.height), Sense::click());
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    let p = ui.painter();
    let hot = enabled && (hit.hovered() || hit.has_focus());
    let fade = if enabled { 1. } else { 0.45 };
    p.rect(r, palette::RADIUS, shape.fill.gamma_multiply(fade), Stroke::new(1., shape.edge), StrokeKind::Inside);
    if hot {
        p.rect_filled(r, palette::RADIUS, shape.hover);
    }
    if hit.has_focus() {
        p.rect_stroke(r.expand(2.), palette::RADIUS + 2, (2., palette::accent()), StrokeKind::Outside);
    }
    let ink = shape.ink.gamma_multiply(fade);
    if let Some(icon) = icon {
        icons::paint(p, pos2(r.left() + shape.pad[0] + shape.icon / 2., r.center().y), shape.icon, icon, ink);
    }
    p.galley_with_override_text_color(pos2(r.left() + lead, r.center().y - galley.size().y / 2.), galley, ink);
    if enabled { hit.on_hover_cursor(CursorIcon::PointingHand) } else { hit }
}

/// The white call to action: Play, Resume or Request.
pub fn play(ui: &mut Ui, icon: char, text: &str) -> Response {
    let size = if icon == icons::PLAY_ARROW { 30. } else { 24. };
    let shape = Shape {
        fill: Color32::WHITE,
        ink: palette::BACKGROUND,
        edge: Color32::TRANSPARENT,
        hover: Color32::from_black_alpha(22),
        height: 42.,
        icon: size,
        pad: [18., 26., 26.],
        font: fonts::bold(16.),
    };
    draw(ui, Some(icon), text, shape)
}

/// A translucent button over artwork.
pub fn glass(ui: &mut Ui, icon: char, text: &str) -> Response {
    let shape = Shape {
        fill: Color32::from_white_alpha(41),
        ink: Color32::WHITE,
        edge: Color32::from_white_alpha(56),
        hover: Color32::from_white_alpha(22),
        height: 50.,
        icon: 22.,
        pad: [18., 22., 22.],
        font: fonts::semibold(16.),
    };
    draw(ui, Some(icon), text, shape)
}

fn plain(fill: Color32, ink: Color32, edge: Color32) -> Shape {
    Shape {
        fill,
        ink,
        edge,
        hover: ink.gamma_multiply(0.1),
        height: 32.,
        icon: 18.,
        pad: [16., 24., 24.],
        font: fonts::semibold(14.),
    }
}

/// A page's or dialog's main action, in the accent colour.
pub fn filled(ui: &mut Ui, icon: Option<char>, text: &str) -> Response {
    draw(ui, icon, text, plain(palette::accent(), palette::on_accent(), Color32::TRANSPARENT))
}
/// A solid action that isn't the page's main one.
pub fn tonal(ui: &mut Ui, icon: Option<char>, text: &str) -> Response {
    draw(ui, icon, text, plain(palette::TONAL, palette::ON_TONAL, Color32::TRANSPARENT))
}
/// A quieter action.
pub fn outlined(ui: &mut Ui, icon: Option<char>, text: &str) -> Response {
    draw(ui, icon, text, plain(Color32::TRANSPARENT, palette::accent(), palette::EDGE))
}
/// An outlined action in red, such as signing out.
pub fn danger(ui: &mut Ui, icon: Option<char>, text: &str) -> Response {
    draw(ui, icon, text, plain(Color32::TRANSPARENT, palette::ERROR, palette::EDGE))
}
/// The quietest action: just words, in the accent or another colour.
pub fn text(ui: &mut Ui, icon: Option<char>, text: &str, ink: Color32) -> Response {
    let shape = Shape {
        pad: [12., 12., if icon.is_some() { 16. } else { 12. }],
        ..plain(Color32::TRANSPARENT, ink, Color32::TRANSPARENT)
    };
    draw(ui, icon, text, shape)
}
/// The small dark button over the bottom of a poster, such as Request.
pub fn over_poster(ui: &mut Ui, icon: char, text: &str) -> Response {
    let shape = Shape { ..plain(Color32::from_black_alpha(222), Color32::WHITE, Color32::from_white_alpha(20)) };
    draw(ui, Some(icon), text, shape)
}

/// A round outlined icon button over artwork. White while it is on.
pub fn round(ui: &mut Ui, icon: char, tooltip: &str, on: bool) -> Response {
    circle(ui, icon, 46., 24., tooltip, on, Color32::from_white_alpha(77))
}
/// The round dark Back button of a title's page.
pub fn back(ui: &mut Ui, tooltip: &str) -> Response {
    circle(ui, icons::ARROW_BACK, 40., 24., tooltip, false, Color32::TRANSPARENT)
}
fn circle(ui: &mut Ui, icon: char, size: f32, glyph: f32, tooltip: &str, on: bool, edge: Color32) -> Response {
    let (r, hit) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, tooltip));
    let hot = hit.hovered() || hit.has_focus();
    let p = ui.painter();
    let (fill, ink) =
        if on { (Color32::WHITE, Color32::BLACK) } else { (Color32::from_black_alpha(110), Color32::WHITE) };
    p.circle(r.center(), size / 2. - 0.5, fill, Stroke::new(1., edge));
    if hot {
        p.circle_filled(r.center(), size / 2., ink.gamma_multiply(0.14));
    }
    if hit.has_focus() {
        p.circle_stroke(r.center(), size / 2. + 2., (2., palette::accent()));
    }
    icons::paint(p, r.center(), glyph, icon, ink);
    hit.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tooltip)
}

/// Rounded pills in one capsule, one of them chosen: seasons and page
/// sections. Gives back the one that was clicked.
pub fn segments(ui: &mut Ui, id: &str, names: &[String], current: usize, bright: bool) -> Option<usize> {
    let font = fonts::semibold(14.);
    let widths: Vec<f32> = names
        .iter()
        .map(|n| ui.painter().layout_no_wrap(n.clone(), font.clone(), Color32::WHITE).size().x + 34.)
        .collect();
    let (r, _) = ui.allocate_exact_size(vec2(widths.iter().sum::<f32>() + 10., 48.), Sense::hover());
    let p = ui.painter().clone();
    let back = if bright { Color32::from_white_alpha(17) } else { Color32::from_black_alpha(66) };
    p.rect(r, 24, back, (1., Color32::from_white_alpha(31)), StrokeKind::Inside);
    let at = |i: usize| r.left() + 5. + widths[..i].iter().sum::<f32>();
    // The chosen pill slides to its place.
    let id = ui.scope_id().with(id);
    let current = current.min(names.len().saturating_sub(1));
    let left = ui.ctx().animate_value_with_time(id.with("x"), at(current) - r.left(), 0.24) + r.left();
    let width = ui.ctx().animate_value_with_time(id.with("w"), widths.get(current).copied().unwrap_or(0.), 0.24);
    let pill = Rect::from_min_size(pos2(left, r.top() + 5.), vec2(width, 38.));
    if bright {
        p.rect_filled(pill, 19, Color32::WHITE);
    } else {
        p.rect(pill, 19, Color32::from_white_alpha(46), (1., Color32::from_white_alpha(61)), StrokeKind::Inside);
    }
    let mut picked = None;
    for (i, name) in names.iter().enumerate() {
        let part = Rect::from_min_size(pos2(at(i), r.top() + 5.), vec2(widths[i], 38.));
        let hit = ui.interact(part, id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        hit.widget_info(|| WidgetInfo::selected(Role::Tab, true, i == current, name));
        if hit.has_focus() {
            p.rect_stroke(part, 19, (2., palette::accent()), StrokeKind::Inside);
        }
        let ink = match (i == current, bright) {
            (true, true) => Color32::BLACK,
            (true, false) => Color32::WHITE,
            _ if hit.hovered() => Color32::WHITE,
            _ => Color32::from_white_alpha(if bright { 230 } else { 153 }),
        };
        p.text(part.center(), eframe::egui::Align2::CENTER_CENTER, name, font.clone(), ink);
        if hit.clicked() {
            picked = Some(i);
        }
    }
    picked
}
