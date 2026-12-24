//! The rows the settings and profile pages are built from: an icon, a title
//! with a line below it, and a control at the right. After Flutter's ListTile.
use crate::{cards, dialog, fonts, icons, palette};
use eframe::egui::{
    self, Align, Color32, Context, CursorIcon, Id, Layout, Painter, Pos2, Rect, Response, Role, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, WidgetInfo, lerp, pos2, vec2,
};

const WHITE: Color32 = Color32::WHITE;

/// The name of a group of rows.
pub fn section(ui: &mut Ui, text: &str) {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
    hit.widget_info(|| WidgetInfo::labeled(Role::Heading, true, text));
    let words = cards::lines(ui.painter(), text, fonts::semibold(14.), palette::accent(), r.width() - 32., 1, 0.);
    ui.painter().galley(pos2(r.left() + 16., r.top() + 20.), words, WHITE);
}

/// Text across the page.
pub fn note(ui: &mut Ui, text: &str) {
    let width = ui.available_width();
    let words = cards::lines(ui.painter(), text, fonts::body(14.), WHITE, width - 32., 0, 1.43);
    let (r, hit) = ui.allocate_exact_size(vec2(width, words.size().y + 16.), Sense::hover());
    hit.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    ui.painter().galley(r.min + vec2(16., 12.), words, WHITE);
}

/// A row. `sense` says whether the row itself does something.
pub struct Tile<'a> {
    icon: Option<char>,
    title: &'a str,
    note: &'a str,
    sense: Sense,
    /// Set for a row in a list of pages: whether it is the open one.
    entry: Option<bool>,
}

impl<'a> Tile<'a> {
    pub fn new(title: &'a str) -> Self {
        Self { icon: None, title, note: "", sense: Sense::hover(), entry: None }
    }
    pub fn icon(self, icon: impl Into<Option<char>>) -> Self {
        Self { icon: icon.into(), ..self }
    }
    pub fn note(self, note: &'a str) -> Self {
        Self { note, ..self }
    }
    pub fn click(self) -> Self {
        Self { sense: Sense::click(), ..self }
    }
    pub fn entry(self, open: bool) -> Self {
        Self { entry: Some(open), ..self.click() }
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        self.with(ui, 0., |_| ()).0
    }

    /// Draw the row with a control `room` wide at its right end.
    pub fn with<R>(self, ui: &mut Ui, room: f32, control: impl FnOnce(&mut Ui) -> R) -> (Response, R) {
        let width = ui.available_width();
        let left = if self.icon.is_some() { 56. } else { 16. };
        let room = if room > 0. { room + 16. } else { 0. };
        let most = width - left - room - if self.entry.is_some() { 12. } else { 24. };
        let title = cards::lines(ui.painter(), self.title, fonts::body(16.), WHITE, most, 1, 1.5);
        let rows = if self.entry.is_some() { 1 } else { 0 };
        let note = cards::lines(ui.painter(), self.note, fonts::body(14.), palette::MUTED, most, rows, 1.43);
        let words = title.size().y + if self.note.is_empty() { 0. } else { note.size().y };
        let least = if self.note.is_empty() { 48. } else { 64. };
        let (r, hit) = ui.allocate_exact_size(vec2(width, (words + 16.).max(least)), self.sense);
        let clickable = self.sense.senses_click();
        if clickable {
            hit.widget_info(|| match self.entry {
                Some(open) => WidgetInfo::selected(Role::Tab, true, open, self.title),
                None => WidgetInfo::labeled(Role::Button, true, format!("{}. {}", self.title, self.note)),
            });
        }
        let radius = if self.entry.is_some() { 12 } else { 8 };
        let p = ui.painter();
        if self.entry == Some(true) {
            p.rect_filled(r, radius, palette::TONAL);
        }
        if clickable && hit.hovered() {
            p.rect_filled(r, radius, Color32::from_white_alpha(20));
        }
        if hit.has_focus() {
            p.rect_stroke(r, radius, Stroke::new(2., palette::accent()), StrokeKind::Inside);
        }
        let on = self.entry == Some(true);
        if let Some(icon) = self.icon {
            let ink = if on { palette::accent() } else { palette::MUTED };
            icons::paint(p, r.left_center() + vec2(28., 0.), 24., icon, ink);
        }
        let top = r.center().y - words / 2.;
        let below = top + title.size().y;
        let ink = if on { palette::accent() } else { WHITE };
        p.galley_with_override_text_color(pos2(r.left() + left, top), title, ink);
        if !self.note.is_empty() {
            let ink = if on { palette::accent() } else { palette::MUTED };
            p.galley_with_override_text_color(pos2(r.left() + left, below), note, ink);
        }
        let side = Rect::from_min_max(pos2(r.right() - room - 8., r.top()), r.max - vec2(24., 0.));
        let place = UiBuilder::new().id_salt(self.title).max_rect(side).layout(Layout::right_to_left(Align::Center));
        // On its own, so the next row starts below this one.
        let out = control(&mut ui.new_child(place));
        let hit = if clickable { hit.on_hover_cursor(CursorIcon::PointingHand) } else { hit };
        (hit, out)
    }
}

