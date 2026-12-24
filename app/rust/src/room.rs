//! Open Watch Party v1, following https://github.com/edde746/openwatchparty/blob/main/spec/SPEC.md.
//! The relay sees catalog identifiers only. Every guest resolves their own playable stream.
mod discovery;
mod follow;
#[cfg(test)]
mod relay_tests;
mod transport;
use crate::{
    catalog::{Item, Video},
    player::Player,
};
use couchmates_core::api::AppConfig;
use eframe::egui::{self, Color32, RichText, Ui};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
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
        media["ext"] = json!({"app.couchmates":{"type":self.kind,"id":self.id,"stream":self.stream_id}});
        Some(media)
    }
}

#[derive(Default)]
pub struct Room {
    typed: String,
    link: Option<Link>,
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

impl Room {
    pub fn code(&self) -> Option<&str> {
        self.snapshot["code"].as_str()
    }
    pub fn current_media(&self) -> Option<&RoomMedia> {
        self.media.as_ref()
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
        match transport::connect(
            ctx.clone(),
            config.watch_relay.as_deref(),
            if name.is_empty() { "Couchmate" } else { &name },
            code,
        ) {
            Ok(link) => {
                self.link = Some(link);
                self.message = None;
            }
            Err(e) => self.message = Some(e),
        }
    }

    pub fn panel(&mut self, ui: &mut Ui, config: &AppConfig) {
        const GOLD: Color32 = crate::palette::ACCENT;
        ui.scope(|ui| {
            ui.visuals_mut().widgets.inactive.corner_radius = egui::CornerRadius::ZERO;
            ui.heading("Watch together");
            ui.add_space(8.);
            if let Some(code) = self.code().and_then(normalize) {
                let formatted = format!("{}-{}", &code[..3], &code[3..]);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&formatted).monospace().size(24.).color(GOLD));
                    if ui.button("Copy code").clicked() {
                        ui.ctx().copy_text(formatted);
                    }
                });
                if self.reconnecting {
                    ui.spinner();
                    ui.label("Reconnecting…");
                }
                if let Some(media) = &self.media {
                    ui.strong(&media.title);
                    ui.label(match self.snapshot["phase"].as_str() {
                        Some("waiting") => "Waiting for everyone",
                        Some("playing") => "Playing",
                        _ => "Paused",
                    });
                } else if self.host() {
                    ui.label("Play a title to share it with everyone.");
                } else {
                    ui.label("Waiting for the host to choose a title.");
                }
                if self.mismatch && !self.accepted {
                    ui.colored_label(GOLD, "Your version has a different duration.");
                    if ui.button("Sync this version").clicked() {
                        self.accepted = true;
                    }
                }
                if self.unavailable {
                    ui.label("Couldn’t find this version in your library.");
                }
                ui.separator();
                if let Some(people) = self.snapshot["participants"].as_array() {
                    for p in people {
                        ui.horizontal(|ui| {
                            ui.label(clean(p["name"].as_str().unwrap_or_default(), 32));
                            if p["peerId"] == self.peer {
                                ui.small("You");
                            }
                            if p["host"] == true {
                                ui.colored_label(GOLD, "Host");
                            }
                            ui.weak(if p["connected"] == false {
                                "Offline"
                            } else {
                                p["player"].as_str().unwrap_or("")
                            });
                        });
                    }
                }
                if self.host() {
                    let mut everyone = self.snapshot["control"] == "everyone";
                    if ui.checkbox(&mut everyone, "Everyone can control playback").changed() {
                        self.send(json!({"type":"setControl","mode":if everyone{"everyone"}else{"host"}}));
                    }
                    let mut locked = self.snapshot["locked"] == true;
                    if ui.checkbox(&mut locked, "Lock room").changed() {
                        self.send(json!({"type":"lock","locked":locked}));
                    }
                }
                if ui.button("Leave room").clicked() {
                    self.leave();
                }
            } else if self.link.is_some() {
                ui.spinner();
                ui.label("Connecting…");
                if ui.button("Cancel").clicked() {
                    self.leave();
                }
            } else {
                ui.label("Start a room and share the code with friends.");
                if ui
                    .add(
                        egui::Button::new(RichText::new("Create room").strong().color(Color32::from_rgb(16, 19, 26)))
                            .fill(GOLD)
                            .corner_radius(0),
                    )
                    .clicked()
                {
                    self.begin(ui, config, false);
                }
                ui.add_space(10.);
                ui.separator();
                ui.label("Join with a room code");
                let input = ui.add(egui::TextEdit::singleline(&mut self.typed).char_limit(32).hint_text("K7M-Q2X"));
                if ui.button("Join room").clicked()
                    || (input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    self.begin(ui, config, true);
                }
            }
            if let Some(m) = self.message {
                ui.colored_label(GOLD, m);
            }
        });
    }

    fn receive(&mut self) -> Option<RoomMedia> {
        let mut open = None;
        while let Some(event) = self.link.as_mut().and_then(|l| l.events.try_recv().ok()) {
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

    pub fn tick(&mut self, ctx: &egui::Context, active: Option<(&Item, &Video, &mut Player)>) -> Option<RoomMedia> {
        self.link.as_ref()?;
        let open = self.receive();
        let clock = self.clock?;
        ctx.request_repaint_after(Duration::from_millis(if active.is_some() { 100 } else { 1000 }));
        let Some((item, video, player)) = active else {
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
                };
                if let Some(descriptor) = media.descriptor(&video.title, ms) {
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
        };
        let mut descriptor = m.descriptor("Fifth", 90000).unwrap();
        assert_eq!(descriptor["episode"], 5);
        assert_eq!(RoomMedia::parse(&descriptor), Some(m.clone()));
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
