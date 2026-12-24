//! The Requests page: the user's requests and everyone's, the requested
//! titles that just reached the library, and the next episodes of requested
//! shows. As the Flutter app's requests_screen.dart.
use super::{
    Finding, Group, Open, Requests,
    board::most_wanted,
    launch, parts, take, title_key,
    upcoming::{self, airs},
};
use crate::{
    art::{Art, Kind, Look},
    buttons,
    cards::{self, Card},
    catalog::{self, Arrived, Item},
    fonts,
    hub::Hub,
    icons, palette,
};
use chrono::{Local, Utc};
use couchmates_core::api::{AppConfig, MediaRequest, request_status};
use eframe::egui::{
    Align2, Color32, CursorIcon, Rect, Response, Role, ScrollArea, Sense, Spinner, Ui, UiBuilder, WidgetInfo, pos2,
    vec2,
};

const TABS: [&str; 4] = ["My requests", "All requests", "Just added", "Coming soon"];

/// Tabs with an accent line under the chosen one.
fn tabs(ui: &mut Ui, left: f32, top: f32, current: &mut usize) {
    let p = ui.painter().clone();
    let mut x = left;
    for (i, name) in TABS.iter().enumerate() {
        let galley = cards::lines(&p, name, fonts::body(14.), Color32::WHITE, 400., 1, 0.);
        let width = galley.size().x;
        let r = Rect::from_min_size(pos2(x, top), vec2(width + 32., 48.));
        let hit = ui.interact(r, ui.scope_id().with(name), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        hit.widget_info(|| WidgetInfo::selected(Role::Tab, true, i == *current, *name));
        if hit.hovered() || hit.has_focus() {
            p.rect_filled(r, 0, Color32::from_white_alpha(10));
        }
        let ink = if i == *current { palette::accent() } else { palette::MUTED };
        p.galley_with_override_text_color(pos2(x + 16., top + 23. - galley.size().y / 2.), galley, ink);
        if hit.clicked() {
            *current = i;
        }
        if i == *current {
            let id = ui.scope_id().with("line");
            let from = ui.ctx().animate_value_with_time(id.with("x"), x + 16. - left, 0.25) + left;
            let wide = ui.ctx().animate_value_with_time(id.with("w"), width, 0.25);
            let line = Rect::from_min_size(pos2(from, top + 45.), vec2(wide, 3.));
            let corners = eframe::egui::CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 };
            p.rect_filled(line, corners, palette::accent());
        }
        x += width + 32.;
    }
}

/// A row the width of the page that opens something, with a small poster.
/// Its content starts 56 from the poster's left edge.
fn row(ui: &mut Ui, art: &mut Art, gutter: f32, height: f32, name: &str, id: &str, poster: Option<&str>) -> Response {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    if hit.gained_focus() {
        hit.scroll_to_me(None);
    }
    if ui.is_rect_visible(r) {
        if hit.hovered() || hit.has_focus() {
            let r = r.shrink2(vec2(gutter - 16., 0.));
            ui.painter().rect_filled(r, 0, Color32::from_white_alpha(if hit.has_focus() { 26 } else { 10 }));
        }
        let place = Rect::from_min_size(pos2(r.left() + gutter, r.center().y - 24.), vec2(44., 48.));
        if !art.cover(ui, place, poster, Look::new(Kind::Poster).radius(4)) {
            cards::horizon(ui.painter(), place, id);
        }
    }
    hit.on_hover_cursor(CursorIcon::PointingHand)
}

impl<T: Send + 'static> Finding<T> {
    /// Look again when `of` changed, and collect the answer.
    fn update(
        &mut self,
        ui: &Ui,
        of: String,
        job: impl FnOnce() -> futures_util::future::BoxFuture<'static, Result<T, String>>,
    ) {
        if self.of.as_ref() != Some(&of) {
            self.of = Some(of);
            self.result = None;
            self.job = launch(ui.ctx(), job());
        }
        if let Some(result) = take(&mut self.job) {
            self.result = Some(result);
        }
    }
}

