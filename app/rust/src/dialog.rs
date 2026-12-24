//! A question or a short form in the middle of the window, over a dimmed page.
//! After Flutter's AlertDialog and SimpleDialog.
use crate::{cards, fonts, icons, palette};
use eframe::egui::{
    Align, Color32, Context, CursorIcon, Frame, Id, Layout, Margin, Modal, Role, ScrollArea, Sense, Ui, WidgetInfo,
    pos2, vec2,
};

/// Space between a dialog's edge and its text.
pub const PAD: f32 = 24.;

/// Draw a dialog. `add` fills it from edge to edge. True when the user closed
/// it, with Escape or a click beside it.
pub fn show(ctx: &Context, name: &str, title: &str, width: f32, add: impl FnOnce(&mut Ui)) -> bool {
    let screen = ctx.content_rect();
    let width = width.min(screen.width() - 80.);
    let frame = Frame::NONE.fill(palette::PANEL).corner_radius(28).inner_margin(Margin::symmetric(0, 24));
    let back = Color32::from_black_alpha(138);
    let modal = Modal::new(Id::unique(("dialog", name))).frame(frame).backdrop_color(back).show(ctx, |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing = vec2(0., 0.);
        let words = cards::lines(ui.painter(), title, fonts::heading(24.), Color32::WHITE, width - PAD * 2., 0, 0.);
        let (r, hit) = ui.allocate_exact_size(vec2(width, words.size().y + 16.), Sense::hover());
        hit.widget_info(|| WidgetInfo::labeled(Role::Heading, true, title));
        ui.painter().galley(pos2(r.left() + PAD, r.top()), words, Color32::WHITE);
        add(ui);
    });
    modal.should_close()
}

/// The part of a dialog that keeps clear of its edges.
pub fn body<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = Frame::NONE.inner_margin(Margin::symmetric(PAD as i8, 0));
    frame
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// The buttons at the foot of a dialog, from the right.
pub fn buttons(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.add_space(24.);
    body(ui, |ui| {
        let row = vec2(ui.available_width(), 32.);
        ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            add(ui);
        });
    });
}

/// A list of choices of which one is on. Gives back the one that was picked.
pub fn options<'a>(ui: &mut Ui, current: Option<usize>, names: impl Iterator<Item = &'a str>) -> Option<usize> {
    let most = ui.ctx().content_rect().height() - 200.;
    let mut picked = None;
    ScrollArea::vertical().max_height(most).show(ui, |ui| {
        for (i, name) in names.enumerate() {
            let on = current == Some(i);
            let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::click());
            hit.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
            let p = ui.painter();
            if hit.hovered() || hit.has_focus() {
                p.rect_filled(r, 0, Color32::from_white_alpha(20));
            }
            let (icon, ink) = if on {
                (icons::RADIO_BUTTON_CHECKED, palette::accent())
            } else {
                (icons::RADIO_BUTTON_UNCHECKED, palette::MUTED)
            };
            icons::paint(p, r.left_center() + vec2(28., 0.), 24., icon, ink);
            let words = cards::lines(p, name, fonts::body(16.), Color32::WHITE, r.width() - 80., 1, 0.);
            p.galley(pos2(r.left() + 56., r.center().y - words.size().y / 2.), words, Color32::WHITE);
            if hit.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                picked = Some(i);
            }
        }
    });
    picked
}