/// An on or off choice. The whole row is the target.
pub fn switch(ui: &mut Ui, title: &str, note: &str, on: &mut bool) -> bool {
    let (hit, r) = Tile::new(title)
        .note(note)
        .click()
        .with(ui, 52., |ui| ui.allocate_exact_size(vec2(52., 32.), Sense::hover()).0);
    if hit.clicked() {
        *on = !*on;
    }
    hit.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, title));
    let t = ui.ctx().animate_bool_with_time(hit.id.with("on"), *on, 0.2);
    let p = ui.painter();
    let track = Color32::from_rgb(0x2A, 0x2D, 0x48).lerp_to_gamma(palette::accent(), t);
    let edge = palette::MUTED.gamma_multiply(0.7).lerp_to_gamma(palette::accent(), t);
    p.rect(r, 16, track, Stroke::new(2., edge), StrokeKind::Inside);
    let grown = if hit.is_pointer_button_down_on() { 28. } else { lerp(16.0..=24., t) };
    let knob = palette::MUTED.lerp_to_gamma(palette::on_accent(), t);
    p.circle_filled(pos2(lerp(r.left() + 16.0..=r.right() - 16., t), r.center().y), grown / 2., knob);
    hit.clicked()
}

/// Whether the dialog that a row opens is up. Rows keep it with the window.
fn opened(ctx: &Context, id: Id) -> bool {
    ctx.data(|d| d.get_temp(id)).unwrap_or(false)
}
fn open(ctx: &Context, id: Id, on: bool) {
    ctx.data_mut(|d| d.insert_temp(id, on));
}

/// One of several values, picked from a list that opens over the page. `note`
/// follows the current one.
pub fn pick<T: PartialEq + Clone>(
    ui: &mut Ui,
    icon: impl Into<Option<char>>,
    (title, note): (&str, &str),
    value: &mut T,
    choices: &[(T, &str)],
) {
    pick_with(ui, icon, (title, note), value, choices, 0., |_| ());
}

/// `pick` with a control `room` wide at the row's end.
pub fn pick_with<T: PartialEq + Clone>(
    ui: &mut Ui,
    icon: impl Into<Option<char>>,
    (title, note): (&str, &str),
    value: &mut T,
    choices: &[(T, &str)],
    room: f32,
    control: impl FnOnce(&mut Ui),
) {
    let ctx = ui.ctx().clone();
    let id = ui.scope_id().with(("pick", title));
    let current = choices.iter().position(|c| c.0 == *value);
    let label = current.map_or("Custom", |i| choices[i].1);
    let text = if note.is_empty() { label.to_owned() } else { format!("{label} · {note}") };
    if Tile::new(title).icon(icon).note(&text).click().with(ui, room, control).0.clicked() {
        open(&ctx, id, true);
    }
    if !opened(&ctx, id) {
        return;
    }
    let mut picked = None;
    let closed = dialog::show(&ctx, title, title, 400., |ui| {
        picked = dialog::options(ui, current, choices.iter().map(|c| c.1));
    });
    if let Some(i) = picked {
        *value = choices[i].0.clone();
    }
    if closed || picked.is_some() {
        open(&ctx, id, false);
    }
}

/// A button that asks once more before a step that can't be taken back.
pub fn confirm(ui: &mut Ui, label: &str, question: &str) -> bool {
    let ctx = ui.ctx().clone();
    let id = ui.scope_id().with(("confirm", label));
    if crate::buttons::outlined(ui, None, label).clicked() {
        open(&ctx, id, true);
    }
    if !opened(&ctx, id) {
        return false;
    }
    let (mut yes, mut no) = (false, false);
    let closed = dialog::show(&ctx, label, &format!("{label}?"), 420., |ui| {
        dialog::body(ui, |ui| cards::paragraph(ui, question, fonts::body(14.), palette::MUTED, 0, 1.43));
        dialog::buttons(ui, |ui| {
            yes = crate::buttons::filled(ui, None, label).clicked();
            no = crate::buttons::text(ui, None, "Cancel", palette::accent()).clicked();
        });
    });
    if closed || yes || no {
        open(&ctx, id, false);
    }
    yes
}

