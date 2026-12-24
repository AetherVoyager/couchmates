// A release build opens no console window beside the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use couchmates_core::api::{AppConfig, NowWatching, PresenceUpdate, ScrobbleRequest};
use couchmates_desktop::{
    art::Art,
    catalog::{self, Item, Row, Stream, Video},
    community::Community,
    fonts, form,
    friends::Friends,
    history::History,
    hub::Hub,
    motion, palette,
    player::Player,
    requests::{self, Requests},
    room::Room,
    storage::Store,
    toasts, transport,
    voice::Voice,
    work::Job,
};
use eframe::egui::{self, Color32, RichText, ScrollArea, Ui, UiBuilder, vec2};
use std::time::Duration;

mod bar;
mod design;
mod details;
mod home;
mod library;
mod login;
#[cfg(any(test, windows))]
mod media_keys;
mod search;
#[cfg(any(all(windows, target_arch = "x86_64"), test))]
mod updates;
/// The settings pages, by the group they are listed under.
const SETTINGS: [(&str, &[&str]); 2] = [
    ("Account", &["Profile", "Password and devices", "Trackers"]),
    ("This app", &["Appearance", "Playback", "Subtitles and audio", "Voice chat", "Friends", "About"]),
];

fn main() -> eframe::Result {
    couchmates_desktop::updater::mark_running();
    let runtime = tokio::runtime::Runtime::new().expect("start desktop workers");
    let _guard = runtime.enter();
    let options = eframe::NativeOptions {
        #[cfg(windows)]
        event_loop_builder: Some(media_keys::hook()),
        viewport: egui::ViewportBuilder::default().with_inner_size([1280., 800.]).with_min_inner_size([480., 460.]),
        ..Default::default()
    };
    eframe::run_native(
        "Couchmates",
        options,
        Box::new(|cc| {
            couchmates_desktop::player::install_graphics(cc);
            fonts::install(&cc.egui_ctx);
            design::theme(&cc.egui_ctx);
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            Ok(Box::new(Desktop::launch(&cc.egui_ctx)))
        }),
    )
}

/// The page under a title's own page.
#[derive(Clone, PartialEq, Default, Debug)]
enum Page {
    #[default]
    Home,
    Search,
    MyList,
    Requests,
    /// One catalog, by its row's title.
    Library(String),
    /// One of `SETTINGS`.
    Settings(&'static str),
}

/// The version and tracks picked before playing. A track left to the settings
/// is None; subtitle 0 is none at all.
struct Choice {
    stream: Stream,
    audio: Option<u32>,
    subtitle: Option<u32>,
}

/// A video whose versions are on their way, and then the versions to pick from.
struct Opening {
    item: Item,
    video: Video,
    videos: Vec<Video>,
    /// Go on with the first version, as the next episode does.
    first: bool,
    streams: Job<Result<Vec<Stream>, String>>,
    choices: Vec<Stream>,
}

struct Playing {
    overlay: transport::Overlay,
    item: Item,
    video: Video,
    /// The show's episodes, to go on with the next one.
    videos: Vec<Video>,
    player: Player,
    resume: Option<f64>,
    last_sample: Option<std::time::Instant>,
    last_save: std::time::Instant,
    tracking: Option<tokio::sync::watch::Sender<ScrobbleRequest>>,
    ducked: Option<f64>,
}

type SignedIn = (Hub, Box<AppConfig>);
type Browsed = (Option<Box<AppConfig>>, Vec<Row>);

#[derive(Default)]
struct Desktop {
    sign_in: login::SignIn,
    /// When the check of a saved sign-in began, until its answer arrives.
    restoring: Option<std::time::Instant>,
    /// Signing in, or checking a saved sign-in.
    task: Job<Result<SignedIn, String>>,
    /// Why signing in failed.
    error: Option<String>,
    session: Option<SignedIn>,
    #[cfg(any(all(windows, target_arch = "x86_64"), test))]
    updates: updates::Updates,

    page: Page,
    /// The pages before this one, for Back.
    trail: Vec<Page>,
    /// Counts page changes, so each one starts at its top and slides in.
    visit: u64,
    /// The page has scrolled under the menu bar.
    scrolled: bool,
    drawer: bool,
    /// The page's background, on its way to the colour it should have.
    shade: Color32,
    /// The height the menu bar takes from the top of pages.
    top: f32,

    rows: Vec<Row>,
    browsing: Job<Result<Browsed, String>>,
    browse_error: Option<String>,
    featured: home::Featured,
    library: library::Library,
    search: search::Search,
    details: Option<details::Details>,
    credits: catalog::CreditPanel,
    /// Fresh details for saved and watched titles, which are kept by id only.
    restored: Job<Vec<Item>>,

