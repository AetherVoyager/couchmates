//! Posters, wide cards and the pages' small shared pieces, after the Flutter
//! app's widgets/poster.dart: a card grows a little under the pointer or
//! keyboard focus, its picture a little more.
use crate::{
    art::{Art, Kind, Look},
    buttons, fonts, icons, motion, palette,
};
use eframe::{
    egui::{
        Align, Align2, Color32, CursorIcon, FontId, Galley, Id, Layout, Painter, Pos2, Rect, Response, Role,
        ScrollArea, Sense, Shadow, Spinner, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, lerp, pos2,
        scroll_area::ScrollBarVisibility, text::LayoutJob, vec2,
    },
    epaint::Mesh,
};
use std::sync::Arc;

const RADIUS: u8 = 10;

/// Text wrapped to a width and cut after some rows. `spacing` is the line
/// height as a multiple of the size, or 0 for the font's own. 0 rows means
/// as many as it takes.
pub fn lines(
    p: &Painter,
    text: &str,
    font: FontId,
    ink: Color32,
    width: f32,
    rows: usize,
    spacing: f32,
) -> Arc<Galley> {
    let mut format = eframe::egui::TextFormat::simple(font.clone(), ink);
    if font.family == eframe::egui::FontFamily::Proportional {
        format.extra_letter_spacing = fonts::tracking(font.size);
    }
    if spacing > 0. {
        format.line_height = Some(font.size * spacing);
    }
    let mut job = LayoutJob::single_section(text.to_owned(), format);
    job.wrap.max_width = width.max(1.);
    job.wrap.max_rows = if rows == 0 { usize::MAX } else { rows };
    p.layout_job(job)
}

/// A fade from one colour to another, down or across a rectangle.
pub fn fade(p: &Painter, r: Rect, across: bool, stops: &[(f32, Color32)]) {
    let mut mesh = Mesh::default();
    for (at, color) in stops {
        let ends = if across {
            let x = r.left() + r.width() * at;
            [pos2(x, r.top()), pos2(x, r.bottom())]
        } else {
            let y = r.top() + r.height() * at;
            [pos2(r.left(), y), pos2(r.right(), y)]
        };
        ends.into_iter().for_each(|v| mesh.colored_vertex(v, *color));
    }
    for i in 0..stops.len().saturating_sub(1) as u32 * 2 {
        mesh.add_triangle(i, i + 1, i + 2);
    }
    p.add(mesh);
}

/// The dusk ridge shown where a title has no artwork. Its sky and direction
/// come from the title's id, so a title always looks the same.
pub fn horizon(p: &Painter, r: Rect, id: &str) {
    const INK: Color32 = Color32::from_rgb(0x10, 0x13, 0x26);
    const SKIES: [Color32; 5] = [
        Color32::from_rgb(0x94, 0x6B, 0xB7),
        Color32::from_rgb(0x43, 0x86, 0x98),
        Color32::from_rgb(0xC3, 0x74, 0x56),
        Color32::from_rgb(0x52, 0x69, 0xB8),
        Color32::from_rgb(0xAB, 0x57, 0x7E),
    ];
    let seed = id.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b.into()));
    let sky = SKIES[seed as usize % SKIES.len()];
    let p = p.with_clip_rect(r.intersect(p.clip_rect()));
    let ink = |t: f32| INK.lerp_to_gamma(sky, t);
    fade(&p, r, false, &[(0., ink(0.28)), (0.39, sky), (0.78, INK), (1., INK)]);
    let mut flip = seed % 2 == 1;
    let sun = if flip { 0.31 } else { 0.69 };
    let warm = Color32::from_rgba_unmultiplied(0xFF, 0xED, 0xD6, 0xBA);
    p.circle_filled(r.min + vec2(sun * r.width(), 0.29 * r.height()), r.width().min(r.height()) * 0.105, warm);
    for i in 0..3 {
        let y = 0.35 + i as f32 * 0.16;
        let color = ink(0.38 - 0.17 * i as f32);
        let mut mesh = Mesh::default();
        for (j, (x, up)) in [(0., 0.), (0.18, -0.07), (0.63, 0.09), (1., 0.02)].into_iter().enumerate() {
            let x = r.left() + r.width() * if flip { 1. - x } else { x };
            mesh.colored_vertex(pos2(x, r.top() + r.height() * (y + up)), color);
            mesh.colored_vertex(pos2(x, r.bottom()), color);
            if j > 0 {
                let v = j as u32 * 2;
                mesh.add_triangle(v - 2, v - 1, v);
                mesh.add_triangle(v - 1, v, v + 1);
            }
        }
        p.add(mesh);
        flip = !flip;
    }
}

