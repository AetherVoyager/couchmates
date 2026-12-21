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
    let style = ui.style_mut();
    for key in [TextStyle::Body, TextStyle::Button] {
        style.text_styles.insert(key, FontId::proportional(16.));
    }
    style.text_styles.insert(TextStyle::Heading, title(25.));
    style.spacing.item_spacing = vec2(12., 9.);
    style.spacing.button_padding = vec2(14., 9.);
    let v = &mut style.visuals;
    v.override_text_color = Some(Color32::from_rgb(234, 232, 228));
    v.panel_fill = BASE;
    v.window_fill = Color32::from_rgb(23, 27, 36);
    v.window_corner_radius = CornerRadius::ZERO;
    v.selection.bg_fill = Color32::from_rgb(117, 73, 27);
    v.selection.stroke = Stroke::new(1.5, ACCENT);
    for w in [
        &mut v.widgets.active,
        &mut v.widgets.hovered,
        &mut v.widgets.inactive,
        &mut v.widgets.noninteractive,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::ZERO;
        w.expansion = 0.;
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.5, ACCENT);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(38, 43, 54);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(53, 59, 72);
}
pub fn mark(p: &Painter, center: Pos2, size: f32) {
    let at = |x: f32, y: f32| center + vec2(x - 50., y - 50.) * (size / 100.);
    for (x, y, w, h) in
        [(8., 34., 14., 40.), (78., 34., 14., 40.), (8., 60., 84., 14.), (15., 70., 8., 12.), (77., 70., 8., 12.)]
    {
        p.rect_filled(Rect::from_min_max(at(x, y), at(x + w, y + h)), 1., ACCENT);
    }
    p.add(Shape::convex_polygon(vec![at(40., 20.), at(40., 50.), at(66., 35.)], ACCENT, Stroke::NONE));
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

/// Single-stroke symbols keep the rail legible with or without labels.
pub fn navigation(ui: &mut Ui, name: &str, active: bool, compact: bool, unread: usize) -> bool {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::click());
    let label = if unread > 0 { format!("{name}, {unread} updates") } else { name.to_string() };
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
    let p = ui.painter();
    let ink = if active {
        ACCENT
    } else if hit.hovered() || hit.has_focus() {
        Color32::WHITE
    } else {
        Color32::from_rgb(183, 189, 202)
    };
    if hit.hovered() || hit.has_focus() {
        p.rect_filled(r, 0., Color32::from_rgb(33, 37, 46));
    }
    if active {
        p.vline(r.left(), r.y_range(), (3., ACCENT));
    }
    let center = r.left_center() + vec2(23., 0.);
    let draw = |points: &[(f32, f32)]| {
        p.add(Shape::line(points.iter().map(|&(x, y)| center + vec2(x, y)).collect(), (1.65, ink)));
    };
    let circle = |x, y, radius| {
        p.circle_stroke(center + vec2(x, y), radius, (1.65, ink));
    };
    match name {
        "Home" => draw(&[
            (-9., -1.),
            (0., -9.),
            (9., -1.),
            (7., -1.),
            (7., 8.),
            (2., 8.),
            (2., 2.),
            (-2., 2.),
            (-2., 8.),
            (-7., 8.),
            (-7., -1.),
            (-9., -1.),
        ]),
        "Search" => {
            circle(-2., -2., 6.);
            draw(&[(2., 2.), (8., 8.)]);
        }
        "My list" => draw(&[(-6., 9.), (-6., -8.), (6., -8.), (6., 9.), (0., 4.), (-6., 9.)]),
        "Requests" => {
            circle(0., 0., 8.);
            draw(&[(-4., 0.), (4., 0.)]);
            draw(&[(0., -4.), (0., 4.)]);
        }
        "Watch together" => {
            circle(-3., -4., 3.5);
            circle(5., -3., 2.6);
            draw(&[(-9., 7.), (-9., 5.), (-6., 2.), (0., 2.), (3., 5.), (3., 7.)]);
            draw(&[(5., 2.), (8., 4.), (8., 7.)]);
        }
        "Chat" => draw(&[(-8., -7.), (8., -7.), (8., 5.), (0., 5.), (-6., 9.), (-6., 5.), (-8., 5.), (-8., -7.)]),
        "Trackers" => draw(&[(-9., 1.), (-5., 1.), (-2., -7.), (2., 7.), (5., -1.), (9., -1.)]),
        "Settings" => {
            for (y, x) in [(-6., -2.), (0., 4.), (6., -4.)] {
                draw(&[(-9., y), (x - 2., y)]);
                circle(x, y, 2.);
                draw(&[(x + 2., y), (9., y)]);
            }
        }
        "Profile" => {
            circle(0., -4., 4.);
            draw(&[(-8., 8.), (-7., 5.), (-4., 3.), (4., 3.), (7., 5.), (8., 8.)]);
        }
        _ => {
            draw(&[(-1., -8.), (-8., -8.), (-8., 8.), (-1., 8.)]);
            draw(&[(-2., 0.), (9., 0.)]);
            draw(&[(5., -4.), (9., 0.), (5., 4.)]);
        }
    }
    if !compact {
        p.text(r.left_center() + vec2(45., 0.), Align2::LEFT_CENTER, name, FontId::proportional(16.), ink);
    }
    if unread > 0 {
        if compact {
            p.circle_filled(r.right_top() + vec2(-6., 6.), 3.5, ACCENT);
        } else {
            p.text(
                r.right_center() - vec2(10., 0.),
                Align2::RIGHT_CENTER,
                unread.to_string(),
                FontId::monospace(14.),
                ACCENT,
            );
        }
    }
    hit.on_hover_text(label).clicked()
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
