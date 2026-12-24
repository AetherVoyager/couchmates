//! Open Watch Party v1, following https://github.com/edde746/openwatchparty/blob/main/spec/SPEC.md.
//! The relay sees catalog identifiers only. Every guest resolves their own playable stream.
mod discovery;
mod follow;
#[cfg(test)]
mod relay_tests;
mod transport;
use crate::{
    buttons, cards,
    catalog::{Item, Video},
    fields::Field,
    fonts, form, icons, palette,
    player::Player,
    toasts,
};
use couchmates_core::api::AppConfig;
use eframe::egui::{
    self, Align2, Color32, CursorIcon, RichText, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::error::TryRecvError;
use transport::{Clock, Event, Link};

const ALPHABET: &str = "23456789ABCDEFGHJKMNPQRSTUVWXYZ";
fn normalize(raw: &str) -> Option<String> {
    let code: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '‐'..='—' | '−'))
        .map(|c| c.to_ascii_uppercase())
        .collect();
    (code.len() == 6 && code.chars().all(|c| ALPHABET.contains(c))).then_some(code)
}

fn clean(input: &str, limit: usize) -> String {
    input
        .trim()
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .take(limit)
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomMedia {
    pub kind: String,
    pub id: String,
    pub stream_id: String,
    pub title: String,
    /// The size of the host's file, to find the same version among several.
    pub size: Option<u64>,
}

/// What the player is showing, for the room.
pub struct Active<'a> {
    pub item: &'a Item,
    pub video: &'a Video,
    pub size: Option<u64>,
    /// Where it is about to go on from, in seconds.
    pub resume: Option<f64>,
    pub player: &'a mut Player,
}

fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id.chars().all(|c| c.is_ascii_alphanumeric() || "_-.:".contains(c))
        && !matches!(id, "." | "..")
        && !id.starts_with("magnet:")
}

impl RoomMedia {
    fn parse(media: &Value) -> Option<Self> {
        let ext = &media["ext"]["app.couchmates"];
        let series = media["kind"] == "episode";
        let base = if series { &media["series"] } else { media };
        let title = clean(base["title"].as_str()?, 256);
        let id = ext["id"].as_str().or_else(|| base["ids"]["imdb"].as_str())?.to_owned();
        let stream_id = if let Some(s) = ext["stream"].as_str() {
            s.to_owned()
        } else if series {
            format!("{}:{}:{}", id, media["season"].as_u64()?, media["episode"].as_u64()?)
        } else {
            id.clone()
        };
        let kind = ext["type"].as_str().unwrap_or(if series { "series" } else { "movie" }).to_owned();
        (matches!(kind.as_str(), "series" | "movie") && safe_id(&id) && safe_id(&stream_id)).then_some(Self {
            kind,
            id,
            stream_id,
            title,
            size: media["file"]["sizeBytes"].as_u64().filter(|n| *n > 0),
        })
    }

    fn descriptor(&self, video_title: &str, ms: u64) -> Option<Value> {
        if !safe_id(&self.id) || !safe_id(&self.stream_id) || !(1..=604800000).contains(&ms) {
            return None;
        }
        let title = clean(&self.title, 200);
        if title.is_empty() || title.contains("://") || title.contains("magnet:") {
            return None;
        }
        let mut meta = json!({"title":title});
        if self.id.starts_with("tt") {
            meta["ids"] = json!({"imdb":self.id});
        }
        let mut media = if self.kind == "series" {
            let mut episode = json!({"kind":"episode","series":meta,"title":"Episode"});
            let name = clean(video_title, 200);
            if !name.is_empty() && !name.contains("://") && !name.contains("magnet:") {
                episode["title"] = name.into();
            }
            if let Some(rest) = self.stream_id.strip_prefix(&format!("{}:", self.id))
                && let Some((s, e)) = rest.split_once(':')
                && let (Ok(s), Ok(e)) = (s.parse::<u32>(), e.parse::<u32>())
            {
                episode["season"] = s.into();
                episode["episode"] = e.into();
            }
            episode
        } else {
            meta["kind"] = "movie".into();
            meta
        };
        media["durationMs"] = ms.into();
        if let Some(size) = self.size {
            media["file"] = json!({"sizeBytes":size});
        }
        media["ext"] = json!({"app.couchmates":{"type":self.kind,"id":self.id,"stream":self.stream_id}});
        Some(media)
    }
}

