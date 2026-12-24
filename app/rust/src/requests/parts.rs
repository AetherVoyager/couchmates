//! The request buttons and labels other pages place on titles, as in the
//! Flutter app's details_requests.dart and search_screen.dart.
use super::{Group, Open, Requests, can_ask, episode_key, title_key};
use crate::{
    buttons, cards,
    catalog::{self, Item, Video},
    fonts,
    hub::Hub,
    icons, palette,
};
use couchmates_core::api::{MediaRequest, request_status};
use eframe::egui::{
    Align, Color32, CursorIcon, Label, Layout, Rect, RichText, Role, Sense, Spinner, Ui, WidgetInfo, pos2, vec2,
};

/// How each status reads: its word, icon and colour.
pub fn look(status: &str) -> (&'static str, char, Color32) {
    match status {
        request_status::APPROVED => ("Approved", icons::THUMB_UP_OUTLINE, Color32::from_rgb(0xF5, 0xA5, 0x24)),
        request_status::ADDED => ("Added", icons::CHECK_CIRCLE, ADDED),
        request_status::DECLINED => ("Declined", icons::BLOCK, Color32::from_rgb(0xF0, 0x6A, 0x6A)),
        _ => ("Requested", icons::SCHEDULE, palette::MUTED),
    }
}
pub(super) const ADDED: Color32 = Color32::from_rgb(0x3E, 0xCF, 0x8E);

/// The status that matters most for a title, with how many episodes.
pub(super) fn group_label(group: &Group) -> (String, char, Color32) {
    let (word, icon, color) = look(group.status());
    let n = group.rows.len();
    (if group.episodes() && n > 1 { format!("{word} · {n}") } else { word.into() }, icon, color)
}

/// A status label in a row of widgets.
fn status(ui: &mut Ui, request: &MediaRequest) {
    let (word, icon, color) = look(&request.status);
    let width = cards::chip_width(ui.painter(), word);
    let (r, hit) = ui.allocate_exact_size(vec2(width, 22.), Sense::hover());
    hit.widget_info(|| WidgetInfo::labeled(Role::Label, true, word));
    cards::chip(ui.painter(), r.min, word, icon, color);
}

/// Text that moves to the next line as a whole when a row has no room left.
fn words(ui: &mut Ui, text: impl Into<String>, size: f32, color: Color32) {
    let width = ui.max_rect().width();
    let text = cards::lines(ui.painter(), &text.into(), fonts::body(size), color, width, 0, 0.);
    if ui.layout().main_wrap() && ui.available_size_before_wrap().x < text.size().x {
        ui.end_row();
        ui.set_row_height(text.size().y);
    }
    ui.add(Label::new(text));
}

/// A button as wide as `r`, such as over the bottom of a poster. A spinner
/// takes the icon's place while it works.
pub(super) fn wide(ui: &mut Ui, r: Rect, icon: char, text: &str, fill: Color32, ink: Color32, busy: bool) -> bool {
    let hit = ui.interact(r, ui.scope_id().with(("wide", text)), if busy { Sense::hover() } else { Sense::click() });
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, !busy, text));
    let p = ui.painter();
    p.rect_filled(r, palette::RADIUS, fill);
    if hit.hovered() || hit.has_focus() {
        p.rect_filled(r, palette::RADIUS, ink.gamma_multiply(0.1));
    }
    let galley = p.layout_no_wrap(text.to_owned(), fonts::semibold(14.), ink);
    let left = r.center().x - (galley.size().x + 26.) / 2.;
    p.galley(pos2(left + 26., r.center().y - galley.size().y / 2.), galley, ink);
    let spot = pos2(left + 9., r.center().y);
    if busy {
        Spinner::new().color(ink).paint_at(ui, Rect::from_center_size(spot, vec2(14., 14.)));
        return false;
    }
    icons::paint(p, spot, 18., icon, ink);
    hit.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Where a poster's button goes.
pub(super) fn foot(picture: Rect) -> Rect {
    Rect::from_min_max(pos2(picture.left() + 6., picture.bottom() - 38.), picture.max - vec2(6., 6.))
}

/// "Request" and its variants: the text button, with a spinner while it works.
fn quiet(ui: &mut Ui, icon: char, text: &str, ink: Color32, busy: bool) -> bool {
    let hit = buttons::text(ui, Some(icon), text, ink);
    if busy {
        let spot = Rect::from_center_size(pos2(hit.rect.left() + 21., hit.rect.center().y), vec2(20., 20.));
        ui.painter().rect_filled(spot, 0, palette::background());
        Spinner::new().color(palette::accent()).paint_at(ui, spot.shrink(3.));
    }
    !busy && hit.clicked()
}

impl Requests {
    /// The label a title's poster carries in search results, if anyone asked
    /// for it: word, icon and colour for `cards::chip`.
    pub fn badge(&self, item: &Item) -> Option<(String, char, Color32)> {
        if item.in_library {
            return self.group(item).map(group_label);
        }
        self.of(item).map(|r| {
            let (word, icon, color) = look(&r.status);
            (word.into(), icon, color)
        })
    }

