//! A movie's or show's page: its artwork, facts and actions, the version,
//! audio and subtitles Play will use, then episodes, people and trailers.
//! After the Flutter app's details_screen.dart and its parts.
use super::{Choice, Desktop, bar};
use couchmates_core::api::{Credits, FileTrack};
use couchmates_desktop::{
    art::{Kind, Look, page_tint},
    buttons,
    cards::{self, fade, lines, paragraph},
    catalog::{Item, Lookup, Stream, Video, youtube},
    fonts, icons, motion, palette,
    requests::release_date,
    tracks,
    work::Job,
};
use eframe::{
    egui::{
        Align2, Color32, CursorIcon, Id, OpenUrl, Popup, Rect, Response, Role, ScrollArea, Sense, Shadow, Stroke,
        StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
    },
    epaint::Mesh,
};

/// An opened title.
#[derive(Default)]
pub struct Details {
    /// The catalog's entry, shown until the full details arrive.
    asked: Option<Item>,
    lookup: Job<Result<Lookup, String>>,
    found: Option<Lookup>,
    error: Option<String>,
    tint: Option<Color32>,
    section: Option<&'static str>,
    season: Option<u64>,
    /// The whole description is open.
    expanded: bool,
    whole_cast: bool,
    media: Media,
    scroll: f32,
}

/// What Play plays: its versions, and the tracks of the chosen one.
#[derive(Default)]
struct Media {
    video: String,
    streams: Job<Result<Vec<Stream>, String>>,
    list: Vec<Stream>,
    version: usize,
    reading: Job<Option<Vec<FileTrack>>>,
    tracks: Option<Vec<FileTrack>>,
    /// Picked by hand. Otherwise the settings decide.
    audio: Option<u32>,
    subtitle: Option<u32>,
}

impl Details {
    pub fn new(ctx: &eframe::egui::Context, item: Item) -> Self {
        let mut page = Self { asked: Some(item), ..Self::default() };
        page.load(ctx);
        page
    }

    fn load(&mut self, ctx: &eframe::egui::Context) {
        let Some(item) = self.asked.clone() else { return };
        self.error = None;
        self.lookup = Job::new(ctx, async move { item.look_up().await });
    }

    pub fn tint(&self) -> Option<Color32> {
        self.tint
    }

    /// Something from outside the page changed what it shows.
    pub fn show_season(&mut self, season: Option<u64>) {
        self.season = season.or(self.season);
    }
}

/// What was chosen on the page.
enum Act {
    Play(Video, Option<Choice>),
    Save,
    /// Mark one video, a season or everything as watched or not.
    Watched(Vec<Video>, Option<u64>, bool),
    Party,
    Open(String),
    Retry,
}

const GOLD: Color32 = Color32::from_rgb(0xFF, 0xD9, 0x86);

fn white(alpha: f32) -> Color32 {
    Color32::WHITE.gamma_multiply(alpha)
}

fn day(date: &str, format: &str) -> Option<String> {
    let date = if date.len() == 10 { format!("{date}T00:00:00Z") } else { date.to_owned() };
    Some(release_date(&date)?.format(format).to_string())
}

fn upcoming(video: &Video) -> bool {
    let now = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_secs() as i64;
    video.released.as_deref().and_then(release_date).is_some_and(|d| d.timestamp() > now)
}

fn left(seconds: f64) -> String {
    let minutes = (seconds / 60.) as u64;
    if minutes >= 60 {
        format!("{} h {} min left", minutes / 60, minutes % 60)
    } else {
        format!("{} min left", minutes.max(1))
    }
}

/// Small facts in a row under the name.
fn facts(ui: &mut Ui, item: &Item, info: &Credits, seasons: usize) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(12., 8.);
        let mut fact = |text: &str, strong: bool, boxed: bool| {
            let font = if strong { fonts::bold(14.) } else { fonts::semibold(14.) };
            let ink = if strong { GOLD } else { white(0.9) };
            let words = ui.painter().layout_no_wrap(text.to_owned(), font, ink);
            let pad = if strong || boxed { 6. } else { 0. };
            let (r, hit) = ui.allocate_exact_size(vec2(words.size().x + pad * 2., 22.), Sense::hover());
            hit.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
            if strong {
                let (fill, edge) = (GOLD.gamma_multiply(0.13), GOLD.gamma_multiply(0.4));
                ui.painter().rect(r, 3, fill, Stroke::new(1., edge), StrokeKind::Inside);
            } else if boxed {
                ui.painter().rect_stroke(r, 3, Stroke::new(1., white(0.54)), StrokeKind::Inside);
            }
            ui.painter().galley(r.center() - words.size() / 2., words, ink);
        };
        if let Some(rating) = item.rating {
            fact(&format!("★ {rating:.1}"), true, false);
        }
        if let Some(release) = item.release.as_ref().or(item.year.as_ref()) {
            fact(release, false, false);
        }
        if seasons > 0 {
            fact(&if seasons == 1 { "1 season".to_owned() } else { format!("{seasons} seasons") }, false, false);
        }
        if let Some(age) = info.certification.as_deref().filter(|c| !c.is_empty()) {
            fact(age, false, true);
        }
        if let Some(runtime) = &item.runtime {
            fact(runtime, false, false);
        }
        if !item.genres.is_empty() {
            fact(&item.genres.iter().take(3).cloned().collect::<Vec<_>>().join(" · "), false, false);
        }
    });
}

/// A small labelled box with its value, and a menu when there is a choice.
fn pill(ui: &mut Ui, icon: char, label: &str, value: &str, menu: bool, tip: Option<&str>) -> Response {
    let mut format = eframe::egui::TextFormat::simple(fonts::semibold(11.), palette::FAINT);
    format.extra_letter_spacing = 1.;
    let job = eframe::egui::text::LayoutJob::single_section(label.to_uppercase(), format);
    let label_words = ui.painter().layout_job(job);
    let most = 320. - 42. - if menu { 40. } else { 10. };
    let words = lines(ui.painter(), value, fonts::semibold(14.), Color32::WHITE, most, 1, 0.);
    let inner = words.size().x.max(label_words.size().x);
    let (r, hit) = ui.allocate_exact_size(vec2(inner + 42. + if menu { 40. } else { 10. }, 54.), Sense::click());
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, menu, format!("{label}: {value}")));
    let p = ui.painter();
    let hot = menu && (hit.hovered() || hit.has_focus());
    let edge = white(if hot {
        0.7
    } else if menu {
        0.38
    } else {
        0.12
    });
    p.rect(r, 6, Color32::from_black_alpha(115), Stroke::new(1., edge), StrokeKind::Inside);
    icons::paint(p, r.left_center() + vec2(22., 0.), 20., icon, palette::MUTED);
    p.galley(pos2(r.left() + 42., r.top() + 9.), label_words, Color32::WHITE);
    p.galley(pos2(r.left() + 42., r.bottom() - 9. - words.size().y), words, Color32::WHITE);
    if menu {
        icons::paint(p, r.right_center() - vec2(20., 0.), 24., icons::ARROW_DROP_DOWN, white(0.7));
    }
    let hit = if menu { hit.on_hover_cursor(CursorIcon::PointingHand) } else { hit };
    match tip {
        Some(tip) => hit.on_hover_text(tip),
        None => hit,
    }
}