#[derive(Default)]
pub struct Room {
    typed: String,
    link: Option<Link>,
    ready: Option<transport::Ready>,
    message: Option<&'static str>,
    peer: String,
    snapshot: Value,
    clock: Option<Clock>,
    reconnecting: bool,
    follow: follow::Follow,
    descriptor: Value,
    commanded_speed: Option<f64>,
    media: Option<RoomMedia>,
    duration: u64,
    shared: Option<String>,
    last_status: Option<(Instant, Value)>,
    previous: Option<(Instant, f64, bool, f64)>,
    settling: Option<Instant>,
    pending: bool,
    unavailable: bool,
    mismatch: bool,
    accepted: bool,
}

fn target(snapshot: &Value, now: u64, duration: u64) -> (f64, bool, f64) {
    let start = snapshot["atMs"].as_u64().unwrap_or(now);
    let pos = snapshot["positionMs"].as_u64().unwrap_or_default() as f64;
    let rate = snapshot["rate"].as_f64().unwrap_or(1.).clamp(0.5, 2.);
    let running = snapshot["phase"] == "playing" && now >= start;
    let elapsed = if running { (now - start) as f64 * rate } else { 0. };
    ((pos + elapsed).min(duration as f64) / 1000., !running, rate)
}

/// A room's code as people read it out: "K7M-Q2X".
fn spaced(code: &str) -> String {
    normalize(code).map_or_else(|| code.to_owned(), |c| format!("{}-{}", &c[..3], &c[3..]))
}

fn title(ui: &mut Ui, text: &str) {
    let hit = ui.label(RichText::new(text).font(fonts::heading(22.)).color(Color32::WHITE));
    hit.widget_info(|| WidgetInfo::labeled(Role::Heading, true, text));
}

/// A button across the whole sheet.
fn wide(ui: &mut Ui, icon: char, text: &str, enabled: bool) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), sense);
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    let lit = enabled && (hit.hovered() || hit.has_focus());
    let fill = palette::accent().gamma_multiply(if enabled { 1. } else { 0.4 });
    let ink = palette::on_accent();
    let p = ui.painter();
    p.rect_filled(r, palette::RADIUS, if lit { fill.lerp_to_gamma(Color32::WHITE, 0.12) } else { fill });
    let words = p.layout_no_wrap(text.into(), fonts::semibold(14.), ink);
    let left = r.center().x - (words.size().x + 26.) / 2.;
    icons::paint(p, pos2(left + 9., r.center().y), 18., icon, ink);
    p.galley(pos2(left + 26., r.center().y - words.size().y / 2.), words, ink);
    hit.on_hover_cursor(CursorIcon::PointingHand)
}