/// What a card shows.
#[derive(Clone, Copy, Default)]
pub struct Card<'a> {
    /// Picks the drawing used when there is no artwork.
    pub id: &'a str,
    pub name: &'a str,
    pub url: Option<&'a str>,
    /// The line under the name, such as the year.
    pub note: Option<&'a str>,
    /// Write the name and note under the poster, as grids do.
    pub caption: bool,
    /// Watched fraction, drawn as a bar.
    pub progress: Option<f32>,
}

/// How far a card has grown, from 0 to 1.
fn grown(ui: &Ui, hit: &Response) -> f32 {
    ui.ctx().animate_bool_with_time(hit.id.with("grown"), hit.hovered() || hit.has_focus(), 0.2)
}

fn frame(ui: &Ui, r: Rect, grown: f32) {
    let p = ui.painter();
    let edge = Color32::from_white_alpha(31).lerp_to_gamma(palette::accent(), grown);
    p.rect_stroke(r, RADIUS, Stroke::new(1. + grown, edge), StrokeKind::Inside);
}

fn lift(ui: &Ui, r: Rect, grown: f32) {
    if grown > 0. {
        let color = Color32::from_black_alpha((138. * grown) as u8);
        ui.painter().add(Shadow { offset: [0, 6], blur: 16, spread: 0, color }.as_shape(r, RADIUS));
    }
}

fn bar(ui: &Ui, r: Rect, fraction: f32) {
    let p = ui.painter().with_clip_rect(r.with_min_y(r.bottom() - 4.).intersect(ui.clip_rect()));
    p.rect_filled(r, RADIUS, Color32::from_white_alpha(61));
    p.with_clip_rect(
        r.with_min_y(r.bottom() - 4.).with_max_x(r.left() + r.width() * fraction).intersect(ui.clip_rect()),
    )
    .rect_filled(r, RADIUS, palette::accent());
}

/// A title's poster. `extra` draws over the picture, such as a `chip` in the
/// top-left corner or a button along the bottom; it gets the picture's place.
/// Its buttons take their own clicks.
pub fn poster(ui: &mut Ui, art: &mut Art, card: Card, width: f32, extra: impl FnOnce(&mut Ui, Rect)) -> Response {
    let picture = vec2(width, width * 1.5);
    let words = if card.caption { 8. + 20. + if card.note.is_some() { 17. } else { 0. } } else { 0. };
    let (r, hit) = ui.allocate_exact_size(picture + vec2(0., words), Sense::click());
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, card.name));
    if hit.gained_focus() {
        hit.scroll_to_me(None);
    }
    if !ui.is_rect_visible(r.expand(12.)) {
        return hit;
    }
    let grown = grown(ui, &hit);
    let scale = if hit.is_pointer_button_down_on() { 0.98 } else { 1. + 0.035 * grown };
    let place = Rect::from_min_size(r.min, picture);
    let place = Rect::from_center_size(place.center(), place.size() * scale);
    lift(ui, place, grown);
    if !art.cover(ui, place, card.url, Look::new(Kind::Poster).radius(RADIUS).zoom(1. + 0.045 * grown)) {
        horizon(ui.painter(), place, card.id);
        let name = lines(ui.painter(), card.name, fonts::heading(18.), Color32::WHITE, width - 24., 3, 1.08);
        let mut y = place.center().y - name.size().y / 2.;
        for row in &name.rows {
            let line = lines(ui.painter(), &row.text(), fonts::heading(18.), Color32::WHITE, width, 1, 1.08);
            ui.painter().galley(pos2(place.center().x - line.size().x / 2., y), line.clone(), Color32::WHITE);
            y += line.size().y;
        }
    }
    if let Some(fraction) = card.progress {
        bar(ui, place, fraction);
    }
    frame(ui, place, grown);
    ui.push_id(card.id, |ui| extra(ui, place));
    if card.caption {
        let p = ui.painter();
        let name = lines(p, card.name, fonts::body(14.), Color32::WHITE, width, 1, 0.);
        p.galley(pos2(r.left(), r.top() + picture.y + 8.), name, Color32::WHITE);
        if let Some(note) = card.note {
            let note = lines(p, note, fonts::body(12.), palette::MUTED, width, 1, 0.);
            p.galley(pos2(r.left(), r.top() + picture.y + 28.), note, Color32::WHITE);
        }
        hit.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        hit.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(card.name)
    }
}