/// A choice in a pill's menu, with its details below its name.
fn option(ui: &mut Ui, name: &str, detail: &str, on: bool, width: f32) -> bool {
    let tall = if detail.is_empty() { 42. } else { 56. };
    let (r, hit) = ui.allocate_exact_size(vec2(width, tall), Sense::click());
    hit.widget_info(|| WidgetInfo::selected(Role::MenuItemRadio, true, on, name));
    let p = ui.painter();
    if hit.hovered() || hit.has_focus() {
        p.rect_filled(r, 8, white(0.09));
    }
    if on {
        icons::paint(p, r.left_center() + vec2(20., 0.), 20., icons::CHECK, palette::accent());
    }
    let title = lines(p, name, fonts::body(15.), Color32::WHITE, width - 56., 1, 0.);
    let note = lines(p, detail, fonts::body(12.5), palette::MUTED, width - 56., 1, 0.);
    let top = r.center().y - (title.size().y + if detail.is_empty() { 0. } else { note.size().y }) / 2.;
    let below = top + title.size().y;
    p.galley(pos2(r.left() + 42., top), title, Color32::WHITE);
    if !detail.is_empty() {
        p.galley(pos2(r.left() + 42., below), note, Color32::WHITE);
    }
    hit.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// A pill that opens a list of choices. Gives back the value that was picked.
fn picker(
    ui: &mut Ui,
    icon: char,
    (label, value): (&str, &str),
    options: &[(u32, String, String)],
    selected: Option<u32>,
    shade: Color32,
) -> Option<u32> {
    let menu = options.len() > 1;
    let hit = pill(ui, icon, label, value, menu, None);
    if !menu {
        return None;
    }
    let mut picked = None;
    Popup::menu(&hit).frame(bar::panel(shade)).show(|ui| {
        const WIDTH: f32 = 320.;
        ui.set_width(WIDTH);
        ui.spacing_mut().item_spacing.y = 0.;
        ScrollArea::vertical().max_height(360.).show(ui, |ui| {
            for (value, name, detail) in options {
                if option(ui, name, detail, selected == Some(*value), WIDTH - 10.) {
                    picked = Some(*value);
                    ui.close();
                }
            }
        });
    });
    picked
}

impl Media {
    /// Follow the video Play would play, and read what it holds.
    fn follow(&mut self, ctx: &eframe::egui::Context, video: &Video, hub: &couchmates_desktop::hub::Hub) {
        if self.video != video.id {
            let video = video.clone();
            *self = Self { video: video.id.clone(), ..Self::default() };
            self.streams = Job::new(ctx, async move { video.streams().await });
        }
        if let Some(Ok(list)) = self.streams.take() {
            self.list = list;
            self.read(ctx, 0, hub);
        }
        if let Some(tracks) = self.reading.take() {
            self.tracks = tracks.filter(|t| !t.is_empty());
        }
    }

    fn read(&mut self, ctx: &eframe::egui::Context, version: usize, hub: &couchmates_desktop::hub::Hub) {
        (self.version, self.audio, self.subtitle, self.tracks) = (version, None, None, None);
        self.reading = Job::default();
        if let Some(key) = self.list.get(version).and_then(|s| s.facts.key()) {
            let hub = hub.clone();
            self.reading = Job::new(ctx, async move { hub.file_tracks(&key).await.ok().and_then(|t| t.tracks) });
        }
    }

    fn choice(&self) -> Option<Choice> {
        let stream = self.list.get(self.version)?.clone();
        Some(Choice { stream, audio: self.audio, subtitle: self.subtitle })
    }

    fn show(&mut self, ui: &mut Ui, wishes: &tracks::Wishes, shade: Color32) -> Option<usize> {
        let stream = self.list.get(self.version)?.clone();
        let facts = &stream.facts;
        let join = |parts: [Option<&String>; 2]| parts.into_iter().flatten().cloned().collect::<Vec<_>>().join(" · ");
        let mut version = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10., 10.);
            if self.list.len() > 1 {
                let options: Vec<_> = self
                    .list
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (i as u32, s.label.clone(), join([s.facts.video.as_ref(), s.facts.size.as_ref()])))
                    .collect();
                let value = join([Some(&stream.label), facts.size.as_ref()]);
                let on = Some(self.version as u32);
                version = picker(ui, icons::VIDEO_FILE, ("Version", &value), &options, on, shade).map(|i| i as usize);
            }
            let known = self.tracks.as_deref().unwrap_or_default();
            let of = |kind: &str| known.iter().filter(|t| t.kind == kind).collect::<Vec<_>>();
            let picture = of("video").first().map(|v| {
                let parts = [tracks::resolution(v), v.codec.clone().unwrap_or_default()];
                parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ")
            });
            if let Some(value) = picture.filter(|p| !p.is_empty()).or(facts.video.clone()) {
                pill(ui, icons::VIDEOCAM, "Video", &value, false, None);
            }
            if self.reading.busy() {
                pill(ui, icons::GRAPHIC_EQ, "Audio & subtitles", "Reading the file…", false, None);
                return;
            }
            if self.tracks.is_none() {
                let value = join([facts.language.as_ref(), facts.audio.as_ref()]);
                let value = if value.is_empty() { "Pick in the player" } else { &value };
                let tip = "This file’s tracks couldn’t be read ahead. All of them are in the player’s audio menu.";
                pill(ui, icons::GRAPHIC_EQ, "Audio", value, false, Some(tip));
                let tip = "This file’s tracks couldn’t be read ahead. All of them are in the player’s subtitles menu.";
                pill(ui, icons::SUBTITLES, "Subtitles", "Pick in the player", false, Some(tip));
                return;
            }
            let (sound, text) = tracks::expected(known, wishes);
            let (sound, text) = (self.audio.or(sound), self.subtitle.unwrap_or(text));
            let entry = |t: &&FileTrack| (t.index, tracks::name(t), tracks::detail(t));
            let list = of("audio");
            if let Some(first) = list.first() {
                let label = if list.len() > 1 { format!("Audio · {} tracks", list.len()) } else { "Audio".to_owned() };
                let value = tracks::describe(list.iter().find(|t| Some(t.index) == sound).unwrap_or(first));
                let options: Vec<_> = list.iter().map(entry).collect();
                if let Some(i) = picker(ui, icons::GRAPHIC_EQ, (&label, &value), &options, sound, shade) {
                    self.audio = Some(i);
                }
            }
            let list = of("subtitle");
            let label = if list.len() > 1 { format!("Subtitles · {}", list.len()) } else { "Subtitles".to_owned() };
            let value = match list.iter().find(|t| t.index == text) {
                _ if list.is_empty() => "None in this file".to_owned(),
                Some(track) => tracks::describe(track),
                None => "Off".to_owned(),
            };
            let mut options: Vec<_> = list.iter().map(entry).collect();
            if !options.is_empty() {
                options.insert(0, (0, "Off".into(), String::new()));
            }
            if let Some(i) = picker(ui, icons::SUBTITLES, (&label, &value), &options, Some(text), shade) {
                self.subtitle = Some(i);
            }
        });
        if let Some(file) = &facts.file {
            ui.add_space(10.);
            let size = facts.size.as_ref().filter(|_| self.list.len() == 1);
            let line = [Some(file), size].into_iter().flatten().cloned().collect::<Vec<_>>().join("  ·  ");
            paragraph(ui, &line, fonts::body(12.), palette::FAINT, 1, 0.);
        }
        version
    }
}