impl Requests {
    /// The page, over the whole width and what is left of the window's height.
    pub fn page(&mut self, ui: &mut Ui, hub: &Hub, config: &AppConfig, art: &mut Art, poster_width: f32) {
        // Coming to the page asks for the newest answers.
        let frame = ui.ctx().cumulative_frame_nr();
        if self.drawn + 1 < frame && self.load.is_none() {
            self.next = None;
            ui.ctx().request_repaint();
        }
        self.drawn = frame;
        ui.spacing_mut().item_spacing = vec2(0., 0.);
        let area = ui.available_rect_before_wrap();
        let gutter = palette::gutter(area.width());
        ui.painter().text(
            pos2(area.left() + gutter, area.top() + 44.),
            Align2::LEFT_CENTER,
            "Requests",
            fonts::heading(24.),
            Color32::WHITE,
        );
        tabs(ui, area.left() + gutter - 12., area.top() + 64., &mut self.tab);
        let body = area.with_min_y(area.top() + 112.);
        ui.scope_builder(UiBuilder::new().max_rect(body).id_salt(self.tab), |ui| {
            let Some(board) = &self.board else {
                match &self.error {
                    Some(e) if cards::message(ui, icons::CLOUD_OFF, e, true) => {
                        self.error = None;
                        self.next = None;
                        ui.ctx().request_repaint();
                    }
                    Some(_) => {}
                    None => cards::waiting(ui),
                }
                return;
            };
            self.alerts.seen();
            let (all, now) = (self.groups.clone(), Utc::now().timestamp());
            let of = board.iter().filter(|r| r.status == request_status::ADDED);
            let of = of.map(|r| format!("{}@{}", r.id, r.updated_at)).collect::<Vec<_>>().join(",");
            self.arrived.update(ui, of, || {
                let wanted = candidates(&all, now);
                Box::pin(catalog::arrived(config.clone(), wanted))
            });
            let shows = all.iter().filter(|g| g.first().kind == "series");
            let of = shows.map(|g| format!("{}:{}", g.first().title_id, g.status())).collect::<Vec<_>>().join(",");
            self.upcoming.update(ui, of, || Box::pin(upcoming::find(config.clone(), board.clone())));
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match self.tab {
                0 | 1 => self.list(ui, hub, config, art, gutter, &all),
                2 => self.just_added(ui, config, art, gutter, poster_width),
                _ => self.coming_soon(ui, config, art, gutter),
            });
        });
    }

    fn list(&mut self, ui: &mut Ui, hub: &Hub, config: &AppConfig, art: &mut Art, gutter: f32, all: &[Group]) {
        let shown = all.iter().filter(|g| (self.tab == 1 || g.mine()) && !self.alerts.cleared(g)).collect();
        let shown = most_wanted(shown);
        if shown.is_empty() {
            let text = if self.tab == 0 {
                "You haven't asked for anything yet. Search for a title, and if it isn't in the library, request it."
            } else {
                "Nobody has asked for anything yet."
            };
            cards::message(ui, icons::INBOX, text, false);
            return;
        }
        let answered = shown.iter().filter(|g| !g.waiting()).count();
        if answered > 0 {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
            let spot = Rect::from_min_size(r.min + vec2(gutter, 8.), vec2(r.width() - 2. * gutter, 32.));
            let text = format!("Clear {answered} answered");
            let mut ui = ui.new_child(UiBuilder::new().max_rect(spot));
            let hit = buttons::text(&mut ui, Some(icons::CLEAR_ALL), &text, palette::accent());
            if hit.clicked() {
                self.alerts.clear(shown.iter().copied().filter(|g| !g.waiting()));
            }
        }
        for group in shown {
            self.tile(ui, hub, config, art, gutter, group);
        }
        ui.add_space(24.);
    }

    /// One movie or show: its status, the admin's note, who asked, and
    /// Withdraw or "I want it too".
    fn tile(&mut self, ui: &mut Ui, hub: &Hub, config: &AppConfig, art: &mut Art, gutter: f32, group: &Group) {
        let first = group.first();
        let notes = group.notes();
        let notes = &notes[..notes.len().min(2)];
        let height = 72. + 8. * notes.len() as f32;
        let hit = row(ui, art, gutter, height, &first.name, &first.title_id, first.poster.as_deref());
        let r = hit.rect;
        if !ui.is_rect_visible(r) {
            return;
        }
        let key = title_key(&first.kind, &first.title_id);
        let right = r.right() - gutter;
        let spot = Rect::from_min_max(pos2(right - 220., r.center().y - 20.), pos2(right, r.center().y + 20.));
        let layout = eframe::egui::Layout::right_to_left(eframe::egui::Align::Center);
        let builder = UiBuilder::new().max_rect(spot).layout(layout).id_salt(&key);
        let mut side = ui.new_child(builder);
        if self.busy(&key) {
            side.add(Spinner::new().size(20.).color(palette::accent()));
        } else if group.joinable().next().is_some() {
            if buttons::tonal(&mut side, Some(icons::ADD), "I want it too").clicked() {
                self.join(ui.ctx(), hub, group);
            }
        } else if group.withdrawable().next().is_some() && buttons::outlined(&mut side, None, "Withdraw").clicked() {
            let ids = group.withdrawable().map(|r| r.id.clone()).collect();
            let said = format!("Withdrew your request for {}.", first.name);
            self.withdraw(ui.ctx(), hub, key.clone(), ids, Some(said));
        }
        let end = side.min_rect().left();

        let left = r.left() + gutter + 56.;
        let mut y = r.center().y - if notes.is_empty() { 18. } else { 20. + 8. * notes.len() as f32 };
        let p = ui.painter().clone();
        let (word, icon, color) = parts::group_label(group);
        let askers = group.askers();
        let wanted = (group.waiting() && askers.len() > 1).then(|| format!("{} want it", askers.len()));
        let chip = |text: &str| cards::chip_width(&p, text);
        let chips = 10. + chip(&word) + wanted.as_ref().map_or(0., |w| 6. + chip(w));
        let room = end - 16. - left;
        let name = cards::lines(&p, &first.name, fonts::body(16.), Color32::WHITE, (room - chips).max(60.), 1, 0.);
        let after = left + name.size().x + 10.;
        p.galley(pos2(left, y + 12. - name.size().y / 2.), name, Color32::WHITE);
        let clip = p.with_clip_rect(r.with_max_x(end - 8.).intersect(ui.clip_rect()));
        let mark = cards::chip(&clip, pos2(after, y + 1.), &word, icon, color);
        if let Some(text) = wanted {
            let at = pos2(mark.right() + 6., y + 1.);
            let fire = cards::chip(&clip, at, &text, icons::FIRE, palette::accent());
            ui.interact(fire, hit.id.with("askers"), Sense::hover()).on_hover_text(askers.join(", "));
        }
        y += 24.;
        for (text, ink) in std::iter::once((group.summary(), palette::MUTED))
            .chain(notes.iter().map(|n| (format!("Admin: {n}"), Color32::WHITE)))
        {
            let galley = cards::lines(&p, &text, fonts::body(12.), ink, room, 1, 0.);
            p.galley(pos2(left, y + 8. - galley.size().y / 2.), galley, ink);
            y += 16.;
        }
        if hit.clicked() {
            if first.kind == "series" || first.status == request_status::ADDED {
                self.open_title(config, first);
            } else if let Ok(item) = Item::requested(config, first) {
                self.open(ui.ctx(), &item);
            }
        }
    }

    /// Requested titles that reached the library in the last month.
    fn just_added(&mut self, ui: &mut Ui, config: &AppConfig, art: &mut Art, gutter: f32, poster_width: f32) {
        if config.addon.is_none() {
            cards::message(ui, icons::CLOUD_OFF, "The library can't be reached.", false);
            return;
        }
        let list = match &self.arrived.result {
            None => return cards::waiting(ui),
            Some(Ok(list)) if !list.is_empty() => list,
            Some(_) => {
                let text = "Nothing new yet. Requested titles show up here once they're in the library.";
                if cards::message(ui, icons::NEW_RELEASES, text, true) {
                    self.refresh();
                }
                return;
            }
        };
        let mut wanted = None;
        ui.add_space(16.);
        let inner =
            Rect::from_min_max(ui.cursor().min + vec2(gutter, 0.), pos2(ui.max_rect().right() - gutter, f32::INFINITY));
        let used = ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            cards::grid(ui, poster_width, list.len(), |ui, i, width| {
                let Arrived { item, videos, episodes, .. } = &list[i];
                let mine = self.group_mine(&list[i]);
                let label = match episodes.first() {
                    None => if mine { "You asked" } else { "New" }.to_owned(),
                    Some(v) => {
                        let more = if episodes.len() > 1 { format!(" +{}", episodes.len() - 1) } else { String::new() };
                        format!("S{} E{}{more}", v.season.unwrap_or_default(), v.episode.unwrap_or_default())
                    }
                };
                let card = Card {
                    id: &item.id,
                    name: &item.name,
                    url: item.poster.as_deref(),
                    note: item.year.as_deref(),
                    caption: true,
                    progress: None,
                };
                let mut play = false;
                let hit = cards::poster(ui, art, card, width, |ui, picture| {
                    let at = picture.min + vec2(6., 6.);
                    cards::chip(ui.painter(), at, &label, icons::CHECK_CIRCLE, parts::ADDED);
                    let (fill, ink) = (palette::accent(), palette::on_accent());
                    play = parts::wide(ui, parts::foot(picture), icons::PLAY_ARROW, "Play", fill, ink, false);
                });
                if play && let Some(video) = episodes.first().or(videos.first()) {
                    wanted = Some(Open::Play(item.clone(), videos.clone(), video.clone()));
                } else if hit.clicked() {
                    wanted = Some(Open::Title(item.clone()));
                }
            });
        });
        ui.allocate_rect(used.response.rect, Sense::hover());
        ui.add_space(24.);
        if wanted.is_some() {
            self.wanted = wanted;
        }
    }

    fn group_mine(&self, arrived: &Arrived) -> bool {
        self.groups.iter().any(|g| g.first().title_id == arrived.asked && g.mine())
    }

    /// The next episode of each requested show, soonest first.
    fn coming_soon(&mut self, ui: &mut Ui, config: &AppConfig, art: &mut Art, gutter: f32) {
        let list = match &self.upcoming.result {
            None => return cards::waiting(ui),
            Some(Ok(list)) if list.iter().any(|e| e.at > Utc::now()) => list,
            Some(result) => {
                let text = match result {
                    Ok(_) => "No new episodes announced for the shows people asked for.",
                    Err(_) => "The catalogs can't be reached.",
                };
                let icon = if result.is_ok() { icons::EVENT } else { icons::CLOUD_OFF };
                if cards::message(ui, icon, text, true) {
                    self.refresh();
                }
                return;
            }
        };
        let mut wanted: Option<MediaRequest> = None;
        let today = Local::now().date_naive();
        ui.add_space(8.);
        for next in list.iter().filter(|e| e.at > Utc::now()) {
            let show = &next.show;
            let poster = next.poster.as_deref().or(show.poster.as_deref());
            let hit = row(ui, art, gutter, 64., &show.name, &show.title_id, poster);
            let r = hit.rect;
            if ui.is_rect_visible(r) {
                let p = ui.painter();
                let day = next.at.with_timezone(&Local).date_naive();
                let right = r.right() - gutter - 8.;
                let when = p.text(
                    pos2(right, r.top() + 24.),
                    Align2::RIGHT_CENTER,
                    airs(day, today),
                    fonts::body(14.),
                    Color32::WHITE,
                );
                p.text(
                    pos2(right, r.top() + 43.),
                    Align2::RIGHT_CENTER,
                    day.format("%b %-d").to_string(),
                    fonts::body(12.),
                    palette::MUTED,
                );
                let left = r.left() + gutter + 56.;
                let mut text = format!("S{} E{}", next.season, next.episode);
                if !next.title.trim().is_empty() {
                    text.push_str(&format!(" · {}", next.title.trim()));
                }
                for (y, text, size, ink) in [(25., &show.name, 16., Color32::WHITE), (45., &text, 12., palette::MUTED)]
                {
                    let galley = cards::lines(p, text, fonts::body(size), ink, when.left() - 24. - left, 1, 0.);
                    p.galley(pos2(left, r.top() + y - galley.size().y / 2.), galley, ink);
                }
            }
            if hit.clicked() {
                wanted = Some(show.clone());
            }
        }
        ui.add_space(24.);
        if let Some(show) = wanted {
            self.open_title(config, &show);
        }
    }
}

