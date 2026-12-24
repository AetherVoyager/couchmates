//! Signing in: the form, and beside it in wide windows a moonlit lake. After
//! the Flutter app's sign_in_screen.dart.
use super::{Desktop, design};
use couchmates_desktop::{
    fields::Field,
    fonts, icons, motion,
    palette::{self, faded},
};
use eframe::{
    egui::{
        Color32, CursorIcon, Id, Pos2, Rect, Role, ScrollArea, Sense, Shape, Spinner, Ui, UiBuilder, Vec2, WidgetInfo,
        lerp, pos2, vec2,
    },
    epaint::Mesh,
};
use std::{f32::consts::TAU, sync::Arc, time::Duration};

pub struct SignIn {
    pub address: String,
    pub username: String,
    pub password: String,
    pub reveal: bool,
    /// Come back signed in the next time the app opens.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub remember: bool,
}
impl Default for SignIn {
    fn default() -> Self {
        Self { address: String::new(), username: String::new(), password: String::new(), reveal: false, remember: true }
    }
}

/// Shown instead of the form while a saved sign-in is checked. The spinner
/// waits a second, so a quick start shows only the logo.
pub fn opening(ui: &mut Ui, since: std::time::Instant) {
    const PATIENCE: Duration = Duration::from_secs(1);
    let center = ui.max_rect().center();
    design::mark(ui.painter(), center, 96.);
    match PATIENCE.checked_sub(since.elapsed()) {
        Some(left) if !left.is_zero() => ui.ctx().request_repaint_after(left),
        _ => {
            let spot = Rect::from_center_size(center + vec2(0., 88.), vec2(24., 24.));
            ui.put(spot, Spinner::new().size(24.).color(palette::MUTED));
        }
    }
}

impl Desktop {
    pub fn login(&mut self, ui: &mut Ui) {
        let r = ui.available_rect_before_wrap();
        let wide = r.width() >= 860. && r.height() >= 480.;
        let mut side = r;
        if wide {
            side.min.x += r.width() * 11. / 21.;
            lake(ui, r.with_max_x(side.left()));
        }
        let pad = if wide { 40. } else { 24. };
        let width = (side.width() - pad * 2.).min(380.);
        let t = motion::appear(ui.ctx(), "sign-in", 0.45);
        let column = Rect::from_center_size(side.center(), vec2(width, side.height()));
        let id = Id::unique("sign-in-height");
        let tall = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(480.);
        ui.scope_builder(UiBuilder::new().max_rect(column), |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                ui.set_width(width);
                ui.set_opacity(t);
                ui.spacing_mut().item_spacing.y = 0.;
                ui.add_space(((side.height() - tall) / 2.).max(pad) + 14. * (1. - t));
                let top = ui.cursor().top();
                self.form(ui, width);
                let used = ui.cursor().top() - top;
                ui.data_mut(|d| d.insert_temp(id, used));
                ui.add_space(pad);
            });
        });
    }

    fn form(&mut self, ui: &mut Ui, width: f32) {
        let busy = self.task.busy();
        let (r, _) = ui.allocate_exact_size(vec2(width, 50.), Sense::hover());
        design::mark(ui.painter(), r.left_center() + vec2(25., 0.), 50.);
        ui.painter().text(
            r.left_center() + vec2(62., 0.),
            eframe::egui::Align2::LEFT_CENTER,
            "Couchmates",
            fonts::heading(28.),
            Color32::WHITE,
        );
        ui.add_space(12.);
        let intro = "Sign in with the details your admin sent you.";
        ui.label(eframe::egui::RichText::new(intro).font(fonts::body(16.)).color(palette::MUTED));
        ui.add_space(32.);
        let form = &mut self.sign_in;
        ui.add_enabled_ui(!busy, |ui| {
            Field::new("Hub address").icon(icons::DNS).hint("hub.example.com").show(ui, &mut form.address, width);
            ui.add_space(18.);
            Field::new("Username").icon(icons::PERSON_OUTLINE).show(ui, &mut form.username, width);
            ui.add_space(18.);
            Field::new("Password").icon(icons::LOCK_OUTLINE).secret(&mut form.reveal).show(
                ui,
                &mut form.password,
                width,
            );
            #[cfg(windows)]
            {
                ui.add_space(14.);
                ui.checkbox(&mut form.remember, "Stay signed in on this PC");
            }
        });
        if let Some(error) = &self.error {
            ui.add_space(14.);
            ui.label(eframe::egui::RichText::new(error).font(fonts::body(14.)).color(palette::ERROR));
        }
        ui.add_space(26.);
        let submit = submit(ui, width, busy);
        if !busy && (submit || ui.input(|i| i.key_pressed(eframe::egui::Key::Enter))) {
            self.submit(ui.ctx());
        }
    }
}

