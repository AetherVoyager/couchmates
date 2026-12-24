//! The home page: a few featured titles over their artwork, one at a time,
//! then the shelves. After the Flutter app's home_screen.dart.
use super::{Desktop, Page, bar::BAR};
use couchmates_desktop::{
    art::{Art, Kind, Look, page_tint},
    buttons,
    cards::{self, Card, fade},
    catalog::{Item, Lookup, Row, Video},
    fonts, icons, motion, palette,
    work::Job,
};
use eframe::egui::{
    Align2, Color32, CursorIcon, Id, Rect, Role, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};

/// How many titles are featured, and how many seconds each stays.
const COUNT: usize = 6;
const DWELL: f32 = 9.;

/// A featured title and what is known about it.
struct Board {
    item: Item,
    /// What Details would find: whether it can be played or only requested.
    lookup: Job<Result<Lookup, String>>,
    asked: bool,
    found: Option<Lookup>,
}

/// The titles at the top of home.
#[derive(Default)]
pub struct Featured {
    boards: Vec<Board>,
    index: usize,
    before: Option<usize>,
    /// When the current title was shown, by egui's clock.
    since: f64,
    /// Seconds it has been on screen without the pointer over it.
    clock: f32,
    paused: bool,
    /// A title waiting for its artwork, and since when.
    pending: Option<(usize, f64)>,
    /// The page colour from its artwork.
    pub tint: Option<Color32>,
}

/// What was chosen on the page.
enum Act {
    Open(Item),
    Play(Item, Vec<Video>),
    Party,
    SeeAll(String),
}

impl Featured {
    /// A few titles with artwork, in a new order each time the rows load.
    pub fn pick<'a>(items: impl Iterator<Item = &'a Item>) -> Self {
        let seed = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().subsec_nanos();
        let mut seen = std::collections::HashSet::new();
        let mut art: Vec<_> = items.filter(|i| i.background.is_some() && seen.insert(&i.id)).collect();
        art.sort_by_cached_key(|i| {
            i.id.bytes().fold(seed | 1, |a, b| (a ^ u32::from(b)).wrapping_mul(0x0100_0193).rotate_left(9))
        });
        let board = |item: &&Item| Board { item: (*item).clone(), lookup: Job::default(), asked: false, found: None };
        Self { boards: art.iter().take(COUNT).map(board).collect(), ..Default::default() }
    }

    /// Look the title up once, and move on when it is time.
    fn tick(&mut self, ui: &Ui, art: &mut Art, over: bool) {
        let ctx = ui.ctx();
        let (now, dt) = ctx.input(|i| (i.time, i.stable_dt.min(0.1)));
        let count = self.boards.len();
        let board = &mut self.boards[self.index];
        if !std::mem::replace(&mut board.asked, true) {
            let item = board.item.clone();
            board.lookup = Job::new(ctx, async move { item.look_up().await });
        }
        if let Some(Ok(found)) = board.lookup.take() {
            board.found = Some(found);
        }
        if let Some(tint) = art.get(ctx, board.item.background.as_deref(), Kind::Hero).and_then(|p| p.tint) {
            self.tint = Some(page_tint(tint));
        }
        if count < 2 {
            return;
        }
        // The next picture is ready before its turn.
        let next = &self.boards[(self.index + 1) % count].item;
        art.get(ctx, next.background.as_deref(), Kind::Hero);
        art.get(ctx, next.logo.as_deref(), Kind::Logo);
        if let Some((target, since)) = self.pending {
            let url = self.boards[target].item.background.as_deref();
            let ready = art.get(ctx, url, Kind::Hero).is_some() || art.missing(ctx, url, Kind::Hero);
            if ready || now - since > 2. {
                self.before = Some(self.index);
                (self.index, self.since, self.clock, self.pending) = (target, now, 0., None);
            }
            ctx.request_repaint_after_secs(0.05);
        } else if !self.paused && !over {
            self.clock += dt;
            if self.clock >= DWELL {
                self.pending = Some(((self.index + 1) % count, now));
            }
            // Often enough for the ring to turn smoothly.
            ctx.request_repaint_after_secs(0.05);
        }
    }

    fn strip(&mut self, ui: &mut Ui, art: &mut Art, r: Rect, compact: bool) {
        let tall: f32 = if compact { 40. } else { 58. };
        let ctx = ui.ctx().clone();
        let id = Id::unique("featured");
        let widths: Vec<f32> = (0..self.boards.len())
            .map(|i| {
                let goal = if compact {
                    31.
                } else if i == self.index {
                    94.
                } else {
                    39.
                };
                ctx.animate_value_with_time(id.with(("width", i)), goal, 0.32)
            })
            .collect();
        let size = vec2(58. + widths.iter().map(|w| w + 4.).sum::<f32>(), tall.max(48.) + 10.);
        let corner = pos2(r.right() - palette::gutter(r.width()), r.bottom() - if compact { 12. } else { 40. });
        let frame = Rect::from_min_max(corner - size, corner);
        let p = ui.painter().clone();
        p.rect(
            frame,
            18,
            Color32::from_black_alpha(97),
            Stroke::new(1., Color32::from_white_alpha(61)),
            StrokeKind::Inside,
        );
        let ring = Rect::from_center_size(pos2(frame.left() + 29., frame.center().y), vec2(40., 40.));
        let tip = if self.paused { "Resume slideshow" } else { "Pause slideshow" };
        let hit = ui.interact(ring, id.with("pause"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, tip));
        let c = ring.center();
        if hit.hovered() || hit.has_focus() {
            p.circle_filled(c, 20., Color32::from_white_alpha(20));
        }
        p.circle_stroke(c, 13., Stroke::new(2., Color32::from_white_alpha(61)));
        let turn = (self.clock / DWELL).min(1.);
        let arc = (0..=(48. * turn) as usize)
            .map(|i| c + Vec2::angled(i as f32 / 48. * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2) * 13.)
            .collect();
        p.add(Shape::line(arc, Stroke::new(2., Color32::WHITE)));
        icons::paint(&p, c, 17., if self.paused { icons::PLAY_ARROW } else { icons::PAUSE }, Color32::WHITE);
        if hit.on_hover_text(tip).clicked() {
            self.paused = !self.paused;
        }
        let mut x = frame.left() + 53.;
        for (i, width) in widths.into_iter().enumerate() {
            let on = i == self.index;
            let item = &self.boards[i].item;
            let spot = Rect::from_center_size(pos2(x + 2. + width / 2., frame.center().y), vec2(width, tall));
            x += width + 4.;
            let hit = ui.interact(spot, id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            hit.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &item.name));
            let url = if on && !compact { &item.background } else { &item.poster };
            let look = Look::new(if on && !compact { Kind::Wide } else { Kind::Poster }).radius(10);
            if !art.cover(ui, spot, url.as_deref().or(item.background.as_deref()), look) {
                p.rect_filled(spot, 10, palette::CARD);
                p.text(spot.center(), Align2::CENTER_CENTER, i + 1, fonts::body(14.), Color32::WHITE);
            }
            if on {
                p.rect_stroke(spot, 10, Stroke::new(2., Color32::WHITE), StrokeKind::Inside);
            } else {
                let shade = if hit.hovered() || hit.has_focus() { 30 } else { 84 };
                p.rect_filled(spot, 10, Color32::from_black_alpha(shade));
            }
            if hit.on_hover_text(&item.name).clicked() && !on {
                self.pending = Some((i, ctx.input(|i| i.time)));
            }
        }
    }
}