/// What to look for in the library: titles marked as added in the last month,
/// the user's own first and then the newest, with the added episodes. At most
/// 24, so a long list doesn't send dozens of lookups.
fn candidates(groups: &[Group], now: i64) -> Vec<catalog::Wanted> {
    let mut recent: Vec<_> = groups.iter().filter(|g| g.added_at().is_some_and(|at| at >= now - 30 * 86400)).collect();
    recent.sort_by_key(|g| (!g.mine(), std::cmp::Reverse(g.added_at())));
    recent.truncate(24);
    let added = |r: &&MediaRequest| r.status == request_status::ADDED;
    recent
        .into_iter()
        .map(|g| catalog::Wanted {
            request: g.first().clone(),
            episodes: g.episodes().then(|| {
                g.rows.iter().filter(added).filter_map(|r| Some((r.season?.into(), r.episode?.into()))).collect()
            }),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::board::{grouped, sample};
    use super::*;

    #[test]
    fn only_recent_additions_are_looked_up_mine_first() {
        let now = 1_800_000_000;
        let row = |id: &str, mine: bool, at: i64, status: &str| {
            let mut row = sample().remove(0);
            (row.id, row.title_id, row.mine, row.updated_at) = (id.into(), id.into(), mine, at);
            row.status = status.into();
            row
        };
        let mut rows = vec![
            row("old", true, now - 31 * 86400, "added"),
            row("waiting", true, now, "pending"),
            row("theirs", false, now, "added"),
            row("mine", true, now - 86400, "added"),
        ];
        let mut episode = row("show", false, now - 5, "added");
        (episode.kind, episode.season, episode.episode) = ("series".into(), Some(2), Some(3));
        rows.push(episode.clone());
        (episode.id, episode.episode, episode.status) = ("next".into(), Some(4), "pending".into());
        rows.push(episode);
        let found = candidates(&grouped(&rows), now);
        assert_eq!(found.iter().map(|w| w.request.title_id.as_str()).collect::<Vec<_>>(), ["mine", "theirs", "show"]);
        assert_eq!(found[0].episodes, None);
        assert_eq!(found[2].episodes, Some(vec![(2, 3)]));
    }
}
