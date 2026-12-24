//! One catalog as a grid that loads more as it scrolls, and My list. After
//! the Flutter app's catalog_screen.dart.
use super::{Desktop, bar::panel};
use couchmates_desktop::{
    cards::{self, Card},
    catalog::{Item, Row},
    fonts, icons, palette,
    work::Job,
};
use eframe::egui::{
    Align2, Color32, CursorIcon, Popup, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo,
    pos2, vec2,
};

/// The open catalog. It pages on its own, so home's shelf stays as it was.
#[derive(Default)]
pub struct Library {
    row: Option<Row>,
    /// The genre that was picked, while its titles load.
    genre: Option<String>,
    job: Job<Result<Row, String>>,
    error: Option<String>,
}

impl Library {
    pub fn new(row: Option<&Row>) -> Self {
        Self { row: row.cloned(), ..Default::default() }
    }
}

/// A title on its own line.
pub fn heading(ui: &mut Ui, text: &str, size: f32) {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), size * 1.28), Sense::hover());
    hit.widget_info(|| WidgetInfo::labeled(Role::Heading, true, text));
    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, text, fonts::heading(size), Color32::WHITE);
}

impl Desktop {
    /// Posters with names, `gutter` in from both sides. Gives back the clicked one.
    fn posters(&mut self, ui: &mut Ui, items: &[Item]) -> Option<Item> {
        let base = f32::from(self.preferences.poster_width);
        let (art, owned) = (&mut self.art, &mut self.owned);
        let mixed = items.iter().any(|i| !i.in_library);
        let mut picked = None;
        cards::grid(ui, base, items.len(), |ui, i, width| {
            let item = &items[i];
            let card = Card {
                id: &item.id,
                name: &item.name,
                url: item.poster.as_deref(),
                note: item.release.as_deref().or(item.year.as_deref()),
                caption: true,
                progress: None,
            };
            let mark = |ui: &mut Ui, r| {
                if mixed && let Some(owned) = owned.get(ui.ctx(), item) {
                    cards::library_mark(ui, r, owned);
                }
            };
            if cards::poster(ui, art, card, width, mark).clicked() {
                picked = Some(item.clone());
            }
        });
        picked
    }

    pub fn my_list(&mut self, ui: &mut Ui) {
        ui.add_space(28.);
        heading(ui, "My list", 28.);
        ui.add_space(24.);
        if self.saved.is_empty() {
            let text = "Titles you save with the bookmark button on a details page show up here.";
            cards::message(ui, icons::BOOKMARK_BORDER, text, false);
            return;
        }
        let items = std::mem::take(&mut self.saved);
        let picked = self.posters(ui, &items);
        self.saved = items;
        ui.add_space(24.);
        if let Some(item) = picked {
            self.open(&ui.ctx().clone(), item);
        }
    }

    pub fn catalog(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        match self.library.job.take() {
            Some(Ok(row)) => self.library.row = Some(row),
            Some(Err(error)) => self.library.error = Some(error),
            None => {}
        }
        let Some(row) = self.library.row.take() else {
            cards::message(ui, icons::MOVIE, "Nothing here.", false);
            return;
        };
        ui.add_space(28.);
        let genre = self.library.genre.clone().or(row.genre.clone());
        let (leave, chosen) = header(ui, &row, genre.as_deref(), self.shade);
        ui.add_space(24.);
        let changing = self.library.genre.is_some() && self.library.job.busy();
        let mut picked = None;
        let mut load = None;
        if changing {
            cards::waiting(ui);
        } else if row.items.is_empty() && self.library.error.is_none() {
            cards::message(ui, icons::MOVIE, "Nothing here.", false);
        } else if let Some(error) = self.library.error.clone().filter(|_| row.items.is_empty()) {
            if cards::message(ui, icons::CLOUD_OFF, &error, true) {
                load = Some(self.library.genre.clone());
            }
        } else {
            picked = self.posters(ui, &row.items);
            let end = ui.cursor().top();
            let near = end < ctx.content_rect().bottom() + 600.;
            if self.library.job.busy() {
                ui.add_space(24.);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
                let spot = Rect::from_center_size(r.center(), vec2(36., 36.));
                ui.put(spot, eframe::egui::Spinner::new().size(36.).color(palette::accent()));
            } else if row.has_more && near && self.library.error.is_none() {
                let row = row.clone();
                self.library.job = Job::new(&ctx, async move { row.more().await });
            }
            ui.add_space(24.);
        }
        if let Some(choice) = chosen.or(load) {
            self.library.error = None;
            // An empty name stands for every genre while they load.
            self.library.genre = Some(choice.clone().unwrap_or_default());
            let row = row.clone();
            self.library.job = Job::new(&ctx, async move { row.filter(choice.as_deref()).await });
        } else if !self.library.job.busy() && self.library.error.is_none() {
            self.library.genre = None;
        }
        self.library.row = Some(row);
        if let Some(item) = picked {
            self.open(&ctx, item);
        }
        if leave {
            self.back(&ctx);
        }
    }
}