    saved: Vec<Item>,
    history: History<Item>,
    store: Option<Store>,
    preferences: couchmates_desktop::preferences::Preferences,
    art: Art,
    community: Community,
    friends: Friends,
    requests: Requests,
    voice: Voice,
    room: Room,
    party_panel: bool,
    voice_code: Option<String>,
    guest: Job<GuestResult>,
    opening: Option<Opening>,
    playing: Option<Playing>,
}

impl Desktop {
    fn launch(_ctx: &egui::Context) -> Self {
        #[cfg(not(windows))]
        {
            Self::default()
        }
        #[cfg(windows)]
        {
            let mut app = Self::default();
            match Hub::remembered() {
                Ok(Some((address, hub))) => {
                    app.sign_in.address = address;
                    app.restoring = Some(std::time::Instant::now());
                    app.task = Job::new(_ctx, async move {
                        match hub.config().await {
                            Ok(config) => Ok((hub, Box::new(config))),
                            Err(error) => {
                                if hub.revoked() {
                                    Hub::forget()?;
                                }
                                Err(error)
                            }
                        }
                    });
                }
                Ok(None) => {}
                Err(error) => app.error = Some(error),
            }
            app
        }
    }

    /// Sign in with what the form holds.
    fn submit(&mut self, ctx: &egui::Context) {
        let form = &mut self.sign_in;
        self.error = None;
        let missing = [
            (form.address.trim().is_empty(), "Enter the Hub address."),
            (form.username.trim().is_empty(), "Enter your username."),
            (form.password.is_empty(), "Enter your password."),
        ];
        if let Some((_, text)) = missing.into_iter().find(|(empty, _)| *empty) {
            self.error = Some(text.into());
            return;
        }
        let (address, username, password) =
            (form.address.clone(), form.username.trim().to_owned(), std::mem::take(&mut form.password));
        self.task = Job::new(ctx, async move {
            let hub = Hub::login(&address, &username, &password).await?;
            drop(password);
            match hub.config().await {
                Ok(config) => Ok((hub, Box::new(config))),
                Err(e) => {
                    let _ = hub.logout().await;
                    Err(e)
                }
            }
        });
    }

    fn receive(&mut self, ctx: &egui::Context) {
        match self.task.take() {
            Some(Ok((hub, config))) => {
                self.restoring = None;
                self.signed_in(ctx, hub, config);
            }
            Some(Err(error)) => {
                self.restoring = None;
                self.error = Some(error);
            }
            None if self.restoring.is_some() && !self.task.busy() => self.restoring = None,
            None => {}
        }
        match self.browsing.take() {
            Some(Ok((config, rows))) => {
                if let (Some(config), Some(session)) = (config, &mut self.session) {
                    session.1 = config;
                }
                self.browse_error = None;
                self.featured = home::Featured::pick(rows.iter().flat_map(|r| &r.items));
                self.rows = rows;
                let known: Vec<Item> = self.rows.iter().flat_map(|r| &r.items).cloned().collect();
                self.renew(&known);
                self.restore(ctx);
            }
            Some(Err(error)) if self.rows.is_empty() => self.browse_error = Some(error),
            Some(Err(error)) => toasts::error(ctx, error),
            None => {}
        }
        if let Some(items) = self.restored.take() {
            self.renew(&items);
        }
        let Some(opening) = &mut self.opening else { return };
        match opening.streams.take() {
            Some(Err(error)) => {
                toasts::error(ctx, error);
                self.opening = None;
            }
            Some(Ok(streams)) if streams.len() == 1 || opening.first => {
                let Some(Opening { item, video, videos, .. }) = self.opening.take() else { return };
                if let Some(stream) = streams.into_iter().next() {
                    let resume = self.resume_point(&video);
                    self.play(item, video, videos, &Choice { stream, audio: None, subtitle: None }, resume);
                }
            }
            Some(Ok(streams)) => opening.choices = streams,
            None => {}
        }
    }

    fn signed_in(&mut self, ctx: &egui::Context, hub: Hub, config: Box<AppConfig>) {
        #[cfg(windows)]
        if let Err(error) = if self.sign_in.remember { hub.remember() } else { Hub::forget() } {
            toasts::show(ctx, error);
        }
        match Store::open(&self.sign_in.address, &config) {
            Ok((store, saved, history)) => {
                self.requests.remember(store.alerts_path());
                self.preferences = store.preferences.clone();
                self.store = Some(store);
                self.saved = saved;
                self.history = history;
            }
            Err(e) => toasts::error(ctx, e),
        }
        self.restyle(ctx);
        #[cfg(any(all(windows, target_arch = "x86_64"), test))]
        if self.preferences.auto_update {
            self.updates.start(ctx);
        }
        let known = config.clone();
        self.session = Some((hub, config));
        self.visit += 1;
        self.browsing = Job::new(ctx, async move { Ok((None, catalog::home(&known).await?)) });
    }

    /// Use the chosen colours from now on.
    fn restyle(&self, ctx: &egui::Context) {
        palette::choose(self.preferences.accent, self.preferences.black);
        design::theme(ctx);
    }

    /// Load the Hub's settings and every row again.
    fn refresh(&mut self, ctx: &egui::Context) {
        let Some((hub, _)) = &self.session else { return };
        let hub = hub.clone();
        self.browsing = Job::new(ctx, async move {
            let config = hub.config().await?;
            let rows = catalog::home(&config).await?;
            Ok((Some(Box::new(config)), rows))
        });
    }

