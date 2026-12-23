//! Native typography, Couchmates mark and original dusk artwork.
use super::{ACCENT, BASE};
use eframe::egui::*;

pub fn fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let body = FontFamily::Proportional;
    for (name, bytes) in [
        ("Bricolage", include_bytes!("../../ui/assets/fonts/BricolageGrotesque-Medium.ttf").as_slice()),
        ("Display", include_bytes!("../../ui/assets/fonts/BricolageGrotesque-ExtraBold.ttf").as_slice()),
    ] {
        fonts.font_data.insert(name.into(), FontData::from_static(bytes).into());
    }
    let list = fonts.families.get_mut(&body).unwrap();
    list.insert(0, "Bricolage".into());
    let mut display = list.clone();
    display.insert(0, "Display".into());
    fonts.families.insert(FontFamily::Name("Display".into()), display);
    ctx.set_fonts(fonts);
}
pub fn title(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Display".into()))
}
pub fn theme(ui: &mut Ui) {
    use couchmates_desktop::palette::{CARD, OUTLINE, RADIUS, RAISED};
    let style = ui.style_mut();
    for key in [TextStyle::Body, TextStyle::Button] {
        style.text_styles.insert(key, FontId::proportional(15.));
    }
    style.text_styles.insert(TextStyle::Heading, title(24.));
    style.spacing.item_spacing = vec2(12., 9.);
    style.spacing.button_padding = vec2(14., 8.);
    let v = &mut style.visuals;
    v.override_text_color = Some(Color32::from_rgb(236, 237, 245));
    v.panel_fill = BASE;
    v.window_fill = CARD;
    v.window_stroke = Stroke::new(1., OUTLINE);
    v.window_corner_radius = CornerRadius::same(RADIUS + 2);
    v.menu_corner_radius = CornerRadius::same(RADIUS + 2);
    v.extreme_bg_color = Color32::from_rgb(0x12, 0x13, 0x23);
    v.selection.bg_fill = Color32::from_rgb(0x3A, 0x47, 0x80);
    v.selection.stroke = Stroke::new(1.5, ACCENT);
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
    v.widgets.hovered.bg_stroke = Stroke::new(1., ACCENT);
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
        p.rect_filled(Rect::from_min_max(at(x0, y0), at(x1, y1)), r * size / 100., ACCENT);
    }
    p.add(Shape::convex_polygon(vec![at(40., 20.), at(40., 50.), at(66., 35.)], ACCENT, Stroke::NONE));
}
/// The app icon: the mark on its rounded indigo-black tile.
pub fn logo(p: &Painter, rect: Rect) {
    p.rect_filled(rect, rect.width() * 0.22, couchmates_desktop::palette::TILE);
    mark(p, rect.center(), rect.width() * 0.78);
}

/// The bright call to action: white with dark text, like the Flutter app's.
pub fn primary(ui: &mut Ui, icon: Option<Glyph>, text: &str) -> Response {
    action(ui, icon, text, Color32::WHITE, Color32::from_rgb(20, 20, 30), Stroke::NONE)
}
/// A translucent action that sits on artwork.
pub fn secondary(ui: &mut Ui, icon: Option<Glyph>, text: &str) -> Response {
    action(
        ui,
        icon,
        text,
        Color32::from_white_alpha(28),
        Color32::WHITE,
        Stroke::new(1., Color32::from_white_alpha(60)),
    )
}
fn action(ui: &mut Ui, icon: Option<Glyph>, text: &str, fill: Color32, ink: Color32, stroke: Stroke) -> Response {
    let font = FontId::proportional(16.);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, ink);
    let pad = if icon.is_some() { 46. } else { 24. };
    let size = vec2(galley.size().x + pad + 22., 46.);
    let (r, hit) = ui.allocate_exact_size(size, Sense::click());
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    let lift = if hit.hovered() || hit.has_focus() { 1.12 } else { 1. };
    let fill = if fill == Color32::WHITE {
        if lift > 1. { Color32::from_rgb(222, 226, 255) } else { fill }
    } else {
        Color32::from_white_alpha((fill.a() as f32 * lift * 1.5) as u8)
    };
    let p = ui.painter();
    p.rect(r, couchmates_desktop::palette::RADIUS, fill, stroke, StrokeKind::Inside);
    if hit.has_focus() {
        p.rect_stroke(r.expand(2.), couchmates_desktop::palette::RADIUS + 2, (2., ACCENT), StrokeKind::Outside);
    }
    let mut x = r.left() + 22.;
    if let Some(icon) = icon {
        glyph(p, pos2(x + 9., r.center().y), icon, ink);
        x += 26.;
    }
    p.galley(pos2(x, r.center().y - galley.size().y / 2.), galley, ink);
    hit
}

