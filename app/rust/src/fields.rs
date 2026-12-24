//! Text fields in the Flutter app's shape: an icon in front, and a name that
//! moves up onto the edge once the field is in use.
use crate::{fonts, icons, motion, palette};
use eframe::egui::{
    Align2, Color32, CursorIcon, Frame, Id, Margin, Rect, Response, Sense, Stroke, StrokeKind, TextEdit, Ui,
    epaint::CornerRadiusF32, pos2, vec2,
};

/// How a field looks. Start from `Field::new`.
pub struct Field<'a> {
    name: &'a str,
    hint: &'a str,
    icon: Option<char>,
    height: f32,
    radius: u8,
    limit: usize,
    /// For secrets: whether the characters show.
    reveal: Option<&'a mut bool>,
}

impl<'a> Field<'a> {
    pub fn new(name: &'a str) -> Self {
        Self { name, hint: "", icon: None, height: 56., radius: 14, limit: usize::MAX, reveal: None }
    }
    pub fn icon(self, icon: char) -> Self {
        Self { icon: Some(icon), ..self }
    }
    pub fn hint(self, hint: &'a str) -> Self {
        Self { hint, ..self }
    }
    pub fn limit(self, limit: usize) -> Self {
        Self { limit, ..self }
    }
    /// A password, with an eye that shows it.
    pub fn secret(self, reveal: &'a mut bool) -> Self {
        Self { reveal: Some(reveal), ..self }
    }

    pub fn show(self, ui: &mut Ui, text: &mut String, width: f32) -> Response {
        let (r, _) = ui.allocate_exact_size(vec2(width, self.height), Sense::hover());
        let id = ui.scope_id().with(self.name);
        let focused = ui.memory(|m| m.has_focus(id));
        let p = ui.painter().clone();
        let edge = if focused { Stroke::new(1.6, palette::accent()) } else { Stroke::new(1., palette::OUTLINE) };
        p.rect(r, self.radius, palette::LOW, edge, StrokeKind::Inside);
        let left = if self.icon.is_some() { 54. } else { 16. };
        if let Some(icon) = self.icon {
            icons::paint(&p, pos2(r.left() + 27., r.center().y), 20., icon, palette::MUTED);
        }
        let right = if self.reveal.is_some() { 50. } else { 16. };
        let hidden = self.reveal.as_ref().is_some_and(|reveal| !**reveal);
        let inner = Rect::from_min_max(pos2(r.left() + left, r.top() + 4.), pos2(r.right() - right, r.bottom() - 4.));
        let up = focused || !text.is_empty();
        let edit = TextEdit::singleline(text)
            .id(id)
            .password(hidden)
            .char_limit(self.limit)
            .hint_text(if focused { self.hint } else { "" })
            .font(fonts::body(16.))
            .text_color(Color32::WHITE)
            .margin(Margin::ZERO)
            .frame(Frame::NONE)
            .desired_width(inner.width())
            .align(Align2::LEFT_CENTER);
        // On its own, so what follows starts at the field's edge, not the text's.
        let hit = ui.new_child(eframe::egui::UiBuilder::new().max_rect(inner)).put(inner, edit);
        ui.ctx().accesskit_node_builder(id, |node| node.set_label(self.name));
        // After the text, so Tab reaches the text first.
        if let Some(reveal) = self.reveal {
            let eye = Rect::from_center_size(pos2(r.right() - 27., r.center().y), vec2(36., 36.));
            let (icon, tip) =
                if hidden { (icons::VISIBILITY, "Show password") } else { (icons::VISIBILITY_OFF, "Hide password") };
            let hit = ui.interact(eye, id.with("eye"), Sense::click()).on_hover_text(tip);
            let ink = if hit.hovered() || hit.has_focus() { Color32::WHITE } else { palette::MUTED };
            icons::paint(&p, eye.center(), 20., icon, ink);
            if hit.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                *reveal = hidden;
            }
        }

        let t = motion::settle(ui.ctx().animate_bool_with_time(id.with("up"), up, 0.17));
        let ink = if focused { palette::accent() } else { palette::MUTED };
        let label = p.layout_no_wrap(self.name.to_owned(), fonts::body(16. - 4. * t), ink);
        let at = pos2(
            eframe::egui::lerp(r.left() + left..=r.left() + 16., t),
            eframe::egui::lerp(r.center().y..=r.top() + 0.5, t),
        );
        let place = Align2::LEFT_CENTER.anchor_size(at, label.size());
        if t > 0. {
            // A gap in the edge, coloured like the page above and the field below.
            let gap = place.expand2(vec2(4., 0.));
            let half = CornerRadiusF32::ZERO;
            p.rect_filled(gap.with_max_y(r.top() + 2.).with_min_y(r.top() - 1.), half, palette::LOW.gamma_multiply(t));
        }
        p.galley(place.min, label, ink);
        hit
    }
}

/// The large search field with its own clear button. Gives back its response.
pub fn search(ui: &mut Ui, id: Id, text: &mut String, hint: &str, width: f32) -> Response {
    let (r, _) = ui.allocate_exact_size(vec2(width, 48.), Sense::hover());
    let focused = ui.memory(|m| m.has_focus(id));
    let p = ui.painter().clone();
    let edge = if focused {
        Stroke::new(1.5, palette::accent().gamma_multiply(0.7))
    } else {
        Stroke::new(1., Color32::from_white_alpha(26))
    };
    p.rect(r, 14, Color32::from_white_alpha(18), edge, StrokeKind::Inside);
    icons::paint(&p, pos2(r.left() + 25., r.center().y), 24., icons::SEARCH, palette::MUTED);
    let inner = Rect::from_min_max(pos2(r.left() + 50., r.top() + 4.), pos2(r.right() - 50., r.bottom() - 4.));
    let edit = TextEdit::singleline(text)
        .id(id)
        .hint_text(hint)
        .font(fonts::semibold(16.))
        .text_color(Color32::WHITE)
        .margin(Margin::ZERO)
        .frame(Frame::NONE)
        .desired_width(inner.width())
        .align(Align2::LEFT_CENTER);
    let mut hit = ui.put(inner, edit);
    ui.ctx().accesskit_node_builder(id, |node| node.set_label(hint));
    if !text.is_empty() {
        let spot = Rect::from_center_size(pos2(r.right() - 26., r.center().y), vec2(36., 36.));
        let clear = ui.interact(spot, id.with("clear"), Sense::click()).on_hover_text("Clear");
        let ink = if clear.hovered() || clear.has_focus() { Color32::WHITE } else { palette::MUTED };
        icons::paint(&p, spot.center(), 24., icons::CLOSE, ink);
        if clear.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            text.clear();
            hit.mark_changed();
            hit.request_focus();
        }
    }
    hit
}