impl Desktop {
    pub fn title(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        // Lent out while the page draws, so it can use the rest of the app.
        let Some(mut page) = self.details.take() else { return };
        match page.lookup.take() {
            Some(Ok(found)) => page.found = Some(found),
            Some(Err(error)) => page.error = Some(error),
            None => {}
        }
        let screen = ui.max_rect();
        let mut act = None;
        let asked = page.asked.clone().expect("a page has a title");
        let art_url = page.found.as_ref().and_then(|f| f.item.background.clone()).or(asked.background.clone());
        if let Some(tint) = self.art.get(&ctx, art_url.as_deref(), Kind::Hero).and_then(|p| p.tint) {
            page.tint = Some(page_tint(tint));
        }
        if let Some(found) = page.found.take() {
            let out = ScrollArea::vertical().id_salt(("title", &asked.id)).auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let hub = self.session.as_ref().unwrap().0.clone();
                let info = self.credits.of(&ctx, &found.item, &hub).clone();
                act = self.header(ui, &mut page, &found, &info, art_url.as_deref());
                act = self.sections(ui, &mut page, &found, &info).or(act.take());
                ui.add_space(48.);
            });
            page.scroll = out.state.clamped_offset().y;
            page.found = Some(found);
        } else if let Some(error) = page.error.clone() {
            ui.add_space(super::bar::BAR);
            if cards::message(ui, icons::CLOUD_OFF, &error, true) {
                act = Some(Act::Retry);
            }
        } else {
            cards::waiting(ui);
        }

        // The bar with the name appears once the artwork has scrolled away.
        let t = ((page.scroll - 180.) / 110.).clamp(0., 1.);
        let bar = Rect::from_min_size(screen.min, vec2(screen.width(), 56.));
        if t > 0. {
            let p = ui.painter();
            p.rect_filled(bar, 0, self.shade.gamma_multiply(0.96 * t));
            let name = lines(p, &asked.name, fonts::semibold(16.), white(t), bar.width() - 90., 1, 0.);
            p.galley(pos2(bar.left() + 66., bar.center().y - name.size().y / 2.), name, Color32::WHITE);
        }
        let spot = Rect::from_min_size(screen.min + vec2(8., 8.), vec2(40., 40.));
        let leave = ui.scope_builder(UiBuilder::new().max_rect(spot), |ui| buttons::back(ui, "Back")).inner.clicked();

        let item = page.found.as_ref().map_or(asked, |f| f.item.clone());
        let videos = page.found.as_ref().map(|f| f.videos.clone()).unwrap_or_default();
        self.details = Some(page);
        if leave {
            self.back(&ctx);
            return;
        }
        match act {
            Some(Act::Play(video, choice)) => self.play_video(&ctx, item, video, videos, choice),
            Some(Act::Save) => {
                if let Some(i) = self.saved.iter().position(|s| s.id == item.id && s.kind == item.kind) {
                    self.saved.remove(i);
                } else {
                    self.saved.insert(0, item);
                }
                self.persist();
            }
            Some(Act::Watched(videos, season, watched)) => self.mark(&item, &videos, season, watched),
            Some(Act::Party) => self.party_panel = true,
            Some(Act::Open(url)) => ctx.open_url(OpenUrl::new_tab(url)),
            Some(Act::Retry) => {
                if let Some(page) = &mut self.details {
                    page.load(&ctx);
                }
            }
            None => {}
        }
    }

    fn header(
        &mut self,
        ui: &mut Ui,
        page: &mut Details,
        found: &Lookup,
        info: &Credits,
        art_url: Option<&str>,
    ) -> Option<Act> {
        let ctx = ui.ctx().clone();
        let window = ctx.content_rect().size();
        let width = ui.available_width();
        let (wide, gutter) = (width > 760., palette::gutter(width));
        let item = &found.item;
        let least = if art_url.is_some() { (window.y * 0.61).clamp(380., 680.) } else { 0. };
        let above = if wide {
            98.
        } else if art_url.is_none() {
            80.
        } else {
            158.
        };
        let cover = (width * 0.165).clamp(154., 272.);
        let has_cover = wide && item.poster.is_some();
        // The text sets the height; it is known from the last frame.
        let id = Id::unique(("title-header", &item.id));
        let tall = ui.data(|d| d.get_temp::<f32>(id));
        let inner = tall.unwrap_or(300.).max(if has_cover { cover * 1.5 } else { 0. });
        let height = (inner + above + 30.).max(least);
        let (r, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let shade = self.shade;

        if art_url.is_some() {
            let t = motion::appear(&ctx, ("title-art", &item.id), 1.1);
            let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
            let slide = (ui.clip_rect().top() - r.top()).max(0.) * 0.28;
            let mut layer = ui.new_child(UiBuilder::new().max_rect(r));
            layer.set_clip_rect(p.clip_rect());
            let look = Look::new(Kind::Hero).align(0.8, 0.25).zoom(1. + 0.065 * (1. - t));
            self.art.cover(&layer, r.translate(vec2(0., slide)), art_url, look);
        }
        let p = ui.painter();
        let wash = |a: f32| shade.gamma_multiply(a);
        let reach = if wide { 0.4 } else { 0.2 };
        fade(p, r, true, &[(0., wash(0.95)), (reach, wash(0.77)), (1., Color32::TRANSPARENT)]);
        let dark = Color32::from_black_alpha;
        fade(p, r.with_max_y(r.top() + height * 0.23), false, &[(0., dark(97)), (1., dark(0))]);
        let low = r.top() + height * 0.56;
        fade(p, r.with_min_y(r.top() + height * 0.23).with_max_y(low), false, &[(0., dark(0)), (1., dark(66))]);
        fade(p, r.with_min_y(low), false, &[(0., dark(66)), (1., shade)]);

        let foot = r.bottom() - 30.;
        let mut x = r.left() + gutter;
        if has_cover {
            let t = motion::appear(&ctx, ("title-cover", &item.id), 0.46);
            let place = Rect::from_min_size(pos2(x, foot - (inner + cover * 1.5) / 2.), vec2(cover, cover * 1.5))
                .translate(vec2(0., 24. * (1. - t)));
            let shadow = Shadow { offset: [0, 14], blur: 30, spread: 0, color: dark((138. * t) as u8) };
            ui.painter().add(shadow.as_shape(place, 14));
            let look = Look::new(Kind::Cover).radius(14).opacity(t);
            if !self.art.cover(ui, place, item.poster.as_deref(), look) {
                cards::horizon(ui.painter(), place, &item.id);
            }
            ui.painter().rect_stroke(place, 14, Stroke::new(1., white(0.24 * t)), StrokeKind::Inside);
            x += cover + if width >= 1100. { 42. } else { 24. };
        }
        let most = if wide { (width * 0.46).clamp(518., 710.) } else { 710. };
        let text = Rect::from_min_max(pos2(x, r.top()), pos2((x + most).min(r.right() - gutter), foot));
        // The cover and the text share a middle line.
        let lift = (inner - tall.unwrap_or(inner)) / 2.;
        let t = motion::appear(&ctx, ("title-text", &item.id), 0.62);
        let mut act = None;
        cards::rest_on(ui, id, text.translate(vec2(0., 24. * (1. - t) - lift)), t, |ui| {
            act = self.about(ui, page, found, info);
        });
        act
    }

    /// The name, facts, description, actions and pickers.
    fn about(&mut self, ui: &mut Ui, page: &mut Details, found: &Lookup, info: &Credits) -> Option<Act> {
        let item = &found.item;
        let series = item.kind == "series";
        let mut act = None;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.), Sense::hover());
        let dash = Rect::from_min_size(r.left_center() - vec2(0., 1.), vec2(24., 2.));
        ui.painter().rect_filled(dash, 0, palette::accent());
        let mut format = eframe::egui::TextFormat::simple(fonts::semibold(12.), white(0.7));
        format.extra_letter_spacing = 2.8;
        let kind = if series { "TV SERIES" } else { "MOVIE" };
        let kind = ui.painter().layout_job(eframe::egui::text::LayoutJob::single_section(kind.into(), format));
        let mark = Rect::from_min_size(r.min + vec2(48. + kind.size().x, -3.), vec2(160., 22.));
        ui.painter().galley(pos2(r.left() + 34., r.center().y - kind.size().y / 2.), kind, Color32::WHITE);
        cards::library_fact(&mut ui.new_child(UiBuilder::new().max_rect(mark)), item.in_library);
        ui.add_space(14.);
        cards::lettering(ui, &mut self.art, item.logo.as_deref(), &item.name, vec2(400., 106.), 36.);
        ui.add_space(16.);
        let seasons = seasons(&found.videos);
        facts(ui, item, info, if series { seasons.iter().filter(|s| **s != 0).count() } else { 0 });
        if let Some(line) = info.tagline.as_deref().filter(|t| !t.is_empty()) {
            ui.add_space(12.);
            let text = eframe::egui::RichText::new(line).font(fonts::semibold(16.)).italics().color(palette::MUTED);
            ui.label(text);
        }
        if !item.description.is_empty() {
            ui.add_space(14.);
            let rows = if page.expanded { 0 } else { 3 };
            let cut = paragraph(ui, &item.description, fonts::body(16.), white(0.9), rows, 1.45);
            if cut || page.expanded {
                let (label, icon) =
                    if page.expanded { ("Less", icons::EXPAND_LESS) } else { ("Read more", icons::EXPAND_MORE) };
                let words = ui.painter().layout_no_wrap(label.into(), fonts::semibold(14.), Color32::WHITE);
                let (r, hit) = ui.allocate_exact_size(vec2(words.size().x + 26., 32.), Sense::click());
                hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
                let ink = white(if hit.hovered() || hit.has_focus() { 1. } else { 0.85 });
                icons::paint(ui.painter(), r.right_center() - vec2(9., 0.), 18., icon, ink);
                let at = pos2(r.left(), r.center().y - words.size().y / 2.);
                ui.painter().galley_with_override_text_color(at, words, ink);
                if hit.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    page.expanded = !page.expanded;
                }
            }
        }
        ui.add_space(20.);
        if item.in_library {
            let video = self.up_next(item, &found.videos).or(found.videos.first()).cloned();
            act = self.actions(ui, page, found, info, video.as_ref());
            if let Some(video) = &video {
                let hub = self.session.as_ref().unwrap().0.clone();
                page.media.follow(ui.ctx(), video, &hub);
                if !page.media.list.is_empty() {
                    ui.add_space(18.);
                    let wishes = tracks::Wishes::new(&self.preferences);
                    let shade = self.shade;
                    if let Some(version) = page.media.show(ui, &wishes, shade) {
                        page.media.read(ui.ctx(), version, &hub);
                    }
                }
            }
        } else {
            let hub = &self.session.as_ref().unwrap().0;
            ui.scope(|ui| self.requests.title_actions(ui, hub, item, &found.videos));
            ui.add_space(14.);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(12., 12.);
                // An add-on can play it all the same. The button names it, so
                // it isn't taken for the library's Play.
                let video = self.up_next(item, &found.videos).or(found.videos.first());
                if let (Some(addon), Some(video)) = (&found.addon, video) {
                    let what = match (video.season, video.episode) {
                        (Some(s), Some(e)) if series => format!("Play S{s} E{e} from {addon}"),
                        _ => format!("Play from {addon}"),
                    };
                    if buttons::glass(ui, icons::PLAY_ARROW, &what).clicked() {
                        act = Some(Act::Play(video.clone(), None));
                    }
                }
                act = links(ui, item, info).or(act.take());
            });
        }
        act
    }

    fn actions(
        &mut self,
        ui: &mut Ui,
        page: &Details,
        found: &Lookup,
        info: &Credits,
        video: Option<&Video>,
    ) -> Option<Act> {
        let item = &found.item;
        let series = item.kind == "series";
        let mut act = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12., 12.);
            if let Some(video) = video {
                let progress = self.history.progress(&video.id).filter(|_| self.preferences.resume);
                let verb = if progress.is_some() { "Resume" } else { "Play" };
                let label = match (video.season, video.episode) {
                    (Some(s), Some(e)) if series => format!("{verb} S{s} E{e}"),
                    _ => verb.to_owned(),
                };
                if buttons::play(ui, icons::PLAY_ARROW, &label).clicked() {
                    let choice = page.media.choice().filter(|_| page.media.video == video.id);
                    act = Some(Act::Play(video.clone(), choice));
                }
                if let Some((at, part)) = progress {
                    let rest = left(at / f64::from(part) - at);
                    let words = ui.painter().layout_no_wrap(rest, fonts::body(14.), palette::MUTED);
                    let (r, _) = ui.allocate_exact_size(vec2(130. + words.size().x, 42.), Sense::hover());
                    let line = Rect::from_center_size(r.left_center() + vec2(60., 0.), vec2(120., 3.));
                    ui.painter().rect_filled(line, 0, white(0.24));
                    ui.painter().rect_filled(line.with_max_x(line.left() + 120. * part), 0, palette::accent());
                    let at = pos2(r.left() + 130., r.center().y - words.size().y / 2.);
                    ui.painter().galley(at, words, Color32::WHITE);
                }
            }
            act = trailer(ui, info).or(act.take());
            let saved = self.saved.iter().any(|s| s.id == item.id && s.kind == item.kind);
            let (icon, tip) =
                if saved { (icons::CHECK, "Remove from My list") } else { (icons::ADD, "Add to My list") };
            if buttons::round(ui, icon, tip, saved).clicked() {
                act = Some(Act::Save);
            }
            let watched = !found.videos.is_empty() && found.videos.iter().all(|v| self.history.watched(&v.id));
            let tip = if watched { "Mark as not watched" } else { "Mark as watched" };
            if !found.videos.is_empty() && buttons::round(ui, icons::VISIBILITY, tip, watched).clicked() {
                act = Some(Act::Watched(found.videos.clone(), None, !watched));
            }
            if series && buttons::round(ui, icons::SHUFFLE, "Play a random episode", false).clicked() {
                let out: Vec<_> = found.videos.iter().filter(|v| !upcoming(v)).collect();
                let roll = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().subsec_nanos() as usize / 1000;
                act = out.get(roll % out.len().max(1)).map(|v| Act::Play((*v).clone(), None));
            }
            if buttons::round(ui, icons::GROUPS, "Watch together", false).clicked() {
                act = Some(Act::Party);
            }
            act = imdb(ui, item).or(act.take());
        });
        act
    }

    /// Episodes, About and Extras, one at a time.
    fn sections(&mut self, ui: &mut Ui, page: &mut Details, found: &Lookup, info: &Credits) -> Option<Act> {
        let gutter = palette::gutter(ui.available_width());
        let seasons = seasons(&found.videos);
        let mut names = Vec::new();
        if found.item.kind == "series" && !seasons.is_empty() {
            names.push("Episodes");
        }
        let people = !(info.cast.is_empty() && info.directors.is_empty() && info.writers.is_empty());
        if people || !info.studios.is_empty() || info.released.is_some() || !info.countries.is_empty() {
            names.push("About");
        }
        if !info.videos.is_empty() {
            names.push("Extras");
        }
        let current = page.section.filter(|s| names.contains(s)).or(names.first().copied())?;
        let mut act = None;
        eframe::egui::Frame::NONE.inner_margin(eframe::egui::Margin::symmetric(gutter as i8, 0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if names.len() > 1 {
                let labels: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
                let on = names.iter().position(|n| *n == current).unwrap_or(0);
                if let Some(i) = buttons::segments(ui, "sections", &labels, on, false) {
                    page.section = Some(names[i]);
                }
            }
            let t = motion::appear(ui.ctx(), ("title-section", &found.item.id, current), 0.46);
            ui.scope(|ui| {
                ui.multiply_opacity(t);
                match current {
                    "Episodes" => act = self.episodes(ui, page, found, &seasons),
                    "About" => {
                        self.cast(ui, page, info);
                        rows(ui, &found.item, info);
                    }
                    _ => act = self.extras(ui, &found.item, info),
                }
            });
        });
        act
    }

    fn episodes(&mut self, ui: &mut Ui, page: &mut Details, found: &Lookup, seasons: &[u64]) -> Option<Act> {
        let mut act = None;
        let item = &found.item;
        let up_next = self.up_next(item, &found.videos).and_then(|v| v.season);
        let season = page.season.filter(|s| seasons.contains(s)).or(up_next).unwrap_or(seasons[0]);
        page.season = Some(season);
        let list: Vec<&Video> = found.videos.iter().filter(|v| v.season == Some(season)).collect();
        ui.add_space(18.);
        let label = |s: u64| if s == 0 { "Specials".to_owned() } else { format!("Season {s}") };
        let labels: Vec<String> = seasons.iter().map(|s| label(*s)).collect();
        let (top, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
        let on = seasons.iter().position(|s| *s == season).unwrap_or(0);
        let mut bar = ui.new_child(
            UiBuilder::new().max_rect(top).layout(eframe::egui::Layout::left_to_right(eframe::egui::Align::Center)),
        );
        let room = top.width() - 230.;
        let need: f32 = labels
            .iter()
            .map(|n| ui.painter().layout_no_wrap(n.clone(), fonts::semibold(14.), Color32::WHITE).size().x + 34.)
            .sum();
        if labels.len() < 2 {
            bar.label(eframe::egui::RichText::new(&labels[0]).font(fonts::heading(22.)).color(Color32::WHITE));
        } else if need + 10. <= room {
            if let Some(i) = buttons::segments(&mut bar, "seasons", &labels, on, true) {
                page.season = Some(seasons[i]);
            }
        } else {
            let hit = buttons::glass(&mut bar, icons::EXPAND_MORE, &labels[on]);
            Popup::menu(&hit).frame(bar::panel(self.shade)).show(|ui| {
                ui.set_width(200.);
                ui.spacing_mut().item_spacing.y = 0.;
                ScrollArea::vertical().max_height(360.).show(ui, |ui| {
                    for (i, name) in labels.iter().enumerate() {
                        if bar::choice(ui, name, i == on, 190.) {
                            page.season = Some(seasons[i]);
                            ui.close();
                        }
                    }
                });
            });
        }
        if item.in_library && !list.is_empty() {
            let all = list.iter().all(|v| self.history.watched(&v.id));
            bar.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
                let (icon, text) = if all {
                    (icons::REMOVE_DONE, "Mark season not watched")
                } else {
                    (icons::DONE_ALL, "Mark season watched")
                };
                if buttons::text(ui, Some(icon), text, palette::MUTED).clicked() {
                    let videos = list.iter().map(|v| (*v).clone()).collect();
                    act = Some(Act::Watched(videos, Some(season), !all));
                }
            });
        } else if !item.in_library {
            let videos: Vec<Video> = list.iter().map(|v| (*v).clone()).collect();
            let hub = &self.session.as_ref().unwrap().0;
            bar.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
                self.requests.season_button(ui, hub, item, &videos);
            });
        }
        ui.add_space(20.);

        const GAP: f32 = 20.;
        let width = ui.available_width();
        let columns = ((width + GAP) / 310.).floor().max(1.);
        let tile = (width - GAP * (columns - 1.)) / columns;
        for (row, group) in list.chunks(columns as usize).enumerate() {
            let tall = group
                .iter()
                .map(|v| episode_height(ui, v, tile) + if item.in_library { 0. } else { 42. })
                .fold(0., f32::max);
            let (r, _) = ui.allocate_exact_size(vec2(width, tall + 28.), Sense::hover());
            if !ui.is_rect_visible(r.expand(16.)) {
                continue;
            }
            let t = motion::appear(ui.ctx(), ("episode-row", &item.id, season, row), 0.46);
            for (i, video) in group.iter().enumerate() {
                let x = r.left() + i as f32 * (tile + GAP);
                let place = Rect::from_min_size(pos2(x, r.top() + 24. * (1. - t)), vec2(tile, tall));
                let mut child = ui.new_child(UiBuilder::new().id_salt(&video.id).max_rect(place));
                child.multiply_opacity(t);
                act = self.episode(&mut child, item, video, place, found.addon.is_some()).or(act.take());
            }
        }
        if item.in_library && !found.missing.is_empty() {
            ui.add_space(24.);
            let hub = &self.session.as_ref().unwrap().0;
            ui.scope(|ui| self.requests.missing(ui, hub, item, &found.missing));
        }
        act
    }

    fn episode(&mut self, ui: &mut Ui, item: &Item, video: &Video, place: Rect, addon: bool) -> Option<Act> {
        let mut act = None;
        let still = Rect::from_min_size(place.min, vec2(place.width(), place.width() * 9. / 16.));
        let playable = item.in_library || addon;
        let id = ui.scope_id();
        let sense = if playable { Sense::click() } else { Sense::hover() };
        let hit = ui.interact(place, id.with("play"), sense);
        let label = video.label();
        if playable {
            hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Play {label}")));
        }
        let active = playable && (hit.hovered() || hit.has_focus());
        let grown = ui.ctx().animate_bool_with_time(id.with("grown"), active, 0.22);
        let accent = palette::accent();
        let (watched, progress) = (self.history.watched(&video.id), self.history.progress(&video.id));

        // The show's own still, never a frame of the local file.
        let url = match (item.imdb(), video.season, video.episode) {
            (Some(id), Some(s), Some(e)) if s > 0 && e > 0 => {
                Some(format!("https://episodes.metahub.space/{id}/{s}/{e}/w780.jpg"))
            }
            _ => video.thumbnail.clone().filter(|t| t.starts_with("https://")),
        };
        let look = Look::new(Kind::Wide).radius(14).zoom(1. + 0.055 * grown);
        let number = video.episode.map(|e| format!("{e:02}"));
        if !self.art.cover(ui, still, url.as_deref(), look)
            && !self.art.cover(ui, still, item.background.as_deref().or(item.poster.as_deref()), look)
        {
            ui.painter().rect_filled(still, 14, palette::CARD.lerp_to_gamma(accent, 0.18));
            let text = number.as_deref().unwrap_or_default();
            ui.painter().text(still.center(), Align2::CENTER_CENTER, text, fonts::bold(64.), white(0.24));
        }
        let p = ui.painter();
        let low = still.with_min_y(still.center().y);
        round_fade(p, low, 14., Color32::from_black_alpha(222));
        if grown > 0. {
            let size = 26. * (0.8 + 0.2 * grown);
            p.circle_filled(still.center(), size, white(grown));
            let ink = Color32::BLACK.gamma_multiply(grown);
            icons::paint(p, still.center(), 34. * size / 26., icons::PLAY_ARROW, ink);
        }
        let base = still.bottom() - 21.;
        if let Some(number) = &number {
            let at = pos2(still.left() + 14., base);
            p.text(at, Align2::LEFT_CENTER, format!("E{number}"), fonts::bold(14.), Color32::WHITE);
        }
        if let Some(date) = video.released.as_deref().and_then(|d| day(d, "%b %-d, %Y")) {
            let soon = upcoming(video);
            let (text, ink) = if soon { (format!("Coming {date}"), accent) } else { (date, white(0.7)) };
            p.text(pos2(still.right() - 14., base), Align2::RIGHT_CENTER, text, fonts::semibold(12.), ink);
        }
        if let Some((_, part)) = progress {
            let line = p.with_clip_rect(still.with_min_y(still.bottom() - 4.).intersect(ui.clip_rect()));
            line.rect_filled(still, 14, white(0.24));
            let done = still.with_max_x(still.left() + still.width() * part);
            line.with_clip_rect(done.with_min_y(still.bottom() - 4.).intersect(ui.clip_rect()))
                .rect_filled(still, 14, accent);
        }
        let edge = white(0.12).lerp_to_gamma(accent, grown);
        p.rect_stroke(still, 14, Stroke::new(1. + grown, edge), StrokeKind::Inside);

        let ink = if watched { palette::MUTED } else { Color32::WHITE }.lerp_to_gamma(accent, grown);
        let name = lines(p, &label, fonts::bold(16.), ink, place.width(), 2, 0.);
        let mut y = still.bottom() + 12.;
        p.galley_with_override_text_color(pos2(place.left(), y), name.clone(), ink);
        y += name.size().y;
        if !video.overview.is_empty() {
            let text = lines(p, &video.overview, fonts::body(14.), palette::MUTED, place.width(), 3, 1.45);
            y += 5. + text.size().y;
            p.galley(pos2(place.left(), y - text.size().y), text, Color32::WHITE);
        }
        if !item.in_library {
            let row = Rect::from_min_size(pos2(place.left(), y + 8.), vec2(place.width(), 32.));
            let hub = &self.session.as_ref().unwrap().0;
            ui.scope_builder(UiBuilder::new().max_rect(row), |ui| self.requests.episode_button(ui, hub, item, video));
        }
        if hit.clicked() {
            act = Some(Act::Play(video.clone(), None));
        }
        let hit = if playable { hit.on_hover_cursor(CursorIcon::PointingHand) } else { hit };
        hit.on_hover_text(if playable { format!("Play {label}") } else { label });

        let spot = Rect::from_center_size(still.right_top() + vec2(-28., 28.), vec2(40., 40.));
        if playable {
            let tip = if watched { "Mark as not watched" } else { "Mark as watched" };
            let mark = ui.interact(spot, id.with("watched"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            mark.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, watched, tip));
            let p = ui.painter();
            p.circle_filled(spot.center(), 20., Color32::from_black_alpha(if mark.hovered() { 200 } else { 138 }));
            if mark.has_focus() {
                p.circle_stroke(spot.center(), 20., Stroke::new(2., accent));
            }
            let (icon, ink) =
                if watched { (icons::CHECK_CIRCLE, accent) } else { (icons::CHECK_CIRCLE_OUTLINE, Color32::WHITE) };
            icons::paint(p, spot.center(), 24., icon, ink);
            if mark.on_hover_text(tip).clicked() {
                act = Some(Act::Watched(vec![video.clone()], None, !watched));
            }
        } else if watched {
            let p = ui.painter();
            p.circle_filled(spot.center(), 14., Color32::from_black_alpha(138));
            icons::paint(p, spot.center(), 16., icons::CHECK, Color32::WHITE);
        }
        act
    }

    fn cast(&mut self, ui: &mut Ui, page: &mut Details, info: &Credits) {
        const GAP: f32 = 16.;
        if info.cast.is_empty() {
            return;
        }
        ui.add_space(24.);
        let width = ui.available_width();
        let columns = ((width + GAP) / 138.).floor().clamp(1., 9.);
        let tile = ((width - GAP * (columns - 1.)) / columns).min(168.);
        let (head, _) = ui.allocate_exact_size(vec2(width, 40.), Sense::hover());
        ui.painter().text(head.left_center(), Align2::LEFT_CENTER, "Cast", fonts::heading(22.), Color32::WHITE);
        if info.cast.len() > columns as usize {
            let (icon, text) = if page.whole_cast {
                (icons::EXPAND_LESS, "Show less".to_owned())
            } else {
                (icons::EXPAND_MORE, format!("See all ({})", info.cast.len()))
            };
            let layout = eframe::egui::Layout::right_to_left(eframe::egui::Align::Center);
            ui.scope_builder(UiBuilder::new().max_rect(head).layout(layout), |ui| {
                if buttons::text(ui, Some(icon), &text, palette::accent()).clicked() {
                    page.whole_cast = !page.whole_cast;
                }
            });
        }
        ui.add_space(16.);
        let count = if page.whole_cast { info.cast.len() } else { columns as usize };
        let people: Vec<_> = info.cast.iter().take(count).collect();
        for group in people.chunks(columns as usize) {
            let words = |ui: &Ui, text: &str, font, ink| {
                let mut job = eframe::egui::text::LayoutJob::simple(text.to_owned(), font, ink, tile);
                job.halign = eframe::egui::Align::Center;
                ui.painter().layout_job(job)
            };
            let texts: Vec<_> = group
                .iter()
                .map(|m| {
                    let name = words(ui, &m.name, fonts::semibold(14.), Color32::WHITE);
                    let role = m.character.as_deref().filter(|c| !c.is_empty());
                    (name, role.map(|c| words(ui, c, fonts::body(12.), palette::MUTED)))
                })
                .collect();
            let face = tile * 0.82;
            let tall =
                texts.iter().map(|(n, c)| n.size().y + c.as_ref().map_or(0., |c| c.size().y + 1.)).fold(0., f32::max);
            let (r, _) = ui.allocate_exact_size(vec2(width, face + 10. + tall + 22.), Sense::hover());
            if !ui.is_rect_visible(r) {
                continue;
            }
            for (i, (member, (name, role))) in group.iter().zip(texts).enumerate() {
                let middle = r.left() + i as f32 * (tile + GAP) + tile / 2.;
                let spot = Rect::from_center_size(pos2(middle, r.top() + face / 2.), Vec2::splat(face));
                let hit = ui.interact(spot, ui.scope_id().with(("cast", &member.name, i)), Sense::hover());
                let grown = ui.ctx().animate_bool_with_time(hit.id, hit.hovered(), 0.25);
                let photo = member.photo.as_deref().filter(|url| url.starts_with("https://image.tmdb.org/"));
                let radius = (face / 2.).min(255.) as u8;
                let look = Look::new(Kind::Poster).radius(radius).align(0.5, 0.28).zoom(1. + 0.09 * grown);
                if !self.art.cover(ui, spot, photo, look) {
                    let fill = palette::RAISED.lerp_to_gamma(palette::accent(), 0.25);
                    ui.painter().circle_filled(spot.center(), face / 2., fill);
                    let initials: String =
                        member.name.split_whitespace().filter_map(|s| s.chars().next()).take(2).collect();
                    let font = fonts::heading(24.);
                    ui.painter().text(spot.center(), Align2::CENTER_CENTER, initials, font, Color32::WHITE);
                }
                let edge = white(0.12).lerp_to_gamma(palette::accent(), grown);
                ui.painter().circle_stroke(spot.center(), face / 2. - 0.5, Stroke::new(1. + grown, edge));
                let y = spot.bottom() + 10.;
                let below = y + name.size().y + 1.;
                ui.painter().galley(pos2(middle, y), name, Color32::WHITE);
                if let Some(role) = role {
                    ui.painter().galley(pos2(middle, below), role, Color32::WHITE);
                }
            }
        }
    }

    fn extras(&mut self, ui: &mut Ui, item: &Item, info: &Credits) -> Option<Act> {
        const GAP: f32 = 18.;
        let mut act = None;
        ui.add_space(24.);
        super::library::heading(ui, "Extras", 22.);
        ui.add_space(16.);
        let width = ui.available_width();
        let columns = ((width + GAP) / 284.).floor().clamp(1., 4.);
        let tile = ((width - (columns - 1.) * GAP) / columns).min(460.);
        for (row, group) in info.videos.chunks(columns as usize).enumerate() {
            let (r, _) = ui.allocate_exact_size(vec2(width, tile * 9. / 16. + 10. + 44. + 22.), Sense::hover());
            if !ui.is_rect_visible(r) {
                continue;
            }
            for (i, video) in group.iter().enumerate() {
                let number = row * columns as usize + i + 1;
                let place = Rect::from_min_size(
                    pos2(r.left() + i as f32 * (tile + GAP), r.top()),
                    vec2(tile, r.height() - 22.),
                );
                let hit = ui.interact(place, ui.scope_id().with(("extra", number)), Sense::click());
                hit.widget_info(|| WidgetInfo::labeled(Role::Link, true, &video.name));
                let active = hit.hovered() || hit.has_focus();
                let grown = ui.ctx().animate_bool_with_time(hit.id.with("grown"), active, 0.2);
                let still = place.with_max_y(place.top() + tile * 9. / 16.);
                let still = Rect::from_center_size(still.center(), still.size() * (1. + 0.018 * grown));
                let url = format!("https://img.youtube.com/vi/{}/mqdefault.jpg", video.youtube);
                let look = Look::new(Kind::Wide).radius(12);
                if !self.art.cover(ui, still, Some(&url), look)
                    && !self.art.cover(ui, still, item.background.as_deref().or(item.poster.as_deref()), look)
                {
                    let fill = palette::RAISED.lerp_to_gamma(palette::accent(), 0.2);
                    ui.painter().rect_filled(still, 12, fill);
                }
                let p = ui.painter();
                round_fade(p, still, 12., Color32::from_black_alpha(222));
                let accent = palette::accent();
                let center = still.left_bottom() + vec2(34., -34.);
                p.circle_filled(center, 20., Color32::WHITE.lerp_to_gamma(accent, grown));
                let ink = palette::PANE.lerp_to_gamma(palette::on_accent(), grown);
                icons::paint(p, center, 24., icons::PLAY_ARROW, ink);
                icons::paint(p, still.right_bottom() - vec2(25., 25.), 19., icons::OPEN_IN_NEW, Color32::WHITE);
                let edge = white(0.12).lerp_to_gamma(accent, grown);
                p.rect_stroke(still, 12, Stroke::new(1. + grown, edge), StrokeKind::Inside);
                let plain = video.name.is_empty() || video.name == video.kind;
                let name = if plain { format!("{} {number}", video.kind) } else { video.name.clone() };
                let y = place.top() + tile * 9. / 16. + 10.;
                let words = lines(p, &name, fonts::semibold(16.), Color32::WHITE, tile, 1, 0.);
                p.galley(pos2(place.left(), y), words, Color32::WHITE);
                if !plain {
                    let at = pos2(place.left(), y + 23.);
                    p.text(at, Align2::LEFT_TOP, &video.kind, fonts::body(14.), palette::MUTED);
                }
                let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
                if hit.on_hover_text(format!("Open {name} on YouTube")).clicked() {
                    act = youtube(&video.youtube).map(Act::Open);
                }
            }
        }
        act
    }
}

