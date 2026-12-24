//! A title that isn't in the library: its details, and asking for it. As the
//! Flutter app's request dialog.
use super::{Job, Requests, board::others, launch, open, parts, take, title_key};
use crate::{
    art::{Art, Kind, Look},
    buttons, cards,
    catalog::Item,
    fonts,
    hub::Hub,
    icons, palette,
};
use couchmates_core::api::{MediaRequest, request_status};
use eframe::egui::{Align, Color32, Context, CornerRadius, Frame, Layout, Margin, Modal, ScrollArea, Sense, Ui, vec2};

pub(super) struct Dialog {
    item: Item,
    /// Fuller details from the catalogs, once they arrive.
    details: Job<Item>,
    full: Option<Item>,
}

/// "Asked by you and 2 others".
fn askers(request: &MediaRequest) -> String {
    let who = &request.requested_by;
    match who.len() {
        0 => "Nobody is waiting on it".into(),
        _ if !request.mine => format!("Asked by {}", who.join(", ")),
        1 => "Asked by you".into(),
        n => format!("Asked by you and {}", others(n - 1)),
    }
}

fn line(ui: &mut Ui, text: &str, font: eframe::egui::FontId, ink: Color32, rows: usize) {
    let galley = cards::lines(ui.painter(), text, font.clone(), ink, ui.available_width(), rows, 1.4);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y), Sense::hover());
    ui.painter().galley(r.min, galley, ink);
}

impl Requests {
    /// Show the dialog for a title.
    pub fn open(&mut self, ctx: &Context, item: &Item) {
        let details = if item.description.is_empty() {
            let item = item.clone();
            launch(ctx, async move { Ok(item.look_up().await?.item) })
        } else {
            None
        };
        self.dialog = Some(Dialog { item: item.clone(), details, full: None });
    }

    /// Whether the dialog is up, so Escape closes it and not the page.
    pub fn dialog_open(&self) -> bool {
        self.dialog.is_some()
    }

    /// Draw the dialog, if one is open. Called once per frame, after the page.
    pub fn show_dialog(&mut self, ctx: &Context, hub: &Hub, art: &mut Art) {
        let Some(mut dialog) = self.dialog.take() else { return };
        if let Some(Ok(full)) = take(&mut dialog.details) {
            dialog.full = Some(full);
        }
        let screen = ctx.content_rect();
        let width = (screen.width() - 80.).min(608.);
        let frame = Frame::new().fill(palette::PANEL).corner_radius(CornerRadius::same(28)).inner_margin(Margin {
            left: 24,
            right: 24,
            top: 20,
            bottom: 24,
        });
        let modal = Modal::new(eframe::egui::Id::unique("request dialog"))
            .backdrop_color(Color32::from_black_alpha(138))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(width - 48.);
                ui.spacing_mut().item_spacing = vec2(0., 0.);
                self.dialog_body(ui, hub, art, &dialog, screen.height() - 200.)
            });
        if !modal.should_close() && !modal.inner {
            self.dialog = Some(dialog);
        }
    }

    /// True when the user closed it.
    fn dialog_body(&mut self, ui: &mut Ui, hub: &Hub, art: &mut Art, dialog: &Dialog, height: f32) -> bool {
        let meta = dialog.full.as_ref().unwrap_or(&dialog.item);
        let request = self.of(&dialog.item).cloned();
        ScrollArea::vertical().max_height(height).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(120., 180.), Sense::hover());
                let poster = meta.poster.as_deref().or(dialog.item.poster.as_deref());
                if !art.cover(ui, r, poster, Look::new(Kind::Poster).radius(8)) {
                    cards::horizon(ui.painter(), r, &meta.id);
                }
                ui.add_space(18.);
                ui.vertical(|ui| {
                    line(ui, &meta.name, fonts::heading(22.), Color32::WHITE, 0);
                    ui.add_space(1.);
                    let facts = [
                        Some(if meta.kind == "series" { "Series" } else { "Movie" }.to_owned()),
                        meta.release.clone().or(meta.year.clone()),
                        meta.rating.map(|r| format!("IMDb {r}")),
                    ];
                    let facts = facts.into_iter().flatten().collect::<Vec<_>>().join(" · ");
                    line(ui, &facts, fonts::body(12.), palette::MUTED, 0);
                    ui.add_space(9.);
                    if let Some(request) = &request {
                        let (word, icon, color) = parts::look(&request.status);
                        let (r, _) = ui.allocate_exact_size(vec2(120., 22.), Sense::hover());
                        cards::chip(ui.painter(), r.min, word, icon, color);
                        ui.add_space(6.);
                        line(ui, &askers(request), fonts::body(12.), Color32::WHITE, 0);
                        if let Some(note) = &request.note {
                            ui.add_space(4.);
                            line(ui, &format!("Admin: {note}"), fonts::body(12.), palette::MUTED, 0);
                        }
                        ui.add_space(9.);
                    }
                    if !meta.description.is_empty() {
                        line(ui, &meta.description, fonts::body(14.), Color32::WHITE, 8);
                    }
                    ui.add_space(9.);
                    let note = "Not in the library. A request goes to the admin, who adds titles by hand.";
                    line(ui, note, fonts::body(12.), palette::FAINT, 0);
                });
            });
        });
        ui.add_space(8.);
        let mut close = false;
        let row = vec2(ui.available_width(), 32.);
        ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            let item = &dialog.item;
            let key = title_key(&item.kind, &item.id);
            let busy = self.busy(&key);
            match &request {
                Some(r) if r.mine && open(r) => {
                    let hit = ui.add_enabled_ui(!busy, |ui| buttons::outlined(ui, None, "Withdraw my request")).inner;
                    if hit.clicked() {
                        self.withdraw(ui.ctx(), hub, key, vec![r.id.clone()], None);
                    }
                }
                Some(r) if r.mine || r.status == request_status::ADDED => {}
                other => {
                    let text = if other.is_some() { "I want it too" } else { "Request" };
                    if ui.add_enabled_ui(!busy, |ui| buttons::filled(ui, Some(icons::ADD), text)).inner.clicked() {
                        self.ask(ui.ctx(), hub, item, None);
                    }
                }
            }
            close = buttons::text(ui, None, "Close", palette::accent()).clicked();
        });
        close
    }
}