/// The wide button under the form.
fn submit(ui: &mut Ui, width: f32, busy: bool) -> bool {
    let (r, hit) = ui.allocate_exact_size(vec2(width, 54.), Sense::click());
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, !busy, "Sign in"));
    let p = ui.painter();
    let (accent, ink) = (palette::accent(), palette::on_accent());
    p.rect_filled(r, 14, if busy { Color32::from_white_alpha(30) } else { accent });
    if busy {
        let spot = Rect::from_center_size(r.center(), vec2(20., 20.));
        ui.put(spot, Spinner::new().size(20.).color(palette::MUTED));
        return false;
    }
    if hit.hovered() || hit.has_focus() {
        p.rect_filled(r, 14, faded(ink, 0.1));
    }
    if hit.has_focus() {
        p.rect_stroke(r.expand(3.), 17, (2., accent), eframe::egui::StrokeKind::Outside);
    }
    let text = p.layout_no_wrap("Sign in".into(), fonts::semibold(16.), ink);
    let left = r.center().x - (text.size().x + 30.) / 2.;
    icons::paint(p, pos2(left + text.size().x + 20., r.center().y), 20., icons::ARROW_FORWARD, ink);
    p.galley(pos2(left, r.center().y - text.size().y / 2.), text, ink);
    hit.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

// --- the lake -----------------------------------------------------------------

/// The picture, drawn once per window size. It follows the pointer a little.
fn lake(ui: &Ui, r: Rect) {
    const MARGIN: Vec2 = vec2(12., 14.);
    let ctx = ui.ctx();
    let id = Id::unique("moonlit-lake");
    let size = r.size() + MARGIN * 2.;
    let kept = ctx.data(|d| d.get_temp::<(Vec2, Arc<Mesh>)>(id)).filter(|(known, _)| *known == size);
    let mesh = match kept {
        Some((_, mesh)) => mesh,
        None => {
            let mesh = Arc::new(paint_lake(size));
            ctx.data_mut(|d| d.insert_temp(id, (size, mesh.clone())));
            mesh
        }
    };
    let pointer = ctx.pointer_latest_pos().filter(|at| r.contains(*at));
    let goal = pointer.map_or(Vec2::ZERO, |at| {
        let at = (at - r.min) / r.size();
        vec2(10. - 20. * at.x, 7. - 14. * at.y)
    });
    let x = ctx.animate_value_with_time(id.with("x"), goal.x, 0.45);
    let y = ctx.animate_value_with_time(id.with("y"), goal.y, 0.45);
    let mut mesh = (*mesh).clone();
    mesh.translate(r.min - Pos2::ZERO - MARGIN + vec2(x, y));
    ui.painter().with_clip_rect(r).add(Shape::mesh(mesh));
}

/// The same picture every time.
struct Dice(u32);
impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }
}

fn disc(mesh: &mut Mesh, center: Pos2, radius: f32, inner: Color32, outer: Color32) {
    let sides = if radius > 4. { 72 } else { 8 };
    let first = mesh.vertices.len() as u32;
    mesh.colored_vertex(center, inner);
    for i in 0..=sides {
        let angle = TAU * i as f32 / sides as f32;
        mesh.colored_vertex(center + Vec2::angled(angle) * radius, outer);
        if i > 0 {
            mesh.add_triangle(first, first + i, first + i + 1);
        }
    }
}