    /// Put fresher details in place of what My list and the history know.
    fn renew(&mut self, known: &[Item]) {
        for item in self.saved.iter_mut().chain(self.history.items_mut()) {
            if let Some(fresh) = known.iter().find(|k| k.kind == item.kind && k.id == item.id) {
                *item = fresh.clone();
            }
        }
    }

    /// Saved titles are kept without their artwork, whose addresses may hold
    /// access tokens. Fetch it again for the ones the shelves will show.
    fn restore(&mut self, ctx: &egui::Context) {
        let watched = self.history.continuing().map(|c| c.item).take(20);
        let bare: Vec<Item> = watched.chain(&self.saved).filter(|i| i.poster.is_none()).take(80).cloned().collect();
        if bare.is_empty() {
            return;
        }
        self.restored = Job::new(ctx, async move {
            let mut found = Vec::new();
            for group in bare.chunks(6) {
                let mut work = tokio::task::JoinSet::new();
                for item in group {
                    let item = item.clone();
                    work.spawn(async move { item.look_up().await.ok().map(|l| l.item) });
                }
                while let Some(answer) = work.join_next().await {
                    found.extend(answer.ok().flatten());
                }
            }
            found
        });
    }

    fn persist(&mut self) {
        if let Some(store) = &mut self.store {
            store.preferences = self.preferences.clone();
            if let Err(e) = store.save(&self.saved, &self.history) {
                self.error = Some(e);
            }
        }
    }

    fn logout(&mut self, ctx: &egui::Context, expired: bool) {
        self.stop();
        toasts::clear(ctx);
        if let Some((hub, _)) = self.session.take()
            && !expired
        {
            tokio::spawn(async move {
                let _ = hub.presence(&PresenceUpdate { watching: None, leaving: true }).await;
                let _ = hub.logout().await;
            });
        }
        let form = &mut self.sign_in;
        *self = Self {
            sign_in: login::SignIn {
                address: std::mem::take(&mut form.address),
                username: std::mem::take(&mut form.username),
                ..Default::default()
            },
            // An update already downloading or waiting outlives the account.
            #[cfg(any(all(windows, target_arch = "x86_64"), test))]
            updates: std::mem::take(&mut self.updates),
            ..Default::default()
        };
        self.restyle(ctx);
        #[cfg(windows)]
        if let Err(error) = Hub::forget() {
            self.error = Some(error);
            return;
        }
        if expired {
            self.error = Some("This device was signed out. Sign in again.".into());
        }
    }

    // --- finding the way ------------------------------------------------------

    fn go(&mut self, ctx: &egui::Context, page: Page) {
        self.details = None;
        if page == self.page {
            return;
        }
        // The pages of Settings are one stop on the way back.
        let within = matches!((&page, &self.page), (Page::Settings(_), Page::Settings(_)));
        if page == Page::Home {
            self.trail.clear();
        } else if !within {
            self.trail.push(self.page.clone());
            if self.trail.len() > 30 {
                self.trail.remove(0);
            }
        }
        self.show(ctx, page);
    }

    fn show(&mut self, ctx: &egui::Context, page: Page) {
        if let Page::Library(title) = &page {
            self.library = library::Library::new(self.rows.iter().find(|r| r.title == *title));
        }
        self.search.focus = page == Page::Search;
        self.page = page;
        self.scrolled = false;
        self.visit += 1;
        ctx.request_repaint();
    }

    fn back(&mut self, ctx: &egui::Context) {
        ctx.request_repaint();
        if self.details.take().is_some() || self.page == Page::Home {
            return;
        }
        let page = self.trail.pop().unwrap_or_default();
        self.show(ctx, page);
    }

    /// Open a title's page.
    fn open(&mut self, ctx: &egui::Context, item: Item) {
        self.details = Some(details::Details::new(ctx, item));
    }

    // --- watching ---------------------------------------------------------------