    /// Request over the bottom of a search result's poster. Nothing when it
    /// was asked for already, or for a movie the library has.
    pub fn ask_button(&mut self, ui: &mut Ui, hub: &Hub, item: &Item, picture: Rect) {
        let fill = Color32::from_black_alpha(222);
        if item.in_library {
            if item.kind == "series"
                && self.group(item).is_none()
                && wide(ui, foot(picture), icons::PLAYLIST_ADD, "Request", fill, Color32::WHITE, false)
            {
                // Its episodes are asked for on its page.
                self.wanted = Some(Open::Title(item.clone()));
            }
        } else if self.of(item).is_none() {
            let busy = self.busy(&title_key(&item.kind, &item.id));
            if wide(ui, foot(picture), icons::ADD, "Request", fill, Color32::WHITE, busy) {
                self.ask(ui.ctx(), hub, item, None);
            }
        }
    }

    /// The white button that asks for a movie, or for every episode of a show
    /// that is out and not asked for yet. `short` words suit the home page.
    /// False when the title has a request that this button can't add to.
    fn main_button(&mut self, ui: &mut Ui, hub: &Hub, item: &Item, videos: &[Video], short: bool) -> bool {
        let key = title_key(&item.kind, &item.id);
        let busy = self.busy(&key);
        let out = videos.iter().filter(|v| catalog::requestable(v)).count();
        if item.kind == "series" && out > 0 {
            let left = self.askable(item, videos);
            let (icon, text) = match left.len() {
                0 if short => (icons::CHECK, "Requested".to_owned()),
                0 => (icons::PLAYLIST_ADD, "Every episode is requested".to_owned()),
                n if n < out => (icons::PLAYLIST_ADD, format!("Request the other {n} episodes")),
                _ if short => (icons::PLAYLIST_ADD, "Request".to_owned()),
                n => (icons::PLAYLIST_ADD, format!("Request all {n} episodes")),
            };
            if ui.add_enabled_ui(!busy && !left.is_empty(), |ui| buttons::play(ui, icon, &text)).inner.clicked() {
                self.ask_for_episodes(ui.ctx(), hub, item, key, &left);
            }
            return true;
        }
        let request = self.of(item);
        if request.is_some_and(|r| r.mine || r.status == request_status::ADDED) {
            return false;
        }
        let text = if request.is_some() { "I want it too" } else { "Request" };
        if ui.add_enabled_ui(!busy, |ui| buttons::play(ui, icons::ADD, text)).inner.clicked() {
            self.ask(ui.ctx(), hub, item, None);
        }
        true
    }

    /// The one button for a title that isn't in the library over the home
    /// page's banner: request it, withdraw, or its status.
    pub fn hero_button(&mut self, ui: &mut Ui, hub: &Hub, item: &Item, videos: &[Video]) {
        if self.main_button(ui, hub, item, videos, true) {
            return;
        }
        let Some(request) = self.of(item).cloned() else { return };
        if request.mine && super::open(&request) {
            let key = title_key(&item.kind, &item.id);
            let busy = self.busy(&key);
            let hit = ui.add_enabled_ui(!busy, |ui| buttons::play(ui, icons::CLOSE, "Withdraw request")).inner;
            if hit.clicked() {
                self.withdraw(ui.ctx(), hub, key, vec![request.id.clone()], None);
            }
        }
        status(ui, &request);
    }