/// The back button, the kind and name of the catalog, and its genres. Gives
/// back whether to leave, and the genre that was picked.
#[expect(clippy::option_option, reason = "the inner None is every genre")]
fn header(ui: &mut Ui, row: &Row, genre: Option<&str>, shade: Color32) -> (bool, Option<Option<String>>) {
    let genre = genre.filter(|g| !g.is_empty());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.), Sense::hover());
    let spot = Rect::from_min_size(pos2(r.left(), r.bottom() - 42.), vec2(40., 40.));
    ui.painter().circle_filled(spot.center(), 20., Color32::from_white_alpha(20));
    let leave = ui
        .scope_builder(UiBuilder::new().max_rect(spot), |ui| icons::button(ui, icons::ARROW_BACK, 24., "Back"))
        .inner
        .clicked();
    let left = r.left() + 52.;
    let mut format = eframe::egui::TextFormat::simple(fonts::semibold(12.), palette::accent());
    format.extra_letter_spacing = 1.4;
    let eyebrow = match &row.addon {
        Some(addon) => format!("{}  ·  From {addon}", row.group),
        None => format!("{}  ·  Your library", row.group),
    };
    let group = eframe::egui::text::LayoutJob::single_section(eyebrow.to_uppercase(), format);
    let group = ui.painter().layout_job(group);
    ui.painter().galley(pos2(left, r.top()), group, Color32::WHITE);
    let room = r.width() - 52. - if row.genres.is_empty() { 0. } else { 170. };
    let name = cards::lines(ui.painter(), &row.name, fonts::heading(28.), Color32::WHITE, room, 1, 0.);
    ui.painter().galley(pos2(left, r.bottom() - name.size().y), name, Color32::WHITE);
    if row.genres.is_empty() {
        return (leave, None);
    }
    let label = genre.unwrap_or("Genres");
    let words = cards::lines(ui.painter(), label, fonts::semibold(14.), Color32::WHITE, 120., 1, 0.);
    let size = vec2(words.size().x + 54., 38.);
    let place = Rect::from_min_max(r.max - size, r.max);
    let hit = ui.interact(place, ui.scope_id().with("genres"), Sense::click());
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Genre: {label}")));
    let edge = if hit.hovered() || hit.has_focus() { 230 } else { 138 };
    ui.painter().rect(place, 4, Color32::BLACK, Stroke::new(1., Color32::from_white_alpha(edge)), StrokeKind::Inside);
    ui.painter().galley(pos2(place.left() + 14., place.center().y - words.size().y / 2.), words, Color32::WHITE);
    icons::paint(ui.painter(), place.right_center() - vec2(22., 0.), 20., icons::ARROW_DROP_DOWN, Color32::WHITE);
    let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
    let mut chosen = None;
    Popup::menu(&hit).frame(panel(shade)).show(|ui| {
        ui.set_width(200.);
        ui.spacing_mut().item_spacing.y = 0.;
        ScrollArea::vertical().max_height(420.).show(ui, |ui| {
            for option in std::iter::once(None).chain(row.genres.iter().map(|g| Some(g.as_str()))) {
                if super::bar::choice(ui, option.unwrap_or("All genres"), option == genre, 192.) {
                    chosen = Some(option.map(str::to_owned));
                    ui.close();
                }
            }
        });
    });
    (leave, chosen)
}
