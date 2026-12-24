//! Search: every title of the library and the public catalogs. After the
//! Flutter app's search_screen.dart.
use super::Desktop;
use couchmates_desktop::{
    cards::{self, Card},
    catalog::{self, Item, Row},
    fields, fonts, icons, palette,
    work::Job,
};
use eframe::egui::{Id, Key, Ui, vec2};

#[derive(Default)]
pub struct Search {
    text: String,
    /// What `found` answers.
    asked: String,
    /// When the text last changed, until it is searched for.
    changed: Option<f64>,
    job: Job<Result<Vec<Row>, String>>,
    found: Option<Result<Vec<Item>, String>>,
    /// Put the cursor in the field.
    pub focus: bool,
}

impl Search {
    fn settle(&mut self, ui: &Ui, config: &couchmates_core::api::AppConfig) {
        let now = ui.input(|i| i.time);
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        let Some(since) = self.changed else { return };
        let left = 0.4 - (now - since);
        if left > 0. && !enter {
            ui.ctx().request_repaint_after_secs(left as f32 + 0.01);
            return;
        }
        self.changed = None;
        let query = self.text.trim().to_owned();
        if query == self.asked && (self.job.busy() || matches!(self.found, Some(Ok(_)))) {
            return;
        }
        self.found = None;
        self.asked.clone_from(&query);
        if query.chars().count() < 2 {
            self.job = Job::default();
            self.asked.clear();
            return;
        }
        let config = config.clone();
        self.job = Job::new(ui.ctx(), async move { catalog::search(&config, &query).await });
    }

    fn receive(&mut self) {
        let Some(answer) = self.job.take() else { return };
        self.found = Some(answer.map(|rows| {
            let mut seen = std::collections::HashSet::new();
            let items = rows.into_iter().flat_map(|r| r.items);
            items.filter(|i| seen.insert((i.kind.clone(), i.id.clone()))).collect()
        }));
    }
}

impl Desktop {
    pub fn search(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let config = self.session.as_ref().unwrap().1.clone();
        ui.add_space(28.);
        let id = Id::unique("search-field");
        if std::mem::take(&mut self.search.focus) {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        let width = ui.available_width().min(720.);
        if fields::search(ui, id, &mut self.search.text, "Search any movie or show", width).changed() {
            self.search.changed = Some(ctx.input(|i| i.time));
        }
        self.search.settle(ui, &config);
        self.search.receive();
        ui.add_space(12.);
        if self.search.job.busy() {
            cards::waiting(ui);
            return;
        }
        let found = match self.search.found.take() {
            Some(Ok(found)) => found,
            Some(Err(error)) => {
                if cards::message(ui, icons::CLOUD_OFF, &error, true) {
                    self.search.asked.clear();
                    self.search.changed = Some(0.);
                }
                self.search.found = Some(Err(error));
                return;
            }
            None => {
                cards::message(
                    ui,
                    icons::SEARCH,
                    "Type a title to search. If it isn’t in the library, you can request it. Your requests are in \
                     the Requests tab.",
                    false,
                );
                return;
            }
        };
        if found.is_empty() {
            let text = format!("Nothing found for “{}”.", self.search.asked);
            cards::message(ui, icons::SEARCH_OFF, &text, false);
            self.search.found = Some(Ok(found));
            return;
        }
        let owned = found.iter().filter(|i| i.in_library).count();
        let summary = if owned == 0 {
            "None of these are in the library yet. Request the one you want.".to_owned()
        } else {
            format!("{owned} in the library. Request anything that isn’t.")
        };
        cards::paragraph(ui, &summary, fonts::body(14.), palette::MUTED, 0, 0.);
        ui.add_space(16.);
        let base = f32::from(self.preferences.poster_width);
        let art = &mut self.art;
        let (hub, requests) = (&self.session.as_ref().unwrap().0, &mut self.requests);
        let mut picked = None;
        cards::grid(ui, base, found.len(), |ui, i, width| {
            let item = &found[i];
            let card = Card {
                id: &item.id,
                name: &item.name,
                url: item.poster.as_deref(),
                note: item.release.as_deref().or(item.year.as_deref()),
                caption: true,
                progress: None,
            };
            let hit = cards::poster(ui, art, card, width, |ui, r| {
                let at = r.min + vec2(8., 8.);
                if let Some((text, icon, ink)) = requests.badge(item) {
                    cards::chip(ui.painter(), at, &text, icon, ink);
                } else if item.in_library {
                    cards::chip(ui.painter(), at, "In library", icons::CHECK_CIRCLE, palette::accent());
                }
                requests.ask_button(ui, hub, item, r);
            });
            if hit.clicked() {
                picked = Some(item.clone());
            }
        });
        ui.add_space(24.);
        self.search.found = Some(Ok(found));
        if let Some(item) = picked {
            self.open(&ctx, item);
        }
    }
}