    /// The episode to go on with: the one in progress, or the one after the
    /// last finished one. None when nothing was watched, or all of it.
    fn up_next<'a>(&self, item: &Item, videos: &'a [Video]) -> Option<&'a Video> {
        let (last, finished) = self.history.latest(&item.id)?;
        let at = videos.iter().position(|v| v.id == last)?;
        if finished && item.kind == "series" {
            return videos.get(at + 1).filter(|v| v.season != Some(0));
        }
        videos.get(at)
    }

    fn resume_point(&self, video: &Video) -> Option<f64> {
        self.history.resume(&video.id).filter(|_| self.preferences.resume)
    }

    /// Play a video: at once with the picked version, otherwise as soon as its
    /// versions are known, asking when there are several.
    fn play_video(
        &mut self,
        ctx: &egui::Context,
        item: Item,
        video: Video,
        videos: Vec<Video>,
        choice: Option<Choice>,
    ) {
        if let Some(choice) = choice {
            let resume = self.resume_point(&video);
            self.play(item, video, videos, &choice, resume);
            return;
        }
        self.prepare(ctx, item, video, videos, false);
    }

    fn prepare(&mut self, ctx: &egui::Context, item: Item, video: Video, videos: Vec<Video>, first: bool) {
        let wanted = video.clone();
        let streams = Job::new(ctx, async move { wanted.streams().await });
        self.opening = Some(Opening { item, video, videos, first, streams, choices: Vec::new() });
    }

    /// Remember videos as watched or not, here and on the linked trackers.
    /// `season` says they are all of that season, or with none all of the show.
    fn mark(&mut self, item: &Item, videos: &[Video], season: Option<u64>, watched: bool) {
        for video in videos {
            if watched {
                self.history.save(&item.id, &video.id, item.clone(), 1., 1.);
                self.history.label(&video.id, &video.label());
            } else {
                self.history.forget(&video.id);
            }
        }
        self.persist();
        let Some(first) = videos.first() else { return };
        let Some(mut report) = report_for(item, first) else { return };
        report.action = if watched { "watched" } else { "unwatched" }.into();
        report.progress = if watched { 100. } else { 0. };
        if item.kind == "series" && (season.is_some() || videos.len() > 1) {
            report.kind = "show".into();
            report.season = season.and_then(|s| u32::try_from(s).ok());
            report.episode = None;
        }
        let hub = self.session.as_ref().unwrap().0.clone();
        tokio::spawn(async move {
            let _ = hub.scrobble(&report).await;
        });
    }

    /// The settings list beside the page it opened. Narrow windows put the
    /// list above the page.
    fn settings(&mut self, ui: &mut Ui, current: &'static str) {
        const LIST: f32 = 210.;
        let ctx = ui.ctx().clone();
        let mut target: Option<&'static str> = None;
        if ui.available_width() < 740. {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4., 4.);
                for page in SETTINGS.iter().flat_map(|(_, pages)| *pages) {
                    let font = egui::FontId::proportional(15.);
                    let text = ui.painter().layout_no_wrap((*page).into(), font, Color32::WHITE);
                    if form::entry(ui, page, current == *page, text.size().x + 24.) {
                        target = Some(*page);
                    }
                }
            });
            ui.add_space(20.);
            self.settings_page(ui, current);
        } else {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(LIST);
                    ui.spacing_mut().item_spacing.y = 2.;
                    for (group, pages) in SETTINGS {
                        ui.add_space(8.);
                        ui.horizontal(|ui| {
                            ui.add_space(12.);
                            ui.label(RichText::new(group).size(13.5).color(palette::FAINT));
                        });
                        ui.add_space(4.);
                        for page in pages {
                            if form::entry(ui, page, current == *page, LIST) {
                                target = Some(*page);
                            }
                        }
                        ui.add_space(14.);
                    }
                    if form::entry(ui, "Sign out", false, LIST) {
                        target = Some("Sign out");
                    }
                });
                ui.add_space(44.);
                ui.vertical(|ui| {
                    ui.set_max_width(ui.available_width().min(form::WIDTH));
                    self.settings_page(ui, current);
                });
            });
        }
        if let Some(page) = target {
            if page == "Sign out" {
                self.logout(&ctx, false);
            } else {
                self.go(&ctx, Page::Settings(page));
            }
        }
    }

    fn settings_page(&mut self, ui: &mut Ui, page: &'static str) {
        let (hub, _) = self.session.as_ref().unwrap();
        if SETTINGS[0].1.contains(&page) {
            self.community.show(ui, hub, page);
            return;
        }
        form::title(ui, page);
        ui.add_space(8.);
        ui.spacing_mut().item_spacing.y = 0.;
        let mut changed = false;
        #[cfg(any(all(windows, target_arch = "x86_64"), test))]
        if page == "About" {
            changed = self.updates.settings(ui, &mut self.preferences.auto_update);
        }
        changed |= self.preferences.show(ui, page);
        if changed {
            self.restyle(ui.ctx());
            self.persist();
        }
    }

    fn play(&mut self, item: Item, video: Video, videos: Vec<Video>, choice: &Choice, resume: Option<f64>) {
        self.stop();
        match Player::open_stream(&choice.stream) {
            Ok(mut player) => {
                let mut prefs = self.preferences.clone();
                prefs.normalize();
                player.set_volume(prefs.volume as f64);
                if prefs.smooth_motion {
                    player.smooth_motion(true);
                }
                player.preferences(&prefs.audio, &prefs.subtitles, prefs.scale as f64 / 100.);
                player.choose_tracks(choice.audio, choice.subtitle);
                let tracking =
                    report_for(&item, &video).map(|report| track(self.session.as_ref().unwrap().0.clone(), report));
                #[cfg(windows)]
                media_keys::active(true);
                self.playing = Some(Playing {
                    overlay: Default::default(),
                    item,
                    video,
                    videos,
                    player,
                    resume,
                    last_sample: None,
                    last_save: std::time::Instant::now(),
                    tracking,
                    ducked: None,
                });
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }
    fn stop(&mut self) {
        if let Some(mut p) = self.playing.take() {
            #[cfg(windows)]
            media_keys::active(false);
            if let (Some(pos), Some(total)) = (p.player.position(), p.player.duration())
                && pos > 0.
                && p.resume.is_none()
            {
                self.history.save(&p.item.id, &p.video.id, p.item.clone(), pos, total);
                self.history.label(&p.video.id, &p.video.label());
            }
            if self.preferences.remember_volume && p.last_sample.is_some() {
                self.preferences.volume = p.ducked.unwrap_or_else(|| p.player.volume()).round().clamp(0., 100.) as u8;
            }
            if let Some(tx) = p.tracking {
                tx.send_modify(|r| r.action = "stop".into());
            }
            if p.player.failed() {
                self.error = Some("Playback failed. Try a different version.".into());
            }
            self.persist();
            // Native decoders and the software GL driver use multiple glibc arenas.
            // Return free pages once, only after the renderer and overlays are gone.
            #[cfg(all(target_os = "linux", target_env = "gnu"))]
            {
                drop(p.player);
                drop(p.overlay);
                // SAFETY: malloc_trim has no pointer arguments and is MT-safe.
                unsafe {
                    libc::malloc_trim(0);
                }
            }
        }
    }
    fn playback(&mut self, ui: &mut Ui) {
        let Some(p) = self.playing.as_mut() else { return };
        let numbers = episode(&p.video);
        let imdb = p.item.id.starts_with("tt").then(|| p.item.id.clone());
        let request = couchmates_core::api::SubtitleSearchRequest {
            query: imdb.is_none().then(|| p.item.name.clone()),
            imdb,
            season: numbers.map(|n| n.0),
            episode: numbers.map(|n| n.1),
            hash: None,
            languages: self
                .preferences
                .subtitles
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect(),
        };
        #[cfg(windows)]
        let key = media_keys::take();
        #[cfg(windows)]
        match key {
            Some(media_keys::Action::Stop) => {
                self.stop();
                return;
            }
            Some(media_keys::Action::PlayPause) => p.player.toggle_pause(),
            Some(media_keys::Action::Previous) => p.player.seek_to(0.),
            _ => {}
        }
        let next = (p.item.kind == "series" && self.room.code().is_none())
            .then(|| p.videos.windows(2).find(|v| v[0].id == p.video.id && v[1].season != Some(0)))
            .flatten()
            .map(|pair| pair[1].clone());
        p.overlay.next = next.is_some();
        let stop = transport::show(
            ui,
            &mut p.player,
            &mut p.overlay,
            &mut self.preferences.autoplay,
            &p.video.title,
            &self.session.as_ref().unwrap().0,
            request,
        );
        let manual_next = p.overlay.take_next();
        #[cfg(windows)]
        let manual_next = manual_next || key == Some(media_keys::Action::Next);
        if let Some(video) = next
            && (manual_next
                || (stop
                    && !p.overlay.timer_active()
                    && self.preferences.autoplay
                    && p.player.finished()
                    && !p.player.failed()))
        {
            let (item, videos) = (p.item.clone(), std::mem::take(&mut p.videos));
            self.stop();
            if let Some(details) = &mut self.details {
                details.show_season(video.season);
            }
            self.prepare(ui.ctx(), item, video, videos, true);
            return;
        }
        if self.voice.others_speaking() {
            if p.ducked.is_none() {
                let volume = p.player.volume();
                p.ducked = Some(volume);
                p.player.set_volume(volume * (1. - self.preferences.duck as f64 / 100.));
            }
        } else if let Some(volume) = p.ducked.take() {
            p.player.set_volume(volume);
        }
        if p.last_sample.is_none_or(|t| t.elapsed() >= Duration::from_millis(500))
            && let (Some(pos), Some(total)) = (p.player.position(), p.player.duration())
            && total > 0.
        {
            p.last_sample = Some(std::time::Instant::now());
            if let Some(target) = p.resume.take() {
                if target < total {
                    p.player.seek_to(target);
                }
            } else if pos > 0. {
                self.history.save(&p.item.id, &p.video.id, p.item.clone(), pos, total);
                self.history.label(&p.video.id, &p.video.label());
                if let Some(tx) = &p.tracking {
                    let action = if p.player.paused() { "pause" } else { "start" };
                    tx.send_if_modified(|r| {
                        let changed = r.action != action;
                        r.action = action.into();
                        r.progress = (100. * pos / total).clamp(0., 100.);
                        changed
                    });
                }
            }
        }
        if stop {
            self.stop();
            return;
        }
        if p.last_save.elapsed() >= Duration::from_secs(15) {
            p.last_save = std::time::Instant::now();
            self.persist();
        }
        if self.room.code().is_some() {
            egui::Area::new(egui::Id::unique("party-toggle")).anchor(egui::Align2::RIGHT_TOP, [-16., 16.]).show(
                ui.ctx(),
                |ui| {
                    if ui.button("Watch party").clicked() {
                        self.party_panel = !self.party_panel;
                    }
                },
            );
            if self.party_panel {
                egui::Window::new("Watch together").open(&mut self.party_panel).show(ui.ctx(), |ui| {
                    self.room.panel(ui, &self.session.as_ref().unwrap().1);
                    self.voice.ui(ui);
                });
            }
        }
    }
    /// The friends bubble, over every page and the player.
    fn bubble(&mut self, ctx: &egui::Context) {
        let player = self.playing.as_ref().map(|p| p.overlay.controls());
        if self.friends.show(ctx, &mut self.art, &mut self.preferences, &self.room, player) {
            self.persist();
        }
    }
    fn social(&mut self, ctx: &egui::Context) {
        let (hub, config) = self.session.as_ref().unwrap();
        self.requests.tick(ctx, hub, config);
        let open = self.room.tick(ctx, self.playing.as_mut().map(|p| (&p.item, &p.video, &mut p.player)));
        let code = self.room.code().map(str::to_owned);
        if code != self.voice_code {
            self.guest = Job::default();
            self.voice.leave();
            self.voice_code = code.clone();
            if config.voice.available
                && let Some(c) = code.as_ref()
            {
                self.voice.join(&tokio::runtime::Handle::current(), hub, c);
            }
        }
        let now = self.playing.as_ref().map(|p| NowWatching {
            title: p.item.name.clone(),
            episode: (p.item.kind == "series").then(|| episode_label(&p.video)),
            meta_type: p.item.kind.clone(),
            meta_id: p.item.id.clone(),
            paused: p.player.paused(),
            room: code,
            poster: p.item.poster.clone().filter(|url| url.starts_with("https://")),
            playback: None,
            private: false,
        });
        self.friends.tick(ctx, hub, config, &self.preferences, &mut self.room, now);
        if let Some(media) = open {
            let config = config.clone();
            self.guest = Job::new(ctx, async move {
                let item = Item::lookup(&config, &media.kind, &media.id, &media.title).await?;
                let (item, videos) = item.full_details().await?;
                let video =
                    videos.into_iter().find(|v| v.id == media.stream_id).ok_or("The shared episode is unavailable.")?;
                let stream = video.streams().await?.into_iter().next().ok_or("No matching stream.")?;
                Ok((item, video, stream))
            });
        }
        if self.room.current_media().is_none() {
            self.guest = Job::default();
        }
        match self.guest.take() {
            Some(Ok((item, video, stream))) => {
                self.play(item, video, Vec::new(), &Choice { stream, audio: None, subtitle: None }, None);
                if self.playing.is_none() {
                    self.room.unavailable();
                }
            }
            Some(Err(e)) => {
                toasts::error(ctx, e);
                self.room.unavailable();
            }
            None => {}
        }
    }
}
/// An episode as friends see it, such as "S1 E3 · Pilot".
fn episode_label(video: &Video) -> String {
    let number = episode(video).map(|(s, e)| format!("S{s} E{e}"));
    let title = Some(video.title.clone()).filter(|t| !t.is_empty());
    number.into_iter().chain(title).collect::<Vec<_>>().join(" · ")
}
type GuestResult = Result<(Item, Video, Stream), String>;

fn episode(video: &Video) -> Option<(u32, u32)> {
    let season = u32::try_from(video.season?).ok()?;
    let episode = match video.episode {
        Some(number) => u32::try_from(number).ok()?,
        None => video.id.rsplit_once(':')?.1.parse().ok()?,
    };
    (season > 0 && episode > 0).then_some((season, episode))
}
fn report_for(item: &Item, video: &Video) -> Option<ScrobbleRequest> {
    let digits = item.id.strip_prefix("tt")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let numbers = if item.kind == "series" { Some(episode(video)?) } else { None };
    Some(ScrobbleRequest {
        action: String::new(),
        imdb: item.id.clone(),
        kind: if numbers.is_some() { "episode" } else { "movie" }.into(),
        season: numbers.map(|n| n.0),
        episode: numbers.map(|n| n.1),
        progress: 0.,
    })
}
fn track(hub: Hub, report: ScrobbleRequest) -> tokio::sync::watch::Sender<ScrobbleRequest> {
    let (tx, mut rx) = tokio::sync::watch::channel(report);
    tokio::spawn(async move {
        let mut previous = String::new();
        let mut next = tokio::time::Instant::now();
        while rx.changed().await.is_ok() {
            tokio::time::sleep_until(next).await;
            let report = rx.borrow_and_update().clone();
            if report.action == previous {
                continue;
            }
            previous = report.action.clone();
            next = tokio::time::Instant::now() + Duration::from_secs(20);
            let _ = hub.scrobble(&report).await;
            if previous == "stop" {
                break;
            }
        }
    });
    tx
}

impl eframe::App for Desktop {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.render(ui);
        toasts::draw(ui.ctx());
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.stop();
        if let Some((hub, _)) = &self.session {
            self.friends.leave(hub);
        }
        couchmates_desktop::player::shutdown_graphics();
        #[cfg(any(all(windows, target_arch = "x86_64"), test))]
        self.updates.close(self.preferences.auto_update);
    }
}