/// Every season that has episodes, specials last.
fn seasons(videos: &[Video]) -> Vec<u64> {
    let mut seasons: Vec<u64> = videos.iter().filter_map(|v| v.season).collect();
    seasons.sort_unstable_by_key(|s| (*s == 0, *s));
    seasons.dedup();
    seasons
}

fn episode_height(ui: &Ui, video: &Video, width: f32) -> f32 {
    let p = ui.painter();
    let mut tall = width * 9. / 16. + 12.;
    tall += lines(p, &video.label(), fonts::bold(16.), Color32::WHITE, width, 2, 0.).size().y;
    if !video.overview.is_empty() {
        tall += 5. + lines(p, &video.overview, fonts::body(14.), palette::MUTED, width, 3, 1.45).size().y;
    }
    tall
}

/// A fade to dark at the foot of a picture with round corners.
fn round_fade(p: &eframe::egui::Painter, r: Rect, radius: f32, ink: Color32) {
    let flat = r.with_max_y(r.bottom() - radius);
    let part = flat.height() / r.height();
    fade(p, flat, false, &[(0., Color32::TRANSPARENT), (1., ink.gamma_multiply(part))]);
    // The last rows follow the corners.
    let mut mesh = Mesh::default();
    for i in 0..=8u32 {
        let t = i as f32 / 8.;
        let inset = radius * (1. - (1. - t * t).sqrt());
        let y = flat.bottom() + radius * t;
        let color = ink.gamma_multiply(part + (1. - part) * t);
        mesh.colored_vertex(pos2(r.left() + inset, y), color);
        mesh.colored_vertex(pos2(r.right() - inset, y), color);
        if i > 0 {
            let v = i * 2;
            mesh.add_triangle(v - 2, v - 1, v);
            mesh.add_triangle(v - 1, v, v + 1);
        }
    }
    p.add(mesh);
}