/// Preferred languages in order, picked from a list. Kept as codes: "en,ml".
pub fn languages(ui: &mut Ui, title: &str, empty: &str, codes: &mut String) {
    use crate::languages::{all, name, short};
    let ctx = ui.ctx().clone();
    let id = ui.scope_id().with(("languages", title));
    let split = |codes: &str| codes.split(',').filter(|c| !c.is_empty()).map(str::to_owned).collect::<Vec<_>>();
    let called = |code: &String| Some(name(code)).filter(|n| !n.is_empty()).unwrap_or_else(|| code.to_uppercase());
    let join = |list: &[String], with: &str| list.iter().map(called).collect::<Vec<_>>().join(with);
    let list = split(codes);
    let text = if list.is_empty() { empty.to_owned() } else { join(&list, ", ") };
    if Tile::new(title).note(&text).click().show(ui).clicked() {
        ctx.data_mut(|d| d.insert_temp(id.with("draft"), list));
        open(&ctx, id, true);
    }
    if !opened(&ctx, id) {
        return;
    }
    let mut draft: Vec<String> = ctx.data(|d| d.get_temp(id.with("draft"))).unwrap_or_default();
    let mut done = false;
    let mut save = false;
    let closed = dialog::show(&ctx, title, title, 408., |ui| {
        dialog::body(ui, |ui| {
            let text = if draft.is_empty() {
                "Click languages in order of preference.".to_owned()
            } else {
                format!("In order: {}", join(&draft, " → "))
            };
            cards::paragraph(ui, &text, fonts::body(14.), palette::MUTED, 0, 1.43);
        });
        ui.add_space(8.);
        let most = (ui.ctx().content_rect().height() - 260.).min(384.);
        egui::ScrollArea::vertical().max_height(most).auto_shrink(false).show(ui, |ui| {
            for (code, name) in all() {
                let at = draft.iter().position(|c| short(c) == code);
                let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::click());
                hit.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, at.is_some(), name));
                let p = ui.painter();
                if hit.hovered() || hit.has_focus() {
                    p.rect_filled(r, 0, Color32::from_white_alpha(20));
                }
                p.text(r.left_center() + vec2(64., 0.), egui::Align2::LEFT_CENTER, name, fonts::body(15.), WHITE);
                if let Some(at) = at {
                    let spot = r.left_center() + vec2(36., 0.);
                    p.circle_filled(spot, 12., palette::TONAL);
                    let number = (at + 1).to_string();
                    p.text(spot, egui::Align2::CENTER_CENTER, number, fonts::semibold(12.), palette::ON_TONAL);
                }
                let (icon, ink) = if at.is_some() {
                    (icons::CHECK_BOX, palette::accent())
                } else {
                    (icons::CHECK_BOX_OUTLINE_BLANK, palette::MUTED)
                };
                icons::paint(p, r.right_center() - vec2(36., 0.), 24., icon, ink);
                if hit.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    match at {
                        Some(at) => drop(draft.remove(at)),
                        None if draft.len() < 8 => draft.push(code.into()),
                        None => {}
                    }
                }
            }
        });
        dialog::buttons(ui, |ui| {
            save = crate::buttons::filled(ui, None, "Save").clicked();
            done = crate::buttons::text(ui, None, "Cancel", palette::accent()).clicked();
            if crate::buttons::text(ui, None, "Clear", palette::accent()).clicked() {
                draft.clear();
            }
        });
    });
    if save {
        *codes = draft.join(",");
    }
    ctx.data_mut(|d| d.insert_temp(id.with("draft"), draft));
    if closed || done || save {
        open(&ctx, id, false);
    }
}

/// Someone's picture in a circle, or their initial when there is none.
pub fn face(p: &Painter, center: Pos2, radius: f32, name: &str, picture: Option<egui::TextureId>) {
    if let Some(texture) = picture {
        let r = Rect::from_center_size(center, vec2(radius, radius) * 2.);
        let whole = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        p.add(egui::epaint::RectShape::filled(r, radius, WHITE).with_texture(texture, whole));
        return;
    }
    p.circle_filled(center, radius, palette::accent());
    let initial = name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    p.text(center, egui::Align2::CENTER_CENTER, initial, fonts::semibold(radius * 0.8), palette::on_accent());
}