/// What the "in the library or not" chip says: words, icon and colour.
fn library_chip(owned: bool) -> (&'static str, char, Color32) {
    if owned {
        ("In library", icons::CHECK_CIRCLE, palette::accent())
    } else {
        ("Not in library", icons::ADD, palette::MUTED)
    }
}

/// Says in a row of facts whether the library has the title.
pub fn library_fact(ui: &mut Ui, owned: bool) {
    let (words, icon, color) = library_chip(owned);
    let (r, hit) = ui.allocate_exact_size(vec2(chip_width(ui.painter(), words), 22.), Sense::hover());
    hit.widget_info(|| WidgetInfo::labeled(Role::Label, true, words));
    chip(ui.painter(), r.min, words, icon, color);
}

/// Marks a poster on a shelf that mixes titles the library has with others.
/// The others are darker.
pub fn library_mark(ui: &Ui, picture: Rect, owned: bool) {
    let (words, icon, color) = library_chip(owned);
    if !owned {
        ui.painter().rect_filled(picture, RADIUS, Color32::from_black_alpha(120));
    }
    chip(ui.painter(), picture.min + vec2(8., 8.), words, icon, color);
}

/// The height `landscape` takes at a width.
pub fn landscape_height(width: f32) -> f32 {
    width * 9. / 16. + 26.
}

/// A wide card with the title's backdrop, for Continue watching.
pub fn landscape(ui: &mut Ui, art: &mut Art, card: Card, width: f32) -> Response {
    let (r, hit) = ui.allocate_exact_size(vec2(width, landscape_height(width)), Sense::click());
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, card.name));
    if hit.gained_focus() {
        hit.scroll_to_me(None);
    }
    if !ui.is_rect_visible(r.expand(12.)) {
        return hit;
    }
    let grown = grown(ui, &hit);
    let place = r.with_max_y(r.top() + width * 9. / 16.);
    let place = Rect::from_center_size(place.center(), place.size() * (1. + 0.035 * grown));
    lift(ui, place, grown);
    let look = Look::new(Kind::Wide).radius(RADIUS).align(0.5, 0.).zoom(1. + 0.045 * grown);
    if !art.cover(ui, place, card.url, look) {
        horizon(ui.painter(), place, card.id);
    }
    let p = ui.painter();
    let low = place.shrink(1.);
    fade(p, low, false, &[(0.4, Color32::TRANSPARENT), (0.97, Color32::from_black_alpha(222))]);
    let name = lines(p, card.name, fonts::semibold(16.), Color32::WHITE, place.width() - 24., 1, 0.);
    p.galley(pos2(place.left() + 12., place.bottom() - 14. - name.size().y), name, Color32::WHITE);
    if grown > 0. {
        let at = place.center() + vec2(0., (1. - grown) * 8.);
        p.circle(
            at,
            21.,
            Color32::from_black_alpha((138. * grown) as u8),
            Stroke::new(1., Color32::from_white_alpha((138. * grown) as u8)),
        );
        icons::paint(p, at, 30., icons::PLAY_ARROW, Color32::WHITE.gamma_multiply(grown));
    }
    if let Some(fraction) = card.progress {
        bar(ui, place, fraction);
    }
    frame(ui, place, grown);
    if let Some(note) = card.note {
        let p = ui.painter();
        let note = lines(p, note, fonts::body(12.), palette::MUTED, width, 1, 0.);
        p.galley(pos2(r.left(), r.bottom() - 20.), note, Color32::WHITE);
    }
    hit.on_hover_cursor(CursorIcon::PointingHand)
}