impl Room {
    pub fn code(&self) -> Option<&str> {
        self.snapshot["code"].as_str()
    }
    pub fn current_media(&self) -> Option<&RoomMedia> {
        self.media.as_ref()
    }
    /// Where the room is in its video, in seconds.
    pub fn at(&self) -> Option<f64> {
        let clock = self.clock.filter(|_| self.duration > 0)?;
        Some(target(&self.snapshot, clock.now(), self.duration).0)
    }
    /// The room waits for the user to accept a copy of another length.
    pub fn asks(&self) -> bool {
        self.mismatch && !self.accepted
    }
    pub fn leave(&mut self) {
        *self = Self::default();
    }
    pub fn unavailable(&mut self) {
        self.pending = false;
        self.unavailable = true;
    }
    fn host(&self) -> bool {
        self.snapshot["participants"]
            .as_array()
            .is_some_and(|people| people.iter().any(|p| p["peerId"] == self.peer && p["host"] == true))
    }
    fn send(&mut self, msg: Value) {
        if self.reconnecting {
            return;
        }
        if self.link.as_ref().is_some_and(|l| l.commands.try_send(msg).is_err()) {
            self.message = Some("The connection is busy. Try again.");
        }
    }
    fn begin(&mut self, ui: &Ui, config: &AppConfig, join: bool) {
        let code = join.then(|| self.typed.clone());
        self.connect(ui.ctx(), config, code);
    }
    /// A room is being made or joined, or reached again.
    pub fn connecting(&self) -> bool {
        self.link.is_some()
    }
    /// What last went wrong.
    pub fn problem(&self) -> Option<&'static str> {
        self.message
    }
    /// Someone else in the room goes by this name. Rooms know people by the
    /// name they joined with, which is their Couchmates name.
    pub fn has(&self, name: &str) -> bool {
        let key = |name: &str| clean(name, 32).to_lowercase();
        self.snapshot["participants"].as_array().is_some_and(|people| {
            people.iter().any(|p| p["peerId"] != self.peer && key(p["name"].as_str().unwrap_or_default()) == key(name))
        })
    }
    /// Make a room, or join the one with a code.
    pub fn connect(&mut self, ctx: &egui::Context, config: &AppConfig, code: Option<String>) {
        let code = match code.map(|c| normalize(&c)) {
            Some(None) => {
                self.message = Some("Enter a six-character code, such as K7M-Q2X.");
                return;
            }
            code => code.flatten(),
        };
        let name = clean(&config.user.name, 32);
        let ready = self.ready.take().filter(|r| code.is_none() && r.fresh());
        match transport::connect(
            ctx.clone(),
            config.watch_relay.as_deref(),
            if name.is_empty() { "Couchmate" } else { &name },
            code,
            ready,
        ) {
            Ok(link) => {
                self.link = Some(link);
                self.message = None;
            }
            Err(e) => self.message = Some(e),
        }
    }

    /// How many are in the room and its code, for the player's bar.
    pub fn badge(&self) -> Option<String> {
        let people = self.snapshot["participants"].as_array().map_or(1, Vec::len);
        Some(format!("{people} · {}", spaced(self.code()?)))
    }

    /// Start or join a room. Once in one: its code, what plays and who is there.
    pub fn panel(&mut self, ui: &mut Ui, config: &AppConfig) {
        if self.code().is_some() {
            self.inside(ui);
        } else {
            self.start(ui, config);
        }
    }

    fn start(&mut self, ui: &mut Ui, config: &AppConfig) {
        title(ui, "Watch together");
        ui.add_space(6.);
        let text =
            "Start a room and share its code. Whatever you play is played for everyone, in sync, with voice chat.";
        cards::paragraph(ui, text, fonts::body(14.), palette::MUTED, 0, 1.43);
        ui.add_space(18.);
        let busy = self.connecting();
        // Reach a relay while the user reads, so that the room is there at once.
        if !busy && self.ready.as_ref().is_none_or(|r| !r.fresh()) {
            self.ready = transport::prepare(config.watch_relay.as_deref());
        }
        if wide(ui, icons::ADD, "Start a room", !busy).clicked() {
            self.begin(ui, config, false);
        }
        ui.add_space(18.);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.;
            let width = ui.available_width() - 108.;
            let field = Field::new("Room code").hint("K7M-Q2X").limit(32).show(ui, &mut self.typed, width);
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let (r, hit) = ui.allocate_exact_size(vec2(96., 56.), Sense::click());
            hit.widget_info(|| WidgetInfo::labeled(Role::Button, !busy, "Join"));
            let fill = Color32::from_white_alpha(if hit.hovered() || hit.has_focus() { 20 } else { 0 });
            ui.painter().rect(r, palette::RADIUS, fill, Stroke::new(1., palette::EDGE), StrokeKind::Inside);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, "Join", fonts::semibold(14.), palette::accent());
            if !busy && (enter || hit.on_hover_cursor(CursorIcon::PointingHand).clicked()) {
                self.begin(ui, config, true);
            }
        });
        if busy {
            ui.add_space(16.);
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(18.).color(palette::accent()));
                ui.label(RichText::new("Connecting…").color(palette::MUTED));
                if buttons::text(ui, None, "Cancel", palette::accent()).clicked() {
                    self.leave();
                }
            });
        }
        self.trouble(ui);
    }

    fn trouble(&self, ui: &mut Ui) {
        if let Some(message) = self.message {
            ui.add_space(12.);
            cards::paragraph(ui, message, fonts::body(14.), palette::ERROR, 0, 1.43);
        }
    }

    fn inside(&mut self, ui: &mut Ui) {
        let host = self.host();
        ui.horizontal(|ui| {
            title(ui, "Watch party");
            if host {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let words = ui.painter().layout_no_wrap("You're the host".into(), fonts::body(14.), Color32::WHITE);
                    let (r, _) = ui.allocate_exact_size(vec2(words.size().x + 32., 32.), Sense::hover());
                    ui.painter().rect_stroke(r, 8, Stroke::new(1., palette::EDGE), StrokeKind::Inside);
                    ui.painter().galley(r.center() - words.size() / 2., words, Color32::WHITE);
                });
            }
        });
        ui.add_space(12.);
        let code = spaced(self.code().unwrap_or_default());
        let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 92.), Sense::click());
        hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Copy the room code {code}")));
        let fill = Color32::from_white_alpha(if hit.hovered() || hit.has_focus() { 20 } else { 0 });
        ui.painter().rect(r, 12, fill, Stroke::new(1., palette::accent()), StrokeKind::Inside);
        let mut format = egui::TextFormat::simple(fonts::heading(28.), Color32::WHITE);
        format.extra_letter_spacing = 4.;
        let words = ui.painter().layout_job(egui::text::LayoutJob::single_section(code.clone(), format));
        ui.painter().galley(pos2(r.center().x - words.size().x / 2., r.top() + 16.), words, Color32::WHITE);
        let at = pos2(r.center().x, r.bottom() - 16.);
        let hint = "Click to copy, then send it to your friends";
        ui.painter().text(at, Align2::CENTER_BOTTOM, hint, fonts::body(12.), Color32::WHITE);
        if hit.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            ui.ctx().copy_text(code);
            toasts::success(ui.ctx(), "Room code copied");
        }
        ui.add_space(12.);
        let playing = match &self.media {
            _ if self.reconnecting => "Reconnecting…".to_owned(),
            None if host => "Play something and everyone here will watch it with you.".into(),
            None => "Waiting for the host to play something.".into(),
            Some(_) if self.unavailable => "You don't have this one in your catalog.".into(),
            Some(media) => match self.snapshot["phase"].as_str() {
                Some("waiting") => format!("Waiting for everyone to load {}.", media.title),
                Some("playing") => format!("Watching {} together.", media.title),
                _ => format!("{} is paused.", media.title),
            },
        };
        cards::paragraph(ui, &playing, fonts::body(14.), Color32::WHITE, 0, 1.43);
        if self.mismatch && !self.accepted {
            ui.add_space(12.);
            let text = "Your copy is a different length from the room's. Play it anyway?";
            cards::paragraph(ui, text, fonts::body(14.), palette::MUTED, 0, 1.43);
            ui.add_space(8.);
            self.accepted = buttons::filled(ui, None, "Play it").clicked();
        }
        ui.add_space(12.);
        for person in self.snapshot["participants"].as_array().into_iter().flatten() {
            let name = clean(person["name"].as_str().unwrap_or_default(), 32);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::hover());
            form::face(ui.painter(), r.left_center() + vec2(20., 0.), 20., &name, None);
            let shown = if person["peerId"] == self.peer { format!("{name} (you)") } else { name };
            let away = person["connected"] == false;
            let notes = [
                (person["host"] == true).then_some("Host"),
                away.then_some("Reconnecting…"),
                person["player"].as_str().filter(|_| !away),
            ];
            let note = notes.into_iter().flatten().collect::<Vec<_>>().join(" · ");
            let p = ui.painter();
            let most = r.width() - 56.;
            let title = cards::lines(p, &shown, fonts::body(16.), Color32::WHITE, most, 1, 0.);
            let note = cards::lines(p, &note, fonts::body(14.), palette::MUTED, most, 1, 0.);
            let top = r.center().y - (title.size().y + note.size().y) / 2.;
            let below = top + title.size().y;
            p.galley(pos2(r.left() + 56., top), title, Color32::WHITE);
            p.galley(pos2(r.left() + 56., below), note, Color32::WHITE);
        }
        if host {
            let mut everyone = self.snapshot["control"] == "everyone";
            if form::switch(ui, "Everyone can control playback", "", &mut everyone) {
                self.send(json!({"type":"setControl","mode":if everyone{"everyone"}else{"host"}}));
            }
            let mut locked = self.snapshot["locked"] == true;
            if form::switch(ui, "Lock the room", "Nobody new can join.", &mut locked) {
                self.send(json!({"type":"lock","locked":locked}));
            }
        }
        self.trouble(ui);
        ui.add_space(12.);
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
        ui.painter().hline(line.x_range(), line.center().y, Stroke::new(1., palette::OUTLINE));
        ui.add_space(12.);
        if buttons::text(ui, Some(icons::LOGOUT), "Leave", palette::accent()).clicked() {
            self.leave();
        }
    }

    fn receive(&mut self) -> Option<RoomMedia> {
        let mut open = None;
        while let Some(link) = &mut self.link {
            let event = match link.events.try_recv() {
                Ok(event) => event,
                Err(TryRecvError::Empty) => break,
                // The worker always says why it ends, unless it crashed.
                Err(TryRecvError::Disconnected) => Event::Failed(transport::OFFLINE),
            };
            let (mut msg, clock) = match event {
                Event::Failed(m) => {
                    self.leave();
                    self.message = Some(m);
                    return None;
                }
                Event::Reconnecting => {
                    self.reconnecting = true;
                    self.previous = None;
                    continue;
                }
                Event::ClockUpdate(clock) => {
                    self.clock = Some(clock);
                    continue;
                }
                Event::Message(msg, clock) => (msg, clock),
            };
            self.clock = Some(clock);
            let snapshot = match msg["type"].as_str() {
                Some("joined") => {
                    self.peer = msg["you"]["peerId"].as_str().unwrap_or_default().into();
                    self.last_status = None;
                    self.reconnecting = false;
                    self.previous = None;
                    self.settling = None;
                    if self.shared.as_deref() != msg["media"]["ext"]["app.couchmates"]["stream"].as_str() {
                        self.shared = None;
                    }
                    msg["room"].take()
                }
                Some("room") => {
                    if msg["rev"].as_u64() <= self.snapshot["rev"].as_u64() {
                        continue;
                    }
                    msg.clone()
                }
                Some("error") => {
                    self.message = Some(transport::error(&msg["code"]));
                    continue;
                }
                _ => continue,
            };
            if snapshot["epoch"] != self.snapshot["epoch"]
                || (msg["type"] == "joined" && msg["media"] != self.descriptor)
            {
                self.descriptor = msg["media"].clone();
                self.follow = follow::Follow::default();
                self.commanded_speed = None;
                self.previous = None;
                self.settling = None;
                self.accepted = false;
                self.mismatch = false;
                self.duration = msg["media"]["durationMs"].as_u64().unwrap_or(0).min(604800000);
                self.media = RoomMedia::parse(&msg["media"]);
                self.unavailable = self.duration > 0 && self.media.is_none();
                if self.media.is_none() {
                    self.shared = None;
                }
                open = self.media.clone().filter(|m| self.shared.as_ref() != Some(&m.stream_id));
                self.pending = open.is_some();
            }
            if self.snapshot["holdRev"] != snapshot["holdRev"] || self.snapshot["phase"] != snapshot["phase"] {
                self.settling = None;
                self.previous = None;
            }
            self.snapshot = snapshot;
        }
        open
    }

    fn status(&mut self, state: &str, matching: Value) {
        let mut status =
            json!({"type":"status","epoch":self.snapshot["epoch"],"player":state,"match":matching,"offsetMs":0});
        if let Some(hold) = self.snapshot.get("holdRev") {
            status["holdRev"] = hold.clone();
        }
        if self.last_status.as_ref().is_some_and(|(at, old)| old == &status && at.elapsed() < Duration::from_secs(10)) {
            return;
        }
        self.send(status.clone());
        self.last_status = Some((Instant::now(), status));
    }

    pub fn tick(&mut self, ctx: &egui::Context, active: Option<Active>) -> Option<RoomMedia> {
        self.link.as_ref()?;
        let open = self.receive();
        let clock = self.clock?;
        ctx.request_repaint_after(Duration::from_millis(if active.is_some() { 100 } else { 1000 }));
        let Some(Active { item, video, size, resume, player }) = active else {
            self.previous = None;
            self.follow = follow::Follow::default();
            if !self.reconnecting && self.shared.take().is_some() && self.host() {
                self.send(json!({"type":"clearMedia"}));
            }
            if self.unavailable {
                self.status("idle", json!({"state":"unavailable"}));
            } else if self.pending {
                self.status("loading", json!({"state":"searching"}));
            } else {
                self.status("idle", Value::Null);
            }
            return open;
        };
        let Some(position) = player.position() else {
            self.status("loading", Value::Null);
            return open;
        };
        let Some(duration) = player.duration().filter(|d| *d > 0.) else {
            self.status("loading", Value::Null);
            return open;
        };
        let ms = (duration * 1000.).round() as u64;
        let matches = self.media.as_ref().is_some_and(|m| m.id == item.id && m.stream_id == video.id);
        if !matches {
            if !self.reconnecting && self.host() && !self.pending && self.shared.as_ref() != Some(&video.id) {
                let media = RoomMedia {
                    kind: item.kind.clone(),
                    id: item.id.clone(),
                    stream_id: video.id.clone(),
                    title: item.name.clone(),
                    size,
                };
                if let Some(descriptor) = media.descriptor(&video.title, ms) {
                    // Everyone starts where the host goes on, not at the beginning.
                    let position = resume.filter(|at| *at < duration).unwrap_or(position);
                    self.send(json!({"type":"setMedia","media":descriptor,"positionMs":(position*1000.) as u64,"autoplay":!player.paused()}));
                    self.shared = Some(video.id.clone());
                } else {
                    self.message = Some("This title cannot be shared.");
                }
            }
            self.status("loading", json!({"state":"searching"}));
            return open;
        }
        self.pending = false;
        self.unavailable = false;
        self.mismatch = ms.abs_diff(self.duration) > 1500;
        if self.mismatch && !self.accepted {
            if !player.paused() {
                player.set_paused(true);
            }
            self.status("loading", json!({"state":"searching"}));
            return None;
        }
        let (goal, pause, rate) = target(&self.snapshot, clock.now(), self.duration);
        let paused = player.paused();
        let speed = player.speed();
        let now = Instant::now();
        let previous = self.previous.replace((now, position, paused, speed));
        let correcting = self.settling.is_some_and(|at| now < at);
        let plan = self.follow.step(now, (goal, pause, rate), position, paused, duration);
        if self.snapshot["phase"] == "playing" && pause {
            let delay = self.snapshot["atMs"].as_u64().unwrap_or_default().saturating_sub(clock.now());
            ctx.request_repaint_after(Duration::from_millis(delay));
        }
        if !correcting {
            let mut acted = false;
            if let Some((when, old, was_paused, was_speed)) = previous
                && !self.reconnecting
                && (self.host() || self.snapshot["control"] == "everyone")
            {
                let expected = old + if was_paused { 0. } else { when.elapsed().as_secs_f64() * was_speed };
                if paused != was_paused && pause != paused {
                    self.send(if paused {
                        json!({"type":"pause","positionMs":(position*1000.) as u64})
                    } else {
                        json!({"type":"play"})
                    });
                    acted = true;
                } else if (position - expected).abs() > 1.2
                    && (position - goal).abs() > 1.
                    && (position - old).abs() > 1.
                {
                    self.send(json!({"type":"seek","positionMs":(position*1000.) as u64}));
                    acted = true;
                } else if (speed - was_speed).abs() > 0.001
                    && (speed - rate).abs() > 0.001
                    && self.commanded_speed.is_none_or(|s| (speed - s).abs() > 0.001)
                {
                    self.send(json!({"type":"rate","rate":speed.clamp(0.5,2.)}));
                    acted = true;
                }
            }
            if acted {
                self.follow = follow::Follow::default();
                self.settling = Some(now + Duration::from_millis(450));
            } else {
                if plan.pause && !paused {
                    player.set_paused(true);
                }
                if (speed - plan.speed).abs() > 0.001 {
                    self.commanded_speed = Some(plan.speed);
                    player.set_speed(plan.speed);
                }
                if let Some(target) = plan.seek {
                    player.seek_to(target);
                }
                if !plan.pause && paused {
                    player.set_paused(false);
                }
                if paused != plan.pause || plan.seek.is_some() {
                    self.previous = None;
                }
            }
        }
        self.status(
            plan.status,
            json!({"state":if self.mismatch{"mismatched"}else{"matched"},"deltaMs":ms as i64-self.duration as i64}),
        );
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identifiers_only() {
        let m = RoomMedia {
            kind: "series".into(),
            id: "tt123".into(),
            stream_id: "tt123:2:5".into(),
            title: "Show".into(),
            size: Some(734003200),
        };
        let mut descriptor = m.descriptor("Fifth", 90000).unwrap();
        assert_eq!(descriptor["episode"], 5);
        assert_eq!(RoomMedia::parse(&descriptor), Some(m.clone()));
        assert_eq!(descriptor["file"], json!({"sizeBytes":734003200}));
        descriptor["ext"] = Value::Null;
        assert_eq!(RoomMedia::parse(&descriptor), Some(m));
        descriptor["series"]["ids"]["imdb"] = "https://test.invalid/".into();
        assert_eq!(RoomMedia::parse(&descriptor), None);
        assert_eq!(normalize("k7m–q2x").as_deref(), Some("K7MQ2X"));
        assert_eq!(normalize("K7M0OI"), None);
    }
    #[test]
    fn future_release_waits_and_running_time_is_capped() {
        let mut snapshot = json!({"positionMs":1250,"atMs":500,"phase":"playing","rate":1.5});
        assert_eq!(target(&snapshot, 400, 5000), (1.25, true, 1.5));
        assert_eq!(target(&snapshot, 1500, 5000), (2.75, false, 1.5));
        assert_eq!(target(&snapshot, 5000, 5000), (5., false, 1.5));
        snapshot["phase"] = "waiting".into();
        assert_eq!(target(&snapshot, 5000, 5000), (1.25, true, 1.5));
    }
}