/// Small facts in a row: the rating in a chip, then plain words.
fn facts(ui: &mut Ui, item: &Item, owned: Option<bool>) {
    let accent = palette::accent();
    let ink = Color32::WHITE.gamma_multiply(0.92);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(16., 8.);
        if let Some(rating) = item.rating {
            let words = ui.painter().layout_no_wrap(format!("{rating:.1}"), fonts::semibold(14.), Color32::WHITE);
            let (r, _) = ui.allocate_exact_size(vec2(words.size().x + 36., 26.), Sense::hover());
            let edge = Stroke::new(1., accent.gamma_multiply(0.55));
            ui.painter().rect(r, 6, accent.gamma_multiply(0.22), edge, StrokeKind::Inside);
            icons::paint(ui.painter(), r.left_center() + vec2(16., 0.), 16., icons::STAR, accent);
            ui.painter().galley(pos2(r.left() + 28., r.center().y - words.size().y / 2.), words, ink);
        }
        let genres = item.genres.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
        let year = item.release.as_ref().or(item.year.as_ref());
        for (text, ink) in [
            (year.map(String::as_str), ink),
            (item.runtime.as_deref(), ink),
            (Some(genres.as_str()).filter(|g| !g.is_empty()), palette::MUTED),
        ] {
            let Some(text) = text else { continue };
            let words = ui.painter().layout_no_wrap(text.to_owned(), fonts::semibold(14.), ink);
            let (r, _) = ui.allocate_exact_size(vec2(words.size().x, 26.), Sense::hover());
            ui.painter().galley(pos2(r.left(), r.center().y - words.size().y / 2.), words, ink);
        }
        if let Some(owned) = owned {
            cards::library_fact(ui, owned);
        }
    });
}

