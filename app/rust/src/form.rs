//! The pieces the settings and profile pages are built from: plain rows with
//! a label on the left, one control on the right and a hairline below.
use crate::palette::{ACCENT, CARD, FAINT, MUTED, ON_ACCENT, OUTLINE, RADIUS, RAISED};
use eframe::egui::{
    self, Align, Button, Color32, CornerRadius, FontFamily, FontId, Layout, Painter, Pos2, Rect, Response, RichText,
    Role, Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};

/// The widest a settings page gets, so a label stays near its control.
pub const WIDTH: f32 = 680.;
pub const DANGER: Color32 = Color32::from_rgb(255, 152, 148);
const WHITE: Color32 = Color32::WHITE;

fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Display".into()))
}

/// A page's title.
pub fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(display(30.)).color(WHITE));
}

/// The name of a group of rows within a page.
pub fn group(ui: &mut Ui, text: &str) {
    ui.add_space(26.);
    ui.label(RichText::new(text).font(display(18.)).color(WHITE));
    ui.add_space(2.);
}

pub fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(13.5).color(MUTED));
}

fn line(p: &Painter, r: Rect) {
    p.hline(r.x_range(), r.bottom(), Stroke::new(1., OUTLINE));
}

/// Lay out a row and give back its rectangle and its control's result.
fn lay<R>(ui: &mut Ui, label: &str, note: &str, share: f32, control: impl FnOnce(&mut Ui) -> R) -> (Rect, R) {
    let width = ui.available_width();
    let text = width * share;
    let note_height = if note.is_empty() {
        0.
    } else {
        ui.painter().layout(note.to_owned(), FontId::proportional(13.5), MUTED, text).size().y + 3.
    };
    let height = (note_height + 48.).max(60.);
    let (r, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let top = r.center().y - (note_height + 20.) / 2.;
    let words = Rect::from_min_max(pos2(r.left(), top), pos2(r.left() + text, r.bottom()));
    ui.scope_builder(UiBuilder::new().max_rect(words).layout(Layout::top_down(Align::Min)), |ui| {
        ui.spacing_mut().item_spacing.y = 3.;
        ui.style_mut().interaction.selectable_labels = false;
        ui.add(egui::Label::new(RichText::new(label).size(16.).color(WHITE)).truncate());
        if !note.is_empty() {
            hint(ui, note);
        }
    });
    let side = Rect::from_min_max(pos2(words.right() + 12., r.top()), r.max);
    let out = ui
        .scope_builder(UiBuilder::new().max_rect(side).layout(Layout::right_to_left(Align::Center)), |ui| control(ui))
        .inner;
    line(ui.painter(), r);
    (r, out)
}

/// A labelled row with its control at the right edge.
pub fn row<R>(ui: &mut Ui, label: &str, note: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    ui.push_id(label, |ui| lay(ui, label, note, 0.56, control).1).inner
}

/// An on or off choice. The whole row is the target.
pub fn switch(ui: &mut Ui, label: &str, note: &str, on: &mut bool) -> bool {
    ui.push_id(label, |ui| {
        let (r, _) = lay(ui, label, note, 0.85, |_| ());
        let hit = ui.interact(r, ui.scope_id().with("switch"), Sense::click());
        if hit.clicked() {
            *on = !*on;
        }
        hit.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, label));
        let track = Rect::from_center_size(pos2(r.right() - 22., r.center().y), vec2(44., 24.));
        let p = ui.painter();
        let slide = ui.ctx().animate_bool(hit.id, *on);
        let off = if hit.hovered() { FAINT } else { RAISED };
        p.rect_filled(track, 12., off.lerp_to_gamma(ACCENT, slide));
        p.circle_filled(
            pos2(egui::lerp(track.left() + 12.0..=track.right() - 12., slide), track.center().y),
            8.5,
            WHITE,
        );
        if hit.has_focus() {
            p.rect_stroke(track.expand(3.), 15., (2., ACCENT), StrokeKind::Outside);
        }
        hit.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    })
    .inner
}

/// A few exclusive choices side by side. Belongs in a `row`.
pub fn choices<T: PartialEq + Copy>(ui: &mut Ui, current: &mut T, options: &[(T, &str)]) {
    let font = FontId::proportional(14.5);
    let widths: Vec<f32> = options
        .iter()
        .map(|(_, name)| ui.painter().layout_no_wrap((*name).into(), font.clone(), WHITE).size().x + 30.)
        .collect();
    let (r, _) = ui.allocate_exact_size(vec2(widths.iter().sum(), 36.), Sense::hover());
    ui.painter().rect_filled(r, RADIUS, CARD);
    let mut x = r.left();
    for ((value, name), width) in options.iter().zip(widths) {
        let part = Rect::from_min_size(pos2(x, r.top()), vec2(width, r.height()));
        x += width;
        let hit = ui.interact(part, ui.scope_id().with(name), Sense::click());
        if hit.clicked() {
            *current = *value;
        }
        let on = *current == *value;
        hit.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, *name));
        let p = ui.painter();
        if on {
            p.rect_filled(part, RADIUS, ACCENT);
        }
        if hit.has_focus() {
            p.rect_stroke(part.shrink(2.), RADIUS, (2., WHITE), StrokeKind::Inside);
        }
        let ink = if on {
            ON_ACCENT
        } else if hit.hovered() {
            WHITE
        } else {
            MUTED
        };
        p.text(part.center(), egui::Align2::CENTER_CENTER, name, font.clone(), ink);
    }
}