    /// The actions on the page of a title that isn't in the library. `videos`
    /// are the show's known episodes.
    pub fn title_actions(&mut self, ui: &mut Ui, hub: &Hub, item: &Item, videos: &[Video]) {
        // Rows as high as the button, so the words beside it are centred.
        ui.spacing_mut().interact_size.y = 42.;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(16., 10.);
            const NOTE: &str = "Not in the library yet. A request goes to the admin.";
            let out: Vec<_> = videos.iter().filter(|v| catalog::requestable(v)).cloned().collect();
            let asked_here = self.main_button(ui, hub, item, videos, false);
            if item.kind == "series" && !out.is_empty() {
                let asked = out.len() - self.askable(item, &out).len();
                if asked > 0 {
                    words(ui, format!("{asked} of {} requested", out.len()), 14., palette::MUTED);
                }
                words(ui, NOTE, 14., palette::MUTED);
                words(ui, "Or pick episodes below.", 14., palette::FAINT);
                return;
            }
            if let Some(request) = self.of(item).cloned() {
                if !asked_here && super::open(&request) {
                    let key = title_key(&item.kind, &item.id);
                    let busy = self.busy(&key);
                    let hit = ui.add_enabled_ui(!busy, |ui| buttons::outlined(ui, None, "Withdraw my request")).inner;
                    if hit.clicked() {
                        self.withdraw(ui.ctx(), hub, key, vec![request.id.clone()], None);
                    }
                }
                status(ui, &request);
                if let Some(note) = &request.note {
                    words(ui, format!("Admin: {note}"), 14., Color32::WHITE);
                }
            }
            words(ui, NOTE, 14., palette::MUTED);
        });
    }

    /// Asks for a season's episodes that are out and not asked for yet.
    pub fn season_button(&mut self, ui: &mut Ui, hub: &Hub, item: &Item, episodes: &[Video]) {
        let left = self.askable(item, episodes);
        let Some(season) = left.first().and_then(|v| v.season) else { return };
        let key = format!("{}/season {season}", title_key(&item.kind, &item.id));
        let busy = self.busy(&key);
        let text =
            if left.len() == 1 { "Request 1 episode".into() } else { format!("Request {} episodes", left.len()) };
        let button = |ui: &mut Ui| buttons::text(ui, Some(icons::PLAYLIST_ADD), &text, palette::MUTED);
        if ui.add_enabled_ui(!busy, button).inner.clicked() {
            self.ask_for_episodes(ui.ctx(), hub, item, key, &left);
        }
    }

    /// One episode's request: its status, or a button to ask for it, join, or
    /// ask again after a decline.
    pub fn episode_button(&mut self, ui: &mut Ui, hub: &Hub, item: &Item, video: &Video) {
        if !catalog::requestable(video) {
            words(ui, "Not out yet", 12., palette::FAINT);
            return;
        }
        let request = self.of_episode(item, video).cloned();
        let ask = can_ask(request.as_ref());
        let text = match &request {
            None => "Request",
            Some(r) if r.status == request_status::DECLINED => "Ask again",
            Some(_) => "Me too",
        };
        let busy = self.busy(&episode_key(item, video));
        // In a row that fills from the right, the button still ends it.
        let from_right = ui.layout().prefer_right_to_left();
        let draw = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            let mut clicked = ask && from_right && quiet(ui, icons::ADD, text, palette::accent(), busy);
            if let Some(request) = &request {
                status(ui, request);
            }
            clicked |= ask && !from_right && quiet(ui, icons::ADD, text, palette::accent(), busy);
            clicked
        };
        let clicked = if from_right {
            draw(ui)
        } else {
            ui.spacing_mut().interact_size.y = if ask { 32. } else { 22. };
            ui.horizontal(draw).inner
        };
        if clicked {
            self.ask(ui.ctx(), hub, item, Some(video));
        }
    }

    /// For a show in the library: the episodes that are out but not there, to
    /// ask for one by one or all at once.
    pub fn missing(&mut self, ui: &mut Ui, hub: &Hub, item: &Item, missing: &[Video]) {
        if missing.is_empty() {
            return;
        }
        let left = self.askable(item, missing);
        ui.spacing_mut().item_spacing.y = 0.;
        ui.spacing_mut().interact_size.y = 32.;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(16., 8.);
            let title = if missing.len() == 1 {
                "1 episode missing".into()
            } else {
                format!("{} episodes missing", missing.len())
            };
            ui.label(RichText::new(title).font(fonts::heading(24.)).color(Color32::WHITE));
            let key = format!("{}/missing", title_key(&item.kind, &item.id));
            let busy = self.busy(&key);
            let text = match left.len() {
                0 => "All requested".to_owned(),
                n if n == missing.len() => "Request all missing".to_owned(),
                n => format!("Request the other {n}"),
            };
            let button = |ui: &mut Ui| buttons::tonal(ui, Some(icons::PLAYLIST_ADD), &text);
            if ui.add_enabled_ui(!busy && !left.is_empty(), button).inner.clicked() {
                self.ask_for_episodes(ui.ctx(), hub, item, key, &left);
            }
        });
        ui.add_space(4.);
        words(ui, "Out already, but not in the library.", 14., palette::MUTED);
        ui.add_space(8.);
        const FEW: usize = 6;
        let open = ui.scope_id().with(("missing", &item.id));
        let all = missing.len() <= FEW || ui.data(|d| d.get_temp(open).unwrap_or(false));
        for video in &missing[..if all { missing.len() } else { FEW }] {
            let height = if can_ask(self.of_episode(item, video)) { 45. } else { 35. };
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            if !ui.is_rect_visible(r) {
                continue;
            }
            ui.painter().hline(r.x_range(), r.bottom() - 0.5, (1., Color32::from_rgb(0x2A, 0x2A, 0x2A)));
            let place = eframe::egui::UiBuilder::new()
                .id_salt(&video.id)
                .max_rect(r)
                .layout(Layout::right_to_left(Align::Center));
            let mut side = ui.new_child(place);
            self.episode_button(&mut side, hub, item, video);
            let end = side.min_rect().left();
            let p = ui.painter();
            let number = format!("S{} E{}", video.season.unwrap_or_default(), video.episode.unwrap_or_default());
            let number = p.layout_no_wrap(number, fonts::semibold(14.), Color32::WHITE);
            p.galley(pos2(r.left(), r.center().y - number.size().y / 2.), number, Color32::WHITE);
            let width = end - r.left() - 84. - 12.;
            let name = cards::lines(p, &video.name, fonts::body(14.), palette::MUTED, width, 1, 0.);
            p.galley(pos2(r.left() + 84., r.center().y - name.size().y / 2.), name, palette::MUTED);
        }
        if !all && buttons::text(ui, None, &format!("Show all {}", missing.len()), palette::accent()).clicked() {
            ui.data_mut(|d| d.insert_temp(open, true));
        }
    }
}