/// Captioned posters in as many columns as fit, filling the width. `cell`
/// draws the poster with the given index at the given width. Only the rows on
/// screen are drawn.
pub fn grid(ui: &mut Ui, base: f32, count: usize, mut cell: impl FnMut(&mut Ui, usize, f32)) {
    const GAP: f32 = 14.;
    let total = ui.available_width();
    let columns = (total / (base + 24. + GAP)).ceil().max(1.) as usize;
    let width = (total - GAP * (columns - 1) as f32) / columns as f32;
    let pitch = width * 1.5 + 45. + 24.;
    let rows = count.div_ceil(columns);
    let (area, _) = ui.allocate_exact_size(vec2(total, (rows as f32 * pitch - 24.).max(0.)), Sense::hover());
    for row in 0..rows {
        let top = area.top() + row as f32 * pitch;
        let strip = Rect::from_min_size(pos2(area.left(), top), vec2(total, pitch));
        if !ui.is_rect_visible(strip.expand(20.)) {
            continue;
        }
        for i in row * columns..((row + 1) * columns).min(count) {
            let x = area.left() + (i % columns) as f32 * (width + GAP);
            let place = Rect::from_min_size(pos2(x, top), vec2(width, pitch - 24.));
            ui.scope_builder(UiBuilder::new().id_salt(i).max_rect(place), |ui| cell(ui, i, width));
        }
    }
}

/// How wide `chip` is with this label.
pub fn chip_width(p: &Painter, label: &str) -> f32 {
    lines(p, label, fonts::body(11.), Color32::WHITE, f32::INFINITY, 1, 0.).size().x + 31.
}

/// A small dark label over a poster, with its top-left corner at `at`.
pub fn chip(p: &Painter, at: Pos2, label: &str, icon: char, color: Color32) -> Rect {
    let text = lines(p, label, fonts::body(11.), color, f32::INFINITY, 1, 0.);
    let r = Rect::from_min_size(at, vec2(text.size().x + 31., 22.));
    p.rect_filled(r, 6, Color32::from_black_alpha(199));
    icons::paint(p, pos2(r.left() + 13.5, r.center().y), 13., icon, color);
    p.galley(pos2(r.left() + 24., r.center().y - text.size().y / 2.), text, color);
    r
}

/// A message in the middle of an empty or failed page. True when the user
/// asks to try again.
pub fn message(ui: &mut Ui, icon: char, text: &str, retry: bool) -> bool {
    let area = ui.available_rect_before_wrap();
    let screen = ui.ctx().content_rect();
    let height = (screen.bottom() - area.top() - 24.).max(260.);
    let (r, _) = ui.allocate_exact_size(vec2(area.width(), height), Sense::hover());
    let p = ui.painter().clone();
    let width = (r.width() - 64.).min(456.);
    let words = lines(&p, text, fonts::body(16.), Color32::WHITE, width, 0, 1.45);
    let rows = words.rows.len().max(1);
    let total = 60. + rows as f32 * 23.2 + if retry { 56. } else { 0. };
    let mut y = r.center().y - total / 2.;
    icons::paint(&p, pos2(r.center().x, y + 24.), 48., icon, palette::MUTED);
    y += 60.;
    for row in &words.rows {
        p.text(pos2(r.center().x, y), Align2::CENTER_TOP, row.text().trim_end(), fonts::body(16.), Color32::WHITE);
        y += 23.2;
    }
    if !retry {
        return false;
    }
    let spot = Rect::from_center_size(pos2(r.center().x, y + 36.), vec2(120., 40.));
    ui.scope_builder(UiBuilder::new().max_rect(spot).layout(Layout::top_down(Align::Center)), |ui| {
        buttons::outlined(ui, None, "Try again").clicked()
    })
    .inner
}