impl Desktop {
    pub fn home(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let ctx = ui.ctx().clone();
        let narrow = ui.available_width() < super::bar::NARROW;
        if self.rows.is_empty() {
            ui.add_space(self.top);
            if self.browsing.busy() {
                cards::waiting(ui);
            } else if let Some(error) = self.browse_error.clone() {
                if cards::message(ui, icons::CLOUD_OFF, &error, true) {
                    self.refresh(&ctx);
                }
            } else if cards::message(
                ui,
                icons::MOVIE,
                "Nothing to show yet. If your admin has added movies or shows, they may not be shared with your \
                 account: ask them to run “Check catalog” on your user in the Hub.",
                true,
            ) {
                self.refresh(&ctx);
            }
            return;
        }
        let mut act = None;
        if self.preferences.backdrops && !self.featured.boards.is_empty() {
            if narrow {
                ui.add_space(self.top);
            }
            act = self.hero(ui);
        } else {
            ui.add_space(28. + self.top);
        }

        let poster = f32::from(self.preferences.poster_width);
        let art = &mut self.art;
        let known: Vec<_> = self.history.continuing().collect();
        if !known.is_empty() {
            let width = poster * 1.9;
            cards::shelf(ui, "Continue watching", false, known.len(), cards::landscape_height(width), |ui, i| {
                let entry = &known[i];
                let item = entry.item;
                let note = (!entry.label.is_empty() && entry.label != item.name).then_some(entry.label);
                let url = item.background.as_deref().or(item.poster.as_deref());
                let progress = Some(entry.fraction);
                let card = Card { id: &item.id, name: &item.name, url, note, progress, ..Default::default() };
                if cards::landscape(ui, art, card, width).clicked() {
                    act = Some(Act::Open(item.clone()));
                }
            });
        }
        // The library's newest titles stand out with their wide artwork.
        let wide = |ui: &mut Ui, art: &mut Art, shelf: &Row| {
            let width = poster * 1.9;
            let mut open = None;
            let all =
                cards::shelf(ui, &shelf.title, true, shelf.items.len(), cards::landscape_height(width), |ui, i| {
                    let item = &shelf.items[i];
                    let url = item.background.as_deref().or(item.poster.as_deref());
                    let note = item.release.as_deref().or(item.year.as_deref());
                    let card = Card { id: &item.id, name: &item.name, url, note, ..Default::default() };
                    if cards::landscape(ui, art, card, width).clicked() {
                        open = Some(Act::Open(item.clone()));
                    }
                });
            open.or_else(|| all.then(|| Act::SeeAll(shelf.title.clone())))
        };
        let owned = &mut self.owned;
        let mut row = |ui: &mut Ui, art: &mut Art, title: &str, items: &[Item], more: bool| {
            let mut open = None;
            let mixed = items.iter().any(|i| !i.in_library);
            let all = cards::shelf(ui, title, more, items.len(), poster * 1.5, |ui, i| {
                let item = &items[i];
                let card = Card { id: &item.id, name: &item.name, url: item.poster.as_deref(), ..Default::default() };
                let mark = |ui: &mut Ui, r| {
                    if mixed && let Some(owned) = owned.get(ui.ctx(), item) {
                        cards::library_mark(ui, r, owned);
                    }
                };
                if cards::poster(ui, art, card, poster, mark).clicked() {
                    open = Some(Act::Open(item.clone()));
                }
            });
            open.or_else(|| all.then(|| Act::SeeAll(title.to_owned())))
        };
        if !self.saved.is_empty() {
            act = row(ui, art, "My list", &self.saved, false).or(act);
        }
        for shelf in &self.rows {
            act = if shelf.newest { wide(ui, art, shelf) } else { row(ui, art, &shelf.title, &shelf.items, true) }
                .or(act);
        }
        ui.add_space(48.);
        match act {
            Some(Act::Open(item)) => self.open(&ctx, item),
            Some(Act::Play(item, videos)) => match self.up_next(&item, &videos).or(videos.first()).cloned() {
                Some(video) => self.play_video(&ctx, item, video, videos, None),
                None => self.open(&ctx, item),
            },
            Some(Act::Party) => self.party_panel = true,
            Some(Act::SeeAll(title)) => self.go(&ctx, Page::Library(title)),
            None => {}
        }
    }