impl Desktop {
    fn render(&mut self, ui: &mut Ui) {
        self.receive(ui.ctx());
        if self.session.as_ref().is_some_and(|(h, _)| h.revoked()) {
            self.logout(&ui.ctx().clone(), true);
        }
        if self.session.is_none() {
            ui.painter().rect_filled(ui.max_rect(), 0., palette::background());
            match self.restoring {
                Some(since) => login::opening(ui, since),
                None => self.login(ui),
            }
            return;
        }
        // What went wrong while saving or playing, from anywhere.
        if let Some(error) = self.error.take() {
            toasts::error(ui.ctx(), error);
        }
        self.friends.keys(ui.ctx());
        self.social(ui.ctx());
        self.bubble(ui.ctx());
        if self.playing.is_some() {
            self.playback(ui);
            return;
        }
        // Full screen belongs to the player. It stays on while the next
        // episode is opening, and ends once nothing is about to play.
        if self.opening.is_none() && ui.input(|i| i.viewport().fullscreen == Some(true)) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        self.keys(ui);
        self.pages(ui);
        self.sheets(ui.ctx());
        let ctx = ui.ctx().clone();
        self.requests.show_dialog(&ctx, &self.session.as_ref().unwrap().0, &mut self.art);
        match self.requests.take_open() {
            Some(requests::Open::Title(item)) => self.open(&ctx, item),
            Some(requests::Open::Play(item, videos, video)) => self.play_video(&ctx, item, video, videos, None),
            None => {}
        }
    }