fn trailer(ui: &mut Ui, info: &Credits) -> Option<Act> {
    let url = youtube(&info.videos.first()?.youtube)?;
    buttons::round(ui, icons::THEATERS, "Trailer", false).clicked().then_some(Act::Open(url))
}

fn imdb(ui: &mut Ui, item: &Item) -> Option<Act> {
    let url = format!("https://www.imdb.com/title/{}/", item.imdb()?);
    buttons::round(ui, icons::OPEN_IN_NEW, "Open on IMDb", false).clicked().then_some(Act::Open(url))
}

fn links(ui: &mut Ui, item: &Item, info: &Credits) -> Option<Act> {
    let trailer = trailer(ui, info);
    imdb(ui, item).or(trailer)
}

/// Who made it, where and when, in columns under a line.
fn rows(ui: &mut Ui, item: &Item, info: &Credits) {
    const GAP: f32 = 24.;
    let series = item.kind == "series";
    let released = info.released.as_deref().and_then(|d| day(d, "%-d %b %Y")).unwrap_or_default();
    let rows: Vec<_> = [
        (if series { "Created by" } else { "Director" }, info.directors.join(", ")),
        ("Writers", info.writers.join(", ")),
        (if series { "Network" } else { "Studio" }, info.studios.join(", ")),
        ("Country", info.countries.join(", ")),
        (if series { "First aired" } else { "Released" }, released),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_empty())
    .collect();
    if rows.is_empty() {
        return;
    }
    ui.add_space(24.);
    let width = ui.available_width();
    let (line, _) = ui.allocate_exact_size(vec2(width, 21.), Sense::hover());
    ui.painter().hline(line.x_range(), line.top(), Stroke::new(1., white(0.12)));
    let columns = ((width + GAP) / (15. * 13. + GAP)).floor().clamp(1., rows.len() as f32);
    let tile = (width - GAP * (columns - 1.)) / columns;
    for group in rows.chunks(columns as usize) {
        let texts: Vec<_> = group
            .iter()
            .map(|(_, value)| lines(ui.painter(), value, fonts::semibold(16.), Color32::WHITE, tile, 0, 1.35))
            .collect();
        let tall = texts.iter().map(|t| t.size().y).fold(0., f32::max) + 24.;
        let (r, _) = ui.allocate_exact_size(vec2(width, tall + 20.), Sense::hover());
        for (i, ((label, value), words)) in group.iter().zip(texts).enumerate() {
            let at = r.min + vec2(i as f32 * (tile + GAP), 0.);
            let hit = ui.interact(Rect::from_min_size(at, vec2(tile, tall)), ui.scope_id().with(label), Sense::hover());
            hit.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{label}: {value}")));
            ui.painter().text(at, Align2::LEFT_TOP, label, fonts::semibold(14.), palette::MUTED);
            ui.painter().galley(at + vec2(0., 24.), words, Color32::WHITE);
        }
    }
}