    fn hero(&mut self, ui: &mut Ui) -> Option<Act> {
        let ctx = ui.ctx().clone();
        let window = ctx.content_rect().size();
        let width = ui.available_width();
        let compact = width < 960.;
        let height = (window.y * 0.65).clamp(if compact { 490. } else { 460. }, 720.);
        let (r, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        if !ui.is_rect_visible(r) {
            return None;
        }
        let over = ui.rect_contains_pointer(r) && r.top() > -height / 2.;
        self.featured.tick(ui, &mut self.art, over);
        let featured = &mut self.featured;
        let shown = (ctx.input(|i| i.time) - featured.since) as f32;
        if shown < 1.4 {
            ctx.request_repaint();
        }

        let page = self.shade;
        ui.painter().rect_filled(r, 0, page);
        // The picture before stays underneath while the new one appears.
        let fading = motion::settle(shown / 0.52);
        if let Some(before) = featured.before.filter(|_| fading < 1.) {
            let url = featured.boards[before].item.background.as_deref();
            self.art.cover(ui, r, url, Look::new(Kind::Hero));
        }
        let board = &featured.boards[featured.index];
        let zoom = 1. + 0.045 * (1. - motion::settle(shown / 1.35));
        let look = Look::new(Kind::Hero).align(1., 0.5).zoom(zoom).opacity(fading);
        if !self.art.cover(ui, r, board.item.background.as_deref(), look) {
            cards::horizon(ui.painter(), r, &board.item.id);
        }
        // The artwork melts into the page: the page colour from the left
        // behind the text and at the foot, and a dark band behind the bar.
        let wash = |a: f32| page.gamma_multiply(a);
        fade(ui.painter(), r, true, &[(0., wash(0.96)), (0.32, wash(0.6)), (0.7, wash(0.))]);
        fade(
            ui.painter(),
            r.with_max_y(r.top() + height * 0.22),
            false,
            &[(0., Color32::from_black_alpha(140)), (1., Color32::TRANSPARENT)],
        );
        fade(ui.painter(), r.with_min_y(r.top() + height * 0.55), false, &[(0., wash(0.)), (1., page)]);

        let gutter = palette::gutter(width);
        let left = r.left() + gutter;
        let bottom = r.bottom() - if compact { 82. } else { 44. };
        let room = if compact { (width - gutter * 2.).min(560.) } else { (width * 0.49).min(575.) };
        let settled = motion::settle(shown / 0.56);
        let place = Rect::from_min_max(pos2(left, r.top() + BAR), pos2(left + room, bottom))
            .translate(vec2(0., 16. * (1. - settled)));
        let mut act = None;
        let item = board.found.as_ref().map_or(&board.item, |f| &f.item).clone();
        let art = &mut self.art;
        let id = Id::unique(("hero", &board.item.id));
        cards::rest_on(ui, id, place, settled, |ui| {
            let most = vec2(395., if window.y < 800. { 100. } else { 134. });
            let size = if width >= 1100. { 45. } else { 36. };
            cards::lettering(ui, art, item.logo.as_deref(), &item.name, most, size);
            if item.rating.is_some() || !item.genres.is_empty() || item.release.is_some() || item.year.is_some() {
                ui.add_space(16.);
                facts(ui, &item, board.found.as_ref().map(|f| f.item.in_library));
            }
            if !item.description.is_empty() {
                ui.add_space(12.);
                let rows = if width < 720. || window.y < 760. { 2 } else { 3 };
                let ink = Color32::WHITE.gamma_multiply(0.86);
                cards::paragraph(ui, &item.description, fonts::body(16.), ink, rows, 1.45);
            }
            ui.add_space(24.);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(12., 12.);
                // Until it is known whether it can be played, there is no Play.
                // When that failed, Play says what is wrong with a title from
                // the library's own catalogs.
                let failed = board.asked && !board.lookup.busy() && board.found.is_none();
                if board.found.as_ref().is_some_and(|f| f.item.in_library) || failed && board.item.in_library {
                    if buttons::play(ui, icons::PLAY_ARROW, "Play").clicked() {
                        let videos = board.found.as_ref().map(|f| f.videos.clone()).unwrap_or_default();
                        act = Some(Act::Play(item.clone(), videos));
                    }
                } else if let Some(found) = &board.found {
                    let hub = &self.session.as_ref().unwrap().0;
                    self.requests.hero_button(ui, hub, &item, &found.videos);
                }
                if buttons::glass(ui, icons::INFO_OUTLINE, "Details").clicked() {
                    act = Some(Act::Open(item.clone()));
                }
                if !compact && buttons::glass(ui, icons::GROUPS, "Watch together").clicked() {
                    act = Some(Act::Party);
                }
            });
        });
        if self.featured.boards.len() > 1 {
            self.featured.strip(ui, &mut self.art, r, compact);
        }
        act
    }
}