/// A percentage, set by dragging or with the arrow keys. Belongs in a `row`.
pub fn percent<N: egui::emath::Numeric>(ui: &mut Ui, value: &mut N, range: std::ops::RangeInclusive<N>, name: &str) {
    let (low, high) = (range.start().to_f64(), range.end().to_f64());
    let shown = format!("{:.0}%", value.to_f64());
    ui.allocate_ui_with_layout(vec2(46., 20.), Layout::right_to_left(Align::Center), |ui| {
        ui.set_min_width(46.);
        ui.label(RichText::new(shown).color(WHITE));
    });
    let width = (ui.available_width() - 8.).clamp(80., 210.);
    let (r, mut hit) = ui.allocate_exact_size(vec2(width, 28.), Sense::click_and_drag());
    let track = Rect::from_center_size(r.center(), vec2(width - 18., 4.));
    let mut next = None;
    if let Some(at) = hit.interact_pointer_pos() {
        let ends = f64::from(track.left())..=f64::from(track.right());
        next = Some(egui::remap_clamp(f64::from(at.x), ends, low..=high));
    }
    if hit.has_focus() {
        ui.memory_mut(|m| {
            let arrows = egui::EventFilter { horizontal_arrows: true, ..Default::default() };
            m.set_focus_lock_filter(hit.id, arrows);
        });
        let step = |key| ui.input(|i| i.num_presses(key)) as f64 * 5.;
        let by = step(egui::Key::ArrowRight) - step(egui::Key::ArrowLeft);
        if by != 0. {
            next = Some(value.to_f64() + by);
        }
    }
    if let Some(next) = next {
        // Steps of five land on round numbers.
        *value = N::from_f64(((next / 5.).round() * 5.).clamp(low, high));
        hit.mark_changed();
    }
    hit.widget_info(|| WidgetInfo::slider(true, value.to_f64(), name));
    let x = egui::remap_clamp(value.to_f64(), low..=high, f64::from(track.left())..=f64::from(track.right())) as f32;
    let p = ui.painter();
    p.rect_filled(track, 2., RAISED);
    p.rect_filled(track.with_max_x(x), 2., ACCENT);
    p.circle_filled(pos2(x, track.center().y), if hit.hovered() || hit.dragged() { 9. } else { 8. }, WHITE);
    if hit.has_focus() {
        p.circle_stroke(pos2(x, track.center().y), 11., (2., ACCENT));
    }
}

/// The page's main action.
pub fn primary(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    let ink = if enabled { ON_ACCENT } else { MUTED };
    let fill = if enabled { ACCENT } else { CARD };
    ui.add_enabled(enabled, Button::new(RichText::new(label).color(ink)).fill(fill).min_size(vec2(72., 36.))).clicked()
}

pub fn button(ui: &mut Ui, label: &str) -> bool {
    ui.add(Button::new(label).min_size(vec2(0., 36.))).clicked()
}

/// A button that asks once more before a step that can't be taken back.
pub fn confirm(ui: &mut Ui, label: &str, question: &str) -> bool {
    let hit = ui.add(Button::new(label).min_size(vec2(0., 36.)));
    egui::Popup::menu(&hit)
        .show(|ui| {
            ui.set_width(230.);
            ui.add_space(4.);
            // Menus stretch their entries, which would space this text out.
            ui.with_layout(Layout::top_down(Align::Min), |ui| hint(ui, question));
            ui.add_space(4.);
            let yes = ui.button(RichText::new(label).color(DANGER)).clicked();
            if ui.button("Cancel").clicked() {
                ui.close();
            }
            yes
        })
        .is_some_and(|r| r.inner)
}

/// A text field, tall enough to match the buttons beside it.
pub fn field(ui: &mut Ui, text: &mut String, width: f32, limit: usize, secret: bool, name: &str) -> Response {
    let edit = egui::TextEdit::singleline(text)
        .password(secret)
        .char_limit(limit)
        .desired_width(width - 24.)
        .margin(egui::Margin::symmetric(12, 9));
    let hit = ui
        .scope(|ui| {
            // Fields share the page's dark colour, so they need an edge.
            ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1., OUTLINE);
            ui.add(edit)
        })
        .inner;
    ui.ctx().accesskit_node_builder(hit.id, |node| node.set_label(name));
    hit
}

/// One entry of the settings list or the account menu.
pub fn entry(ui: &mut Ui, label: &str, active: bool, width: f32) -> bool {
    let (r, hit) = ui.allocate_exact_size(vec2(width, 38.), Sense::click());
    hit.widget_info(|| WidgetInfo::selected(Role::Button, true, active, label));
    let hot = hit.hovered() || hit.has_focus();
    let p = ui.painter();
    if active || hot {
        p.rect_filled(r, CornerRadius::same(RADIUS), if active { RAISED } else { CARD });
    }
    let ink = if active || hot { WHITE } else { MUTED };
    p.text(pos2(r.left() + 12., r.center().y), egui::Align2::LEFT_CENTER, label, FontId::proportional(15.), ink);
    hit.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Someone's picture in a circle, or their initial when there is none.
pub fn face(p: &Painter, center: Pos2, radius: f32, name: &str, picture: Option<egui::TextureId>) {
    if let Some(texture) = picture {
        let r = Rect::from_center_size(center, vec2(radius, radius) * 2.);
        let whole = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        p.add(egui::epaint::RectShape::filled(r, radius, WHITE).with_texture(texture, whole));
        return;
    }
    p.circle_filled(center, radius, ACCENT);
    let initial = name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    p.text(center, egui::Align2::CENTER_CENTER, initial, FontId::proportional(radius * 0.9), ON_ACCENT);
}