fn paint_lake(size: Vec2) -> Mesh {
    let hex = |v: u32| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
    let mut dice = Dice(0x5EED_1032);
    let mut mesh = Mesh::default();
    let (w, h, unit) = (size.x, size.y, size.min_elem());
    let moon = pos2(w * 0.57, h * 0.365);
    let water = h * 0.64;

    let sky = [(0., 0x090D29), (0.28, 0x243778), (0.48, 0x877DCE), (0.60, 0xFFB9A2), (0.7, 0x495498), (1., 0x0E1432)];
    for (i, (at, color)) in sky.into_iter().enumerate() {
        mesh.colored_vertex(pos2(0., h * at), hex(color));
        mesh.colored_vertex(pos2(w, h * at), hex(color));
        if i > 0 {
            let v = i as u32 * 2;
            mesh.add_triangle(v - 2, v - 1, v);
            mesh.add_triangle(v - 1, v, v + 1);
        }
    }
    for _ in 0..200 {
        let y = dice.roll() * 0.45;
        let ink = Color32::WHITE.gamma_multiply((1. - y * 2.) * dice.roll());
        let at = pos2(dice.roll() * w, h * y);
        disc(&mut mesh, at, 0.25 + dice.roll() * 0.96, ink, ink);
    }
    disc(&mut mesh, moon, unit * 0.37, hex(0xFFBCB6).gamma_multiply(0.3), Color32::TRANSPARENT);
    disc(&mut mesh, moon, unit * 0.2, hex(0xFFDBC4).gamma_multiply(0.45), Color32::TRANSPARENT);
    disc(&mut mesh, moon, unit * 0.102, hex(0xFFE8CF), hex(0xFFE8CF));

    // Irregular ridgelines recede into warm haze at the horizon.
    let ridges: [(u32, &[f32]); 4] = [
        (0x8673AC, &[0.45, 0.42, 0.47, 0.52, 0.49, 0.40, 0.47, 0.45, 0.51, 0.47, 0.45, 0.42]),
        (0x544E91, &[0.49, 0.45, 0.54, 0.56, 0.53, 0.56, 0.5, 0.47, 0.44, 0.48]),
        (0x353E78, &[0.42, 0.48, 0.51, 0.57, 0.59, 0.57, 0.55, 0.51, 0.45]),
        (0x1D2853, &[0.47, 0.54, 0.56, 0.60, 0.63, 0.58, 0.57, 0.54]),
    ];
    for (color, heights) in ridges {
        let first = mesh.vertices.len() as u32;
        for i in 0..=320u32 {
            let at = i as f32 / 320. * (heights.len() - 1) as f32;
            let left = (at as usize).min(heights.len() - 2);
            let top = lerp(heights[left]..=heights[left + 1], at - left as f32);
            let i = i as f32;
            let detail = 0.006 * (i * 0.4).sin() + 0.013 * (i * 0.12).sin() + dice.roll() * 0.006;
            let x = i / 320. * w;
            mesh.colored_vertex(pos2(x, (top + detail) * h), hex(color));
            mesh.colored_vertex(pos2(x, water), hex(color));
            if i > 0. {
                let v = first + i as u32 * 2;
                mesh.add_triangle(v - 2, v - 1, v);
                mesh.add_triangle(v - 1, v, v + 1);
            }
        }
    }
    for _ in 0..760 {
        let y = dice.roll();
        let x = dice.roll() * w;
        let shimmer = (x - moon.x).abs() < (0.02 + y * 0.19) * unit * dice.roll();
        let (ink, strength) = if shimmer { (0xFFD9B2, 0.95) } else { (0xA5BEFF, 0.28) };
        let ink = hex(ink).gamma_multiply((1. - y) * dice.roll() * strength);
        let line = vec2(unit * (0.008 + dice.roll() * 0.065), 0.6 + y * 1.5);
        mesh.add_colored_rect(Rect::from_center_size(pos2(x, water + y * 0.28 * h), line), ink);
    }

    // Silhouettes of overlapping fir trees framing the water.
    for (color, base, scale) in [(0x172049, 0.96, 0.33), (0x0A1028, 1.03, 0.49)] {
        let ink = hex(color);
        for i in 0..=100 {
            let x = w * i as f32 / 100.;
            let edge = ((x / w - 0.54).abs() * 1.8).powi(3);
            let height = (0.038 + dice.roll() * 0.11 + edge * scale * (0.28 + 0.72 * dice.roll())) * h;
            let y = (base - edge * 0.12) * h;
            for side in [-1., 1.] {
                // Each branch is a triangle from the trunk, pointing down.
                for j in 1..=14 {
                    let t = j as f32 / 14.;
                    let span = height * (0.018 + 0.15 * t) * (0.6 + 0.4 * dice.roll()) * side;
                    let low = y - height + height * t;
                    let v = mesh.vertices.len() as u32;
                    mesh.colored_vertex(pos2(x, low - height * (1. / 14. + 0.028)), ink);
                    mesh.colored_vertex(pos2(x + span, low), ink);
                    mesh.colored_vertex(pos2(x, low), ink);
                    mesh.add_triangle(v, v + 1, v + 2);
                }
            }
            mesh.add_colored_rect(
                Rect::from_min_max(pos2(x - w * 0.006, y - height * 0.29), pos2(x + w * 0.006, h)),
                ink,
            );
        }
    }
    mesh
}