/// The page's own spinner, in the middle of what is left of the window.
pub fn waiting(ui: &mut Ui) {
    let area = ui.available_rect_before_wrap();
    let bottom = ui.ctx().content_rect().bottom();
    let (r, _) = ui.allocate_exact_size(vec2(area.width(), (bottom - area.top() - 24.).max(120.)), Sense::hover());
    ui.put(Rect::from_center_size(r.center(), vec2(36., 36.)), Spinner::new().size(36.).color(palette::accent()));
}

/// Lay a block out from its top while its bottom edge stays at `bottom`, as
/// text over the foot of a picture does. Its height comes from the last frame.
pub fn rest_on(ui: &mut Ui, id: Id, place: Rect, opacity: f32, add: impl FnOnce(&mut Ui)) {
    let tall = ui.data(|d| d.get_temp::<f32>(id));
    let top = place.bottom() - tall.unwrap_or(0.);
    let mut block = ui.new_child(UiBuilder::new().id_salt(id).max_rect(place.with_min_y(top)));
    block.set_opacity(if tall.is_some() { opacity } else { 0. });
    block.spacing_mut().item_spacing.y = 0.;
    add(&mut block);
    let used = block.min_rect().height();
    if tall != Some(used) {
        ui.data_mut(|d| d.insert_temp(id, used));
        ui.ctx().request_repaint();
    }
}

/// A title's lettering, or its name in large type when it has none.
pub fn lettering(ui: &mut Ui, art: &mut Art, logo: Option<&str>, name: &str, most: Vec2, size: f32) {
    let width = ui.available_width();
    let most = most.min(vec2(width, f32::INFINITY));
    if !art.missing(ui.ctx(), logo, Kind::Logo) {
        // Its room is kept while it loads, so nothing below it jumps.
        let picture = art.get(ui.ctx(), logo, Kind::Logo);
        let fitted = picture.as_ref().map_or(most, |p| p.size * (most / p.size).min_elem());
        let (r, hit) = ui.allocate_exact_size(vec2(width, fitted.y), Sense::hover());
        hit.widget_info(|| WidgetInfo::labeled(Role::Label, true, name));
        art.cover(ui, Rect::from_min_size(r.min, fitted), logo.filter(|_| picture.is_some()), Look::new(Kind::Logo));
        return;
    }
    let words = lines(ui.painter(), name, fonts::display(size), Color32::WHITE, width, 2, 1.04);
    let (r, hit) = ui.allocate_exact_size(vec2(width, words.size().y), Sense::hover());
    hit.widget_info(|| WidgetInfo::labeled(Role::Label, true, name));
    ui.painter().galley(r.min, words, Color32::WHITE);
}

/// Wrapped text as one block of its own height. True when it was cut.
pub fn paragraph(ui: &mut Ui, text: &str, font: FontId, ink: Color32, rows: usize, spacing: f32) -> bool {
    let words = lines(ui.painter(), text, font, ink, ui.available_width(), rows, spacing);
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), words.size().y), Sense::hover());
    hit.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    let cut = words.elided;
    ui.painter().galley(r.min, words, ink);
    cut
}

