//! The panel that rises from the foot of the window for a choice or a task
//! over the page, like Flutter's bottom sheets.
use crate::{cards, fonts, motion, palette};
use eframe::egui::{
    Align2, Color32, Context, CornerRadius, CursorIcon, Frame, Id, Margin, Modal, Order, Rect, Role, ScrollArea, Sense,
    Ui, WidgetInfo, pos2, vec2,
};

/// Draw a sheet. True when the user closed it, with Escape or a click beside it.
pub fn show(ctx: &Context, name: &str, width: f32, add: impl FnOnce(&mut Ui)) -> bool {
    let screen = ctx.content_rect();
    let id = Id::unique(("sheet", name));
    // A sheet that was closed slides in again the next time.
    let frame = ctx.cumulative_frame_nr();
    let (last, visit) = ctx.data(|d| d.get_temp::<(u64, u64)>(id)).unwrap_or((0, 0));
    let visit = if last + 1 < frame { frame } else { visit };
    ctx.data_mut(|d| d.insert_temp(id, (frame, visit)));
    let t = motion::appear(ctx, (name, visit), 0.25);

    let width = width.min(screen.width());
    let area = Modal::default_area(id).order(Order::Foreground).anchor(Align2::CENTER_BOTTOM, vec2(0., 40. * (1. - t)));
    let corners = CornerRadius { nw: 28, ne: 28, ..Default::default() };
    let panel = Frame::NONE.fill(palette::PANEL).corner_radius(corners).inner_margin(Margin::ZERO);
    let back = Color32::from_black_alpha((138. * t) as u8);
    let modal = Modal::new(id).area(area).frame(panel).backdrop_color(back).show(ctx, |ui| {
        ui.multiply_opacity(t);
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 0.;
        let (top, _) = ui.allocate_exact_size(vec2(width, 36.), Sense::hover());
        let grip = Rect::from_center_size(top.center(), vec2(32., 4.));
        ui.painter().rect_filled(grip, 2, palette::MUTED.gamma_multiply(0.4));
        // Left to itself, a sheet only gets the room it had in the last frame,
        // so it could never grow, such as when a room starts.
        let most = screen.height() * 0.7;
        ScrollArea::vertical().max_height(most).min_scrolled_height(most).show(ui, |ui| {
            ui.set_width(width);
            add(ui);
            ui.add_space(20.);
        });
    });
    modal.should_close()
}

/// A sheet's title.
pub fn title(ui: &mut Ui, text: &str) {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
    hit.widget_info(|| WidgetInfo::labeled(Role::Heading, true, text));
    ui.painter().text(pos2(r.left() + 24., r.top() + 4.), Align2::LEFT_TOP, text, fonts::body(18.), Color32::WHITE);
}

/// One line to pick, with its details under it.
pub fn choice(ui: &mut Ui, name: &str, note: &str) -> bool {
    let width = ui.available_width();
    let p = ui.painter().clone();
    let words = cards::lines(&p, name, fonts::body(16.), Color32::WHITE, width - 88., 1, 0.);
    let detail = cards::lines(&p, note, fonts::body(14.), palette::MUTED, width - 88., 2, 0.);
    let both = words.size().y + if note.is_empty() { 0. } else { detail.size().y + 1. };
    let (r, hit) = ui.allocate_exact_size(vec2(width, both + 20.), Sense::click());
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    if hit.hovered() || hit.has_focus() {
        p.rect_filled(r, 0, Color32::from_white_alpha(20));
    }
    crate::icons::paint(&p, r.left_center() + vec2(36., 0.), 24., crate::icons::PLAY_CIRCLE, palette::MUTED);
    let top = r.center().y - both / 2.;
    let below = top + words.size().y + 1.;
    p.galley(pos2(r.left() + 64., top), words, Color32::WHITE);
    if !note.is_empty() {
        p.galley(pos2(r.left() + 64., below), detail, Color32::WHITE);
    }
    hit.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