#[derive(Clone, Copy)]
pub enum Glyph {
    Play,
    Plus,
    Check,
    Info,
    People,
    Back,
    Search,
    Down,
    Versions,
}
/// Small line icons drawn on a 20-unit grid around `c`.
pub fn glyph(p: &Painter, c: Pos2, icon: Glyph, ink: Color32) {
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| c + vec2(x, y)).collect(), (1.9, ink)));
    };
    match icon {
        Glyph::Play => {
            p.add(Shape::convex_polygon(
                vec![c + vec2(-5., -8.), c + vec2(-5., 8.), c + vec2(8., 0.)],
                ink,
                Stroke::NONE,
            ));
        }
        Glyph::Plus => {
            line(&[(-7., 0.), (7., 0.)]);
            line(&[(0., -7.), (0., 7.)]);
        }
        Glyph::Check => line(&[(-7., 0.), (-2., 5.), (7., -5.)]),
        Glyph::Info => {
            p.circle_stroke(c, 8., (1.7, ink));
            line(&[(0., -1.), (0., 4.5)]);
            p.circle_filled(c + vec2(0., -4.), 1.2, ink);
        }
        Glyph::People => {
            p.circle_stroke(c + vec2(-3., -4.), 3.5, (1.7, ink));
            p.circle_stroke(c + vec2(5., -3.), 2.6, (1.7, ink));
            line(&[(-9., 7.), (-9., 5.), (-6., 2.), (0., 2.), (3., 5.), (3., 7.)]);
            line(&[(5., 2.), (8., 4.), (8., 7.)]);
        }
        Glyph::Back => {
            line(&[(8., 0.), (-7., 0.)]);
            line(&[(-1., -6.), (-7., 0.), (-1., 6.)]);
        }
        Glyph::Search => {
            p.circle_stroke(c + vec2(-2., -2.), 5.5, (1.7, ink));
            line(&[(2., 2.), (7., 7.)]);
        }
        Glyph::Down => line(&[(-4., -2.), (0., 2.), (4., -2.)]),
        Glyph::Versions => {
            for y in [-5., 0., 5.] {
                line(&[(-7., y), (7., y)]);
            }
        }
    }
}
/// A round icon button on artwork, such as the details page's Back.
pub fn round(ui: &mut Ui, icon: Glyph, label: &str) -> Response {
    let (r, hit) = ui.allocate_exact_size(vec2(44., 44.), Sense::click());
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let hot = hit.hovered() || hit.has_focus();
    let p = ui.painter();
    p.circle_filled(r.center(), 21., Color32::from_black_alpha(if hot { 200 } else { 140 }));
    p.circle_stroke(r.center(), 21., (1., Color32::from_white_alpha(if hot { 140 } else { 70 })));
    glyph(p, r.center(), icon, Color32::WHITE);
    hit.on_hover_text(label)
}
/// A menu-bar tab: text with an accent underline when it is the current page.
pub fn tab(ui: &mut Ui, text: &str, active: bool, dot: bool, menu: bool) -> Response {
    let font = FontId::proportional(15.);
    let ink = if active { Color32::WHITE } else { couchmates_desktop::palette::MUTED };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, ink);
    let extra = if menu { 16. } else { 0. };
    let (r, hit) = ui.allocate_exact_size(vec2(galley.size().x + extra + 8., 40.), Sense::click());
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    let ink = if hit.hovered() || hit.has_focus() { Color32::WHITE } else { ink };
    let p = ui.painter();
    let top = pos2(r.left() + 4., r.center().y - galley.size().y / 2.);
    p.galley(top, galley.clone(), ink);
    if menu {
        glyph(p, pos2(r.right() - 9., r.center().y + 1.), Glyph::Down, ink);
    }
    if active {
        let y = r.center().y + galley.size().y / 2. + 6.;
        p.line_segment(
            [pos2(top.x + galley.size().x / 2. - 10., y), pos2(top.x + galley.size().x / 2. + 10., y)],
            (2.5, ACCENT),
        );
    }
    if dot {
        p.circle_filled(pos2(top.x + galley.size().x + 4., top.y + 2.), 3.5, ACCENT);
    }
    hit
}
/// The search pill of the menu bar.
pub fn search_pill(ui: &mut Ui, query: &mut String, width: f32) -> Response {
    let (r, _) = ui.allocate_exact_size(vec2(width, 38.), Sense::hover());
    let p = ui.painter();
    p.rect(r, 19., Color32::from_black_alpha(110), Stroke::new(1., Color32::from_white_alpha(45)), StrokeKind::Inside);
    glyph(p, pos2(r.left() + 20., r.center().y), Glyph::Search, couchmates_desktop::palette::MUTED);
    let field = Rect::from_min_max(pos2(r.left() + 36., r.top() + 4.), pos2(r.right() - 14., r.bottom() - 4.));
    ui.put(
        field,
        TextEdit::singleline(query).hint_text("Search movies and shows").frame(Frame::NONE).align(Align2::LEFT_CENTER),
    )
}
/// A circle with the user's initial, which opens the account menu.
pub fn avatar(ui: &mut Ui, name: &str) -> Response {
    let (r, hit) = ui.allocate_exact_size(vec2(38., 38.), Sense::click());
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Account"));
    let p = ui.painter();
    p.circle_filled(r.center(), 17., ACCENT);
    if hit.hovered() || hit.has_focus() {
        p.circle_stroke(r.center(), 19., (2., Color32::WHITE));
    }
    let initial = name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        initial,
        FontId::proportional(15.),
        couchmates_desktop::palette::ON_ACCENT,
    );
    hit.on_hover_text("Account")
}
/// A vertical fade over a rectangle, top colour to bottom colour.
pub fn fade(p: &Painter, r: Rect, top: Color32, bottom: Color32) {
    gradient(p, r, top, bottom);
}
/// A horizontal fade, left colour to right colour.
pub fn fade_across(p: &Painter, r: Rect, left: Color32, right: Color32) {
    let mut mesh = Mesh::default();
    for (v, c) in [(r.left_top(), left), (r.right_top(), right), (r.right_bottom(), right), (r.left_bottom(), left)] {
        mesh.colored_vertex(v, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 3, 0);
    p.add(mesh);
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
fn gradient(p: &Painter, r: Rect, a: Color32, b: Color32) {
    let mut mesh = Mesh::default();
    for v in [r.left_top(), r.right_top()] {
        mesh.colored_vertex(v, a)
    }
    for v in [r.right_bottom(), r.left_bottom()] {
        mesh.colored_vertex(v, b)
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 3, 0);
    p.add(mesh);
}
fn noise(i: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9e3779b9);
    x = (x ^ (x >> 16)).wrapping_mul(0x21f0aaad);
    (x ^ (x >> 15)) as f32 / u32::MAX as f32
}
pub fn landscape(ui: &Ui, r: Rect) {
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let at = |x: f32, y: f32| r.min + vec2(x * r.width(), y * r.height());
    let rgb = Color32::from_rgb;
    let stops = [
        (0., rgb(24, 32, 60)),
        (0.22, rgb(96, 74, 115)),
        (0.41, rgb(222, 103, 92)),
        (0.59, rgb(255, 184, 105)),
        (0.83, rgb(82, 68, 101)),
        (1., rgb(19, 21, 35)),
    ];
    for ab in stops.windows(2) {
        let [(y, a), (z, b)] = ab else { continue };
        gradient(&p, Rect::from_min_max(at(0., *y), at(1., *z)), *a, *b)
    }
    for i in 0..95 {
        p.circle_filled(
            at(noise(i), noise(i + 200) * 0.32),
            0.45 + noise(i + 400) * 0.65,
            Color32::from_white_alpha((noise(i + 930) * 155.) as u8),
        );
    }
    let sun = at(0.58, 0.445);
    let rad = r.width().min(r.height()) * 0.164;
    for i in (1..=12).rev() {
        p.circle_filled(sun, rad * (1. + i as f32 * 0.046), Color32::from_rgba_unmultiplied(255, 192, 84, 5));
    }
    p.circle_filled(sun, rad, rgb(255, 218, 136));
    // Mountain ridges are contiguous triangle strips. Slightly jagged silhouettes stay fixed across redraws.
    for (layer, (heights, color)) in [
        ([0.355, 0.398, 0.315, 0.39, 0.41, 0.474, 0.493, 0.455, 0.425, 0.382, 0.32], rgb(169, 78, 86)),
        ([0.38, 0.425, 0.458, 0.424, 0.485, 0.504, 0.539, 0.48, 0.464, 0.419, 0.408], rgb(113, 60, 84)),
        ([0.438, 0.49, 0.486, 0.515, 0.536, 0.564, 0.557, 0.532, 0.519, 0.484, 0.425], rgb(63, 48, 75)),
        ([0.47, 0.52, 0.554, 0.555, 0.567, 0.578, 0.58, 0.572, 0.555, 0.53, 0.518], rgb(36, 33, 55)),
    ]
    .into_iter()
    .enumerate()
    {
        let mut m = Mesh::default();
        for i in 0..=400u32 {
            let x = i as f32 / 400.;
            let j = (i as usize / 40).min(9);
            let y = lerp(heights[j]..=heights[j + 1], x * 10. - j as f32)
                + (noise(i + layer as u32 * 600) - 0.5) * 0.008
                + (noise(i / 6 + 33) - 0.5) * 0.009;
            m.colored_vertex(at(x, y), color);
            m.colored_vertex(at(x, 0.59), color);
            if i > 0 {
                let v = i * 2;
                m.add_triangle(v - 2, v, v - 1);
                m.add_triangle(v - 1, v, v + 1);
            }
        }
        p.add(m);
    }
    for i in 0..260 {
        let t = noise(i + 70);
        let x = 0.58 + (noise(i + 177) - 0.5) * (0.064 + t * 0.44);
        let w = (0.006 + noise(i + 315) * 0.06) * (1. + t);
        p.line_segment(
            [at(x - w, 0.591 + t * 0.23), at(x + w, 0.591 + t * 0.23)],
            (1. + noise(i) * 1.6, Color32::from_rgba_unmultiplied(255, 220, 135, (125. * (1. - t)) as u8)),
        );
    }
    for i in 0..4 {
        let b = at(0.33 + 0.046 * i as f32, 0.296 - noise(i + 9) * 0.08);
        let s = 4. + noise(i + 10) * 5.;
        p.add(Shape::line(vec![b + vec2(-s, -s * 0.38), b, b + vec2(s, -s * 0.65)], (1.7, rgb(48, 33, 56))));
    }
    for side in [0., 1.] {
        for i in 0..105 {
            let x = noise(i + 10) * 0.54;
            let h = (1. - x * 1.8) * (0.16 + noise(i + 23) * 0.35);
            let root = at(if side == 0. { x } else { 1. - x }, 0.86 + 0.1 * x + side * 0.035);
            let color = rgb(17, 21, 35);
            for j in 0..6 {
                let y = j as f32 * 0.15;
                let w = h * r.height() * (0.047 + 0.018 * j as f32);
                let apex = root - vec2(0., h * r.height() * (1. - y));
                let base = apex + vec2(0., h * r.height() * 0.33);
                p.add(Shape::convex_polygon(vec![apex, base + vec2(w, 0.), base - vec2(w, 0.)], color, Stroke::NONE));
            }
        }
    }
    gradient(&p, Rect::from_min_max(at(0., 0.72), r.max), Color32::TRANSPARENT, rgb(17, 21, 35));
    p.rect_filled(Rect::from_min_max(at(0., 0.91), r.max), 0., rgb(17, 21, 35));
}

/// Typeset missing poster art from the title. No request to an unrelated provider.
pub fn cover(ui: &Ui, r: Rect, name: &str) {
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let seed = name.bytes().fold(1u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    let palette = [(109, 69, 97), (138, 74, 45), (39, 92, 113), (82, 82, 136), (52, 103, 88), (118, 62, 72)];
    let (red, green, blue) = palette[seed as usize % palette.len()];
    gradient(&p, r, Color32::from_rgb(red, green, blue), Color32::from_rgb(20, 22, 32));
    let center = r.min + vec2(r.width() * noise(seed), r.height() * 0.15);
    for i in 0..16 {
        p.circle_stroke(center, 9. + i as f32 * 6., (1., Color32::from_white_alpha(55)));
    }
    let galley = p.layout(name.into(), title(20.), Color32::WHITE, r.width() - 26.);
    p.galley(r.left_bottom() + vec2(13., -(galley.size().y + 17.).min(r.height() - 12.)), galley, Color32::WHITE);
}