/// A titled row of cards that scrolls sideways, with round arrows at its ends
/// under the pointer. True when the user asks for all of it.
pub fn shelf(
    ui: &mut Ui,
    title: &str,
    more: bool,
    count: usize,
    height: f32,
    mut card: impl FnMut(&mut Ui, usize),
) -> bool {
    const HEAD: f32 = 54.;
    // Room for the hover zoom and its shadow.
    const BLEED: f32 = 14.;
    let width = ui.available_width();
    let gutter = palette::gutter(width);
    let (full, _) = ui.allocate_exact_size(vec2(width, HEAD + height + BLEED * 2.), Sense::hover());
    if !ui.is_rect_visible(full) {
        return false;
    }
    let id = ui.scope_id().with(("shelf", title));
    let over = ui.rect_contains_pointer(full);
    let middle = full.top() + 14. + 20.;
    let name = lines(ui.painter(), title, fonts::heading(22.), Color32::WHITE, width - gutter * 2. - 100., 1, 0.);
    let name_width = name.size().x;
    ui.painter().galley(pos2(full.left() + gutter, middle - name.size().y / 2.), name, Color32::WHITE);
    let mut all = false;
    if more {
        let r = Rect::from_min_size(pos2(full.left() + gutter + name_width + 10., middle - 16.), vec2(86., 32.));
        let hit = ui.interact(r, id.with("all"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("See all: {title}")));
        let ink = if over { palette::accent() } else { palette::FAINT };
        let p = ui.painter();
        if hit.hovered() || hit.has_focus() {
            p.rect_filled(r, RADIUS, palette::accent().gamma_multiply(0.1));
        }
        p.text(r.left_center() + vec2(12., 0.), Align2::LEFT_CENTER, "See all", fonts::semibold(14.), ink);
        icons::paint(p, r.right_center() - vec2(16., 0.), 18., icons::CHEVRON_RIGHT, ink);
        all = hit.clicked();
    }

    let row = full.with_min_y(full.top() + HEAD);
    let now = ui.input(|i| i.time);
    let glide = ui.data(|d| d.get_temp::<(f32, f32, f64)>(id));
    let mut area = ScrollArea::horizontal()
        .id_salt(id)
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
        .auto_shrink(false);
    if let Some((from, to, since)) = glide {
        let t = (now - since) as f32 / 0.42;
        area = area.horizontal_scroll_offset(lerp(from..=to, motion::settle(t)));
        if t >= 1. {
            ui.data_mut(|d| d.remove_temp::<(f32, f32, f64)>(id));
        }
        ui.ctx().request_repaint();
    }
    let out = ui
        .scope_builder(UiBuilder::new().max_rect(row), |ui| {
            area.show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(BLEED);
                ui.horizontal_top(|ui| {
                    ui.add_space(gutter);
                    for i in 0..count {
                        if i > 0 {
                            ui.add_space(12.);
                        }
                        ui.push_id(i, |ui| card(ui, i));
                    }
                    ui.add_space(gutter);
                });
            })
        })
        .inner;
    let (at, view) = (out.state.clamped_offset().x, out.inner_rect.width());
    let end = (out.content_size.x - view).max(0.);
    let shown = ui.ctx().animate_bool_with_time(id.with("over"), over, 0.2);
    for (icon, x, step, wanted) in [
        (icons::CHEVRON_LEFT, row.left() + 31., -0.85, at > 1.),
        (icons::CHEVRON_RIGHT, row.right() - 31., 0.85, at < end - 1.),
    ] {
        if !wanted || shown == 0. {
            continue;
        }
        let spot = Rect::from_center_size(pos2(x, row.center().y), vec2(46., 46.));
        let hit = ui.interact(spot, id.with(icon), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let p = ui.painter();
        let lit = |c: Color32| c.gamma_multiply(shown);
        p.add(
            Shadow { offset: [0, 3], blur: 12, spread: 0, color: lit(Color32::from_black_alpha(150)) }
                .as_shape(spot, 23),
        );
        let fill = palette::BACKGROUND.gamma_multiply(if hit.hovered() { 0.95 } else { 0.78 });
        p.circle(spot.center(), 23., lit(fill), Stroke::new(1., lit(Color32::from_white_alpha(51))));
        icons::paint(p, spot.center(), 30., icon, lit(Color32::WHITE));
        if hit.clicked() {
            let to = (at + step * view).clamp(0., end);
            ui.data_mut(|d| d.insert_temp(id, (at, to, now)));
            ui.ctx().request_repaint();
        }
    }
    all
}