    fn keys(&mut self, ui: &Ui) {
        // Escape closes what is open over the page before it leaves the page.
        let over = egui::Popup::is_any_open(ui.ctx())
            || self.drawer
            || self.party_panel
            || self.opening.is_some()
            || self.requests.dialog_open();
        let back = ui.input_mut(|i| {
            i.key_pressed(egui::Key::Escape) && !over
                || i.pointer.button_clicked(egui::PointerButton::Extra1)
                || i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft)
        });
        if back {
            self.back(ui.ctx());
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K)) {
            self.go(ui.ctx(), Page::Search);
            self.search.focus = true;
        }
    }

    /// The open page with the menu bar over it.
    fn pages(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let narrow = screen.width() < bar::NARROW;
        let tint = match (&self.details, &self.page) {
            (Some(details), _) => details.tint(),
            (None, Page::Home) if self.preferences.backdrops => self.featured.tint,
            _ => None,
        };
        let over = if self.details.is_some() { "title" } else { "pages" };
        let goal = tint.filter(|_| !self.preferences.black).unwrap_or(palette::background());
        self.shade = motion::color(&ctx, ("page", over), goal, 0.9);
        ui.painter().rect_filled(screen, 0., self.shade);
        if self.details.is_some() {
            self.title(ui);
            return;
        }

        self.top = if narrow { bar::NARROW_BAR } else { bar::BAR };
        let t = motion::appear(&ctx, ("visit", self.visit), 0.28);
        let gutter = palette::gutter(screen.width());
        let mut pane = ui.new_child(UiBuilder::new().max_rect(screen));
        pane.set_clip_rect(screen);
        pane.multiply_opacity(t);
        let page = self.page.clone();
        if page == Page::Requests {
            // Its title and tabs stay put while its lists scroll.
            pane.add_space(self.top + 12. * (1. - t));
            let (hub, config) = self.session.as_ref().unwrap();
            let width = f32::from(self.preferences.poster_width);
            self.requests.page(&mut pane, hub, config, &mut self.art, width);
        } else {
            let out = ScrollArea::vertical().id_salt(("page", self.visit)).auto_shrink(false).show(&mut pane, |ui| {
                if t < 1. {
                    ui.add_space(12. * (1. - t));
                }
                if page == Page::Home {
                    self.home(ui);
                    return;
                }
                ui.add_space(self.top);
                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(gutter as i8, 0)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match page {
                        Page::Settings(name) => {
                            ui.add_space(12.);
                            self.settings(ui, name);
                            ui.add_space(40.);
                        }
                        Page::Search => self.lay(ui, Self::search),
                        Page::MyList => self.lay(ui, Self::my_list),
                        Page::Library(_) => self.lay(ui, Self::catalog),
                        Page::Home | Page::Requests => {}
                    }
                });
            });
            self.scrolled = out.state.clamped_offset().y > 24.;
        }

        #[cfg(any(all(windows, target_arch = "x86_64"), test))]
        self.updates.banner(ui, screen.with_min_y(screen.top() + self.top), page == Page::Settings("About"));
        let go = if narrow {
            self.narrow_bar(ui, screen);
            self.drawer(&ctx, screen)
        } else {
            self.drawer = false;
            let solid = self.scrolled || page != Page::Home;
            self.menu_bar(ui, screen, solid)
        };
        match go {
            Some(bar::Go::Page(page)) => self.go(&ctx, page),
            Some(bar::Go::Party) => self.party_panel = true,
            Some(bar::Go::Refresh) => self.refresh(&ctx),
            Some(bar::Go::SignOut) => self.logout(&ctx, false),
            None => {}
        }
    }

    /// Draw a page that sets its own distances.
    fn lay(&mut self, ui: &mut Ui, page: fn(&mut Self, &mut Ui)) {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            page(self, ui);
        });
    }

    /// What slides in over the page: the version to play, and the watch room.
    fn sheets(&mut self, ctx: &egui::Context) {
        if let Some(opening) = &self.opening {
            if opening.streams.busy() {
                let modal = egui::Modal::new(egui::Id::unique("opening")).frame(egui::Frame::NONE).show(ctx, |ui| {
                    ui.add(egui::Spinner::new().size(36.).color(palette::accent()));
                });
                if modal.should_close() {
                    self.opening = None;
                }
                return;
            }
            let mut picked = None;
            let closed = couchmates_desktop::sheet::show(ctx, "versions", 640., |ui| {
                couchmates_desktop::sheet::title(ui, "Choose a version");
                for (i, stream) in opening.choices.iter().enumerate() {
                    let facts = &stream.facts;
                    let note = [&facts.file, &facts.video, &facts.audio, &facts.language, &facts.size];
                    let note = note.into_iter().flatten().cloned().collect::<Vec<_>>().join("  ·  ");
                    if couchmates_desktop::sheet::choice(ui, &design::plain(&stream.label), &note) {
                        picked = Some(i);
                    }
                }
            });
            if picked.is_some() || closed {
                let Some(Opening { item, video, videos, mut choices, .. }) = self.opening.take() else { return };
                if let Some(i) = picked {
                    let choice = Choice { stream: choices.swap_remove(i), audio: None, subtitle: None };
                    let resume = self.resume_point(&video);
                    self.play(item, video, videos, &choice, resume);
                }
            }
            return;
        }
        if self.party_panel {
            let config = &self.session.as_ref().unwrap().1;
            let closed = couchmates_desktop::sheet::show(ctx, "party", 640., |ui| {
                self.room.panel(ui, config);
                self.voice.ui(ui);
            });
            if closed {
                self.party_panel = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sign_in_frame_masks_password() {
        let mut app = Desktop::default();
        app.sign_in.password = "never-display-this".into();
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        // The form fades in, so look at it once that is over.
        for (time, size) in [(0., vec2(600., 460.)), (1., vec2(600., 460.)), (2., vec2(1160., 740.))] {
            let input = egui::RawInput {
                time: Some(time),
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.render(ui));
            output.textures_delta.clear();
            let text = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert!(time == 0. || text.contains(&"Sign in"));
            assert!(!text.iter().any(|s| s.contains(&app.sign_in.password)));
        }
    }

    #[tokio::test]
    async fn saved_sign_in_never_flashes_the_form() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let shows_form = |app: &mut Desktop, time: f64| {
            let input = egui::RawInput {
                time: Some(time),
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1160., 740.))),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.render(ui));
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
            output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Sign in"))
        };
        let (answer, question) = tokio::sync::oneshot::channel();
        let task = Job::new(&ctx, async move { question.await.expect("an answer") });
        let now = std::time::Instant::now();
        let mut app = Desktop { restoring: Some(now), task, ..Desktop::default() };
        assert!(!shows_form(&mut app, 0.));
        app.restoring = now.checked_sub(Duration::from_secs(5));
        assert!(!shows_form(&mut app, 1.));
        // A refused or failed check falls back to the form, with the reason.
        assert!(answer.send(Err("offline".into())).is_ok());
        tokio::time::sleep(Duration::from_millis(50)).await;
        shows_form(&mut app, 2.);
        assert!(shows_form(&mut app, 3.));
        assert_eq!(app.error.as_deref(), Some("offline"));
    }

    #[tokio::test]
    async fn every_settings_page_draws_and_leaves_choices_alone() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        design::theme(&ctx);
        for size in [vec2(600., 460.), vec2(1160., 740.)] {
            for page in SETTINGS[1].1 {
                let mut app = Desktop { page: Page::Settings(page), ..Desktop::default() };
                app.preferences.volume = 72;
                app.preferences.remember_volume = false;
                let before = app.preferences.clone();
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| {
                    app.preferences.show(ui, page);
                    app.updates.settings(ui, &mut app.preferences.auto_update);
                });
                output.textures_delta.clear();
                assert!(!output.shapes.is_empty());
                assert_eq!(app.preferences, before, "{page}");
            }
        }
    }

    #[tokio::test]
    async fn back_returns_through_the_pages() {
        let mut app = Desktop::default();
        let ctx = egui::Context::default();
        app.go(&ctx, Page::Library("Movies · New".into()));
        app.go(&ctx, Page::Settings("Appearance"));
        app.go(&ctx, Page::Settings("Playback"));
        app.back(&ctx);
        assert_eq!(app.page, Page::Library("Movies · New".into()));
        app.back(&ctx);
        app.back(&ctx);
        assert_eq!(app.page, Page::Home);
        app.go(&ctx, Page::Search);
        app.go(&ctx, Page::Home);
        assert!(app.trail.is_empty());
    }

    #[tokio::test]
    async fn newer_work_replaces_older() {
        let ctx = egui::Context::default();
        let mut job = Job::new(&ctx, async { "stale" });
        tokio::task::yield_now().await;
        assert!(job.busy());
        job = Job::new(&ctx, async { "current" });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(job.take(), Some("current"));
        assert!(!job.busy() && job.take().is_none());
    }
}
