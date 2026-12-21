use couchmates_core::api::{AppConfig, MediaRequestCreate, NowWatching, PresenceUpdate, ScrobbleRequest};
use couchmates_desktop::{
    art::Art,
    catalog::{self, Item, Row, Stream, Video},
    community::Community,
    history::History,
    hub::Hub,
    player::Player,
    room::Room,
    storage::Store,
    transport,
    voice::Voice,
};
use eframe::egui::{self, Color32, RichText, ScrollArea, Ui, vec2};
use std::{future::Future, time::Duration};
use tokio::sync::oneshot;

mod design;
#[cfg(any(test, windows))]
mod media_keys;
#[cfg(any(all(windows, target_arch = "x86_64"), test))]
mod updates;
const BASE: Color32 = Color32::from_rgb(16, 19, 26);
const ACCENT: Color32 = Color32::from_rgb(255, 190, 100);

fn main() -> eframe::Result {
    let runtime = tokio::runtime::Runtime::new().expect("start desktop workers");
    let _guard = runtime.enter();
    let options = eframe::NativeOptions {
        #[cfg(windows)]
        event_loop_builder: Some(media_keys::hook()),
        viewport: egui::ViewportBuilder::default().with_inner_size([1160., 740.]).with_min_inner_size([600., 460.]),
        ..Default::default()
    };
    eframe::run_native(
        "Couchmates",
        options,
        Box::new(|cc| {
            couchmates_desktop::player::install_graphics(cc);
            design::fonts(&cc.egui_ctx);
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            Ok(Box::new(Desktop::open(&cc.egui_ctx)))
        }),
    )
}

enum Update {
    SignedIn(Hub, Box<AppConfig>),
    Browse(Vec<Row>),
    Videos(Item, Vec<Video>),
    Versions(Video, Vec<Stream>),
    Page(usize, Row),
    Requested,
    Next(Video, Vec<Stream>),
}

struct Playing {
    overlay: transport::Overlay,
    item: Item,
    video: Video,
    player: Player,
    resume: Option<f64>,
    last_sample: Option<std::time::Instant>,
    last_save: std::time::Instant,
    tracking: Option<tokio::sync::watch::Sender<ScrobbleRequest>>,
    ducked: Option<f64>,
}
#[derive(Default)]
struct Desktop {
    address: String,
    username: String,
    password: String,
    #[cfg(windows)]
    remember: bool,
    credits: catalog::CreditPanel,
    #[cfg(any(all(windows, target_arch = "x86_64"), test))]
    updates: updates::Updates,
    session: Option<(Hub, Box<AppConfig>)>,
    task: Option<oneshot::Receiver<Result<Update, String>>>,
    error: Option<String>,
    query: String,
    rows: Vec<Row>,
    saved: Vec<Item>,
    listing_saved: bool,
    details: Option<(Item, Vec<Video>)>,
    versions: Option<(Video, Vec<Stream>)>,
    page: &'static str,
    community: Community,
    store: Option<Store>,
    preferences: couchmates_desktop::preferences::Preferences,
    voice: Voice,
    room: Room,
    party_panel: bool,
    voice_code: Option<String>,
    guest: Option<oneshot::Receiver<GuestResult>>,
    notice: Option<String>,
    featured: usize,
    focus_search: bool,
    season: Option<u64>,
    compact: bool,
    selected_row: Option<usize>,
    art: Art,
    playing: Option<Playing>,
    history: History<Item>,
    searching: bool,
}

impl Desktop {
    fn open(_ctx: &egui::Context) -> Self {
        #[cfg(not(windows))]
        {
            Self::default()
        }
        #[cfg(windows)]
        {
            let mut app = Self::default();
            match Hub::remembered() {
                Ok(Some((address, hub))) => {
                    app.address = address;
                    app.remember = true;
                    app.start(_ctx, async move {
                        match hub.config().await {
                            Ok(config) => Ok(Update::SignedIn(hub, Box::new(config))),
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

    fn start(&mut self, ctx: &egui::Context, job: impl Future<Output = Result<Update, String>> + Send + 'static) {
        let (send, recv) = oneshot::channel();
        self.task = Some(recv);
        self.error = None;
        let ctx = ctx.clone();
        tokio::spawn(async move {
            let mut send = send;
            tokio::select! {
                    _=send.closed()=>{},
                    answer=job=>{let _=send.send(answer);ctx.request_repaint();}
            }
        });
    }

    fn clear_page(&mut self) {
        self.task = None;
        self.error = None;
        self.page = "Home";
        self.selected_row = None;
        self.notice = None;
        self.featured = 0;
        self.details = None;
        self.versions = None;
        self.listing_saved = false;
    }

    fn browse(&mut self, ctx: &egui::Context, query: String) {
        self.clear_page();
        let config = self.session.as_ref().unwrap().1.clone();
        self.searching = !query.trim().is_empty();
        if self.searching {
            self.page = "Search";
        }
        self.query = query.clone();
        self.rows.clear();
        self.start(ctx, async move {
            if query.trim().is_empty() {
                catalog::home(&config).await
            } else {
                catalog::search(&config, query.trim()).await
            }
            .map(Update::Browse)
        });
    }

    fn receive(&mut self, ctx: &egui::Context) {
        let Some(task) = &mut self.task else { return };
        let result = match task.try_recv() {
            Ok(result) => result,
            Err(oneshot::error::TryRecvError::Empty) => return,
            Err(_) => Err("The background task stopped. Try again.".into()),
        };
        self.task = None;
        match result {
            Err(e) => self.error = Some(e),
            Ok(Update::SignedIn(hub, config)) => {
                #[cfg(windows)]
                if let Err(error) = if self.remember { hub.remember() } else { Hub::forget() } {
                    self.notice = Some(error);
                }
                match Store::open(&self.address, &config) {
                    Ok((store, saved, history)) => {
                        self.community.load_alerts(store.alerts_path());
                        self.preferences = store.preferences.clone();
                        self.store = Some(store);
                        self.saved = saved;
                        self.history = history;
                    }
                    Err(e) => self.notice = Some(e),
                }
                #[cfg(any(all(windows, target_arch = "x86_64"), test))]
                if self.preferences.check_updates {
                    self.updates.start(ctx);
                }
                self.session = Some((hub, config));
                let warning = self.notice.take();
                self.browse(ctx, String::new());
                self.notice = warning;
            }
            Ok(Update::Browse(rows)) => {
                for saved in &mut self.saved {
                    if let Some(current) =
                        rows.iter().flat_map(|r| &r.items).find(|i| i.kind == saved.kind && i.id == saved.id)
                    {
                        *saved = current.clone();
                    }
                }
                self.rows = rows
            }
            Ok(Update::Videos(item, videos)) => {
                self.season = videos.first().and_then(|v| v.season);
                self.details = Some((item, videos));
            }
            Ok(Update::Versions(video, streams)) => self.versions = Some((video, streams)),
            Ok(Update::Page(i, row)) => {
                if let Some(slot) = self.rows.get_mut(i) {
                    *slot = row
                }
            }
            Ok(Update::Next(video, streams)) => {
                if let Some((item, _)) = &self.details
                    && let Some(stream) = streams.first()
                {
                    let item = item.clone();
                    self.season = video.season;
                    self.play(item, video.clone(), stream, None);
                    self.versions = Some((video, streams));
                }
            }
            Ok(Update::Requested) => {
                self.community.refresh_requests();
                self.notice = Some("Request sent. Check Requests for updates.".into());
            }
        }
    }

    fn login(&mut self, ui: &mut Ui) {
        let r = ui.available_rect_before_wrap();
        let wide = r.width() >= 810.;
        let mut form = r;
        if wide {
            form.min.x += r.width() * 0.54;
            let art = egui::Rect::from_min_max(r.min, egui::pos2(form.min.x, r.bottom()));
            design::landscape(ui, art);
            let logo = art.min + vec2(54., 50.);
            design::mark(ui.painter(), logo, 48.);
            ui.painter().text(
                logo + vec2(32., -1.),
                egui::Align2::LEFT_CENTER,
                "Couchmates",
                design::title(25.),
                egui::Color32::WHITE,
            );
            ui.painter().text(
                art.left_bottom() + vec2(38., -32.),
                egui::Align2::LEFT_BOTTOM,
                "Movie night, together.",
                design::title((art.width() * 0.063).min(56.)),
                Color32::from_rgb(255, 237, 211),
            );
        }
        let width = (form.width() - 68.).clamp(250., 365.);
        form.min.x = form.center().x - width / 2.;
        form.max.x = form.left() + width;
        ui.scope_builder(egui::UiBuilder::new().max_rect(form), |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                ui.set_width(width);
                ui.add_space(((form.height() - 425.) * 0.46).max(10.));
                if !wide {
                    ui.horizontal(|ui| {
                        let (icon, _) = ui.allocate_exact_size(vec2(39., 39.), egui::Sense::hover());
                        design::mark(ui.painter(), icon.center(), 40.);
                        ui.label(RichText::new("Couchmates").font(design::title(23.)));
                    });
                }
                ui.label(RichText::new("Welcome back").font(design::title(38.)));
                ui.label(RichText::new("Sign in with your Hub account.").color(Color32::from_gray(181)));
                ui.add_space(15.);
                ui.add_enabled_ui(self.task.is_none(), |ui| {
                    for (name, field, secret, hint) in [
                        ("Hub address", &mut self.address, false, "https://hub.example.com"),
                        ("Username", &mut self.username, false, ""),
                        ("Password", &mut self.password, true, ""),
                    ] {
                        let label = ui.label(RichText::new(name).size(15.));
                        let field = ui
                            .add_sized(
                                [width, 34.],
                                egui::TextEdit::singleline(field)
                                    .password(secret)
                                    .hint_text(hint)
                                    .frame(egui::Frame::NONE),
                            )
                            .labelled_by(label.id);
                        let color = if field.has_focus() { ACCENT } else { Color32::from_gray(97) };
                        ui.painter().line_segment([field.rect.left_bottom(), field.rect.right_bottom()], (1., color));
                        ui.add_space(3.);
                    }
                    #[cfg(windows)]
                    ui.checkbox(&mut self.remember, "Stay signed in on this PC")
                        .on_hover_text("Uses Windows Credential Manager for HTTPS Hubs.");
                    ui.add_space(6.);
                    let submit = ui.add_sized(
                        [width, 46.],
                        egui::Button::new(
                            RichText::new(if self.task.is_some() { "Signing in…" } else { "Sign in" })
                                .color(BASE)
                                .font(design::title(17.)),
                        )
                        .fill(ACCENT),
                    );
                    if self.task.is_none() && (submit.clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                        if self.address.trim().is_empty() || self.username.trim().is_empty() || self.password.is_empty()
                        {
                            self.error = Some("Enter your Hub address, username and password.".into());
                            return;
                        }
                        let (addr, user, password) =
                            (self.address.clone(), self.username.trim().to_owned(), std::mem::take(&mut self.password));
                        self.start(ui.ctx(), async move {
                            let hub = Hub::login(&addr, &user, &password).await?;
                            drop(password);
                            match hub.config().await {
                                Ok(config) => Ok(Update::SignedIn(hub, Box::new(config))),
                                Err(e) => {
                                    let _ = hub.logout().await;
                                    Err(e)
                                }
                            }
                        });
                    }
                });
                if let Some(error) = &self.error {
                    ui.colored_label(Color32::LIGHT_RED, error);
                }
            });
        });
    }
    fn persist(&mut self) {
        if let Some(store) = &mut self.store {
            store.preferences = self.preferences.clone();
        }
        if let Some(store) = &self.store
            && let Err(e) = store.save(&self.saved, &self.history)
        {
            self.error = Some(e);
        }
    }
    fn logout(&mut self, expired: bool) {
        self.stop();
        if let Some((hub, _)) = self.session.take()
            && !expired
        {
            tokio::spawn(async move {
                let _ = hub.presence(&PresenceUpdate { watching: None, leaving: true }).await;
                let _ = hub.logout().await;
            });
        }
        *self = Self { address: self.address.clone(), ..Default::default() };
        #[cfg(windows)]
        if let Err(error) = Hub::forget() {
            self.error = Some(error);
            return;
        }
        if expired {
            self.error = Some("This device was signed out. Sign in again.".into());
        }
    }

    fn navigation(&mut self, ui: &mut Ui, small: bool) {
        let (icon, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 52.), egui::Sense::click());
        design::mark(ui.painter(), icon.left_center() + vec2(20., 0.), 42.);
        if !small {
            ui.painter().text(
                icon.left_center() + vec2(45., 0.),
                egui::Align2::LEFT_CENTER,
                "Couchmates",
                design::title(20.),
                Color32::WHITE,
            );
        }
        if hit.on_hover_text("Toggle sidebar").clicked() {
            self.compact = !self.compact
        }
        ui.add_space(17.);
        ScrollArea::vertical().id_salt("nav").show(ui, |ui| {
            for page in [
                "Home",
                "Search",
                "My list",
                "Requests",
                "Watch together",
                "Chat",
                "Trackers",
                "Settings",
                "Profile",
                "Sign out",
            ] {
                if matches!(page, "Watch together" | "Trackers" | "Sign out") {
                    ui.add_space(8.);
                    ui.separator();
                    ui.add_space(8.);
                }
                let unread = if page == "Requests" { self.community.unseen_count() } else { 0 };
                if design::navigation(ui, page, page == self.page, small, unread) {
                    self.clear_page();
                    self.page = page;
                    match page {
                        "Home" => self.browse(ui.ctx(), String::new()),
                        "Search" => {
                            self.focus_search = true;
                            self.query.clear();
                            self.rows.clear();
                            self.searching = true;
                        }
                        "My list" => self.listing_saved = true,
                        "Sign out" => self.logout(false),
                        _ => {}
                    }
                    ui.ctx().request_repaint();
                }
            }
        });
    }

    fn library(&mut self, ui: &mut Ui) {
        let poster_width = f32::from(self.preferences.poster_width);
        let mut selected = None;
        let mut change = None;
        if self.page == "Search" {
            ui.horizontal(|ui| {
                let input = ui.add_sized(
                    [ui.available_width() - 105., 40.],
                    egui::TextEdit::singleline(&mut self.query).hint_text("Search movies and shows"),
                );
                if self.focus_search {
                    input.request_focus();
                    self.focus_search = false;
                }
                let ready = !self.query.trim().is_empty();
                if ui.add_enabled(ready, egui::Button::new("Search")).clicked()
                    || (ready && input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    self.browse(ui.ctx(), self.query.clone());
                }
            });
        }
        if self.searching && self.page == "Search" && self.selected_row.is_none() {
            let count = self.rows.iter().map(|r| r.items.len()).sum::<usize>();
            if count > 0 {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(ACCENT, format!("{count} {}", if count == 1 { "title" } else { "titles" }));
                    ui.weak("Check versions or request a title from its details.");
                });
            } else {
                ui.weak("Searches your library, connected catalogs and Cinemeta.");
            }
        }
        if let Some(i) = self.selected_row
            && let Some(row) = self.rows.get(i)
        {
            if ui.button("←   Back").clicked() {
                self.selected_row = None;
            }
            ui.heading(&row.title);
            if !row.genres.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for genre in std::iter::once(None).chain(row.genres.iter().map(Some)) {
                        if ui
                            .selectable_label(row.genre.as_ref() == genre, genre.map_or("All genres", String::as_str))
                            .clicked()
                        {
                            change = Some((i, row.clone(), Some(genre.cloned())));
                        }
                    }
                });
            }
            if row.items.is_empty() {
                ui.weak("No titles in this genre.");
            }
            let cols = ((ui.available_width() + 12.) / (poster_width + 12.)).floor().max(1.) as usize;
            for group in row.items.chunks(cols) {
                ui.horizontal(|ui| {
                    for item in group {
                        if poster(ui, &mut self.art, item, poster_width) {
                            selected = Some(item.clone());
                        }
                    }
                });
            }
            if row.has_more && ui.button("Load more").clicked() {
                change = Some((i, row.clone(), None));
            }
        } else {
            let continuing = Row::local(
                "Continue watching",
                self.history
                    .continuing()
                    .map(|item| {
                        self.rows
                            .iter()
                            .flat_map(|r| &r.items)
                            .find(|i| i.kind == item.kind && i.id == item.id)
                            .unwrap_or(item)
                            .clone()
                    })
                    .collect(),
            );
            let saved = Row::local("My list", self.saved.clone());
            let mut shelves = Vec::new();
            if self.listing_saved {
                ui.heading("My list");
            }
            if !self.listing_saved && !self.searching && !continuing.items.is_empty() {
                shelves.push((None, &continuing));
            }
            if self.listing_saved || (!self.searching && !saved.items.is_empty()) {
                shelves.push((None, &saved));
            }
            if !self.listing_saved {
                shelves.extend(self.rows.iter().enumerate().map(|(i, r)| (Some(i), r)));
            }
            if self.preferences.backdrops && !self.searching && !self.listing_saved {
                let choices: Vec<_> =
                    self.rows.iter().flat_map(|r| &r.items).filter(|i| i.background.is_some()).take(6).collect();
                if let Some(item) = choices
                    .get(self.featured % choices.len().max(1))
                    .copied()
                    .or_else(|| self.rows.iter().flat_map(|r| &r.items).next())
                {
                    if hero(ui, &mut self.art, item, Some((&mut self.featured, choices.len()))) {
                        selected = Some(item.clone());
                    }
                }
            }
            if shelves.iter().all(|(_, r)| r.items.is_empty()) && self.task.is_none() && self.error.is_none() {
                ui.label(if self.listing_saved {
                    "Open a title and add it to My list."
                } else if self.query.is_empty() && self.searching {
                    "Enter a title to search your catalogs."
                } else {
                    "No titles found."
                });
            }
            for (idx, row) in shelves {
                ui.add_space(18.);
                ui.horizontal(|ui| {
                    if !self.listing_saved {
                        ui.heading(&row.title);
                    }
                    if let Some(i) = idx
                        && ui
                            .button(if self.searching {
                                format!("View all {}   →", row.items.len())
                            } else {
                                "Explore all   →".into()
                            })
                            .clicked()
                    {
                        self.selected_row = Some(i);
                    }
                });
                ScrollArea::horizontal().id_salt(("shelf", idx, &row.title)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for item in &row.items {
                            if poster(ui, &mut self.art, item, poster_width) {
                                selected = Some(item.clone());
                            }
                        }
                    });
                });
            }
        }
        if let Some((i, row, filter)) = change {
            self.start(ui.ctx(), async move {
                let r = match filter {
                    Some(genre) => row.filter(genre.as_deref()).await?,
                    None => row.more().await?,
                };
                Ok(Update::Page(i, r))
            });
        }
        if let Some(item) = selected {
            self.start(ui.ctx(), async move {
                let (item, videos) = item.full_details().await?;
                Ok(Update::Videos(item, videos))
            });
        }
    }

    fn title(&mut self, ui: &mut Ui) {
        if ui.button("←   Back").clicked() {
            self.back(ui.ctx());
            return;
        }
        let (item, videos) = self.details.as_ref().unwrap();
        hero(ui, &mut self.art, item, None);
        let mut dirty = false;
        let mut play = None;
        let mut request = None;
        let mut find = None;
        if !item.description.is_empty() {
            ui.label(&item.description);
        }
        if item.in_library {
            ui.colored_label(ACCENT, "In library");
        }
        let index = self.saved.iter().position(|s| s.id == item.id && s.kind == item.kind);
        if ui.button(if index.is_some() { "Remove from my list" } else { "+   Add to my list" }).clicked() {
            if let Some(i) = index {
                self.saved.remove(i);
            } else {
                self.saved.insert(0, item.clone());
            }
            dirty = true;
        }
        ui.add_space(12.);
        if let Some((video, streams)) = &self.versions {
            ui.heading(&video.title);
            let resume = self.history.resume(&video.id).filter(|_| self.preferences.resume);
            let action = resume.map(|p| format!("Resume at {}", clock(p))).unwrap_or_else(|| "Play".into());
            for stream in streams {
                if ui.button(format!("{action}    ·    {}", stream.title)).clicked() {
                    play = Some((item.clone(), video.clone(), stream.clone(), resume));
                }
            }
            if streams.is_empty() {
                ui.label("No supported streams available.");
            }
        } else {
            let seasons: std::collections::BTreeSet<_> = videos.iter().filter_map(|v| v.season).collect();
            ui.horizontal_wrapped(|ui| {
                for season in seasons {
                    let name = if season == 0 { "Specials".to_owned() } else { format!("Season {season}") };
                    if ui.selectable_label(self.season == Some(season), name).clicked() {
                        self.season = Some(season);
                    }
                }
            });
            for video in videos.iter().filter(|v| v.season == self.season || v.season.is_none()) {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    let watched = self.history.watched(&video.id);
                    if ui.button(if item.kind == "movie" { "Choose version" } else { &video.title }).clicked() {
                        find = Some(video.clone());
                    }
                    if let Some(seconds) = self.history.resume(&video.id) {
                        ui.colored_label(ACCENT, format!("Resume at {}", clock(seconds)));
                    }
                    if ui.button(if watched { "Mark unwatched" } else { "Mark watched" }).clicked() {
                        if watched {
                            self.history.forget(&video.id);
                        } else {
                            self.history.save(&item.id, &video.id, item.clone(), 1., 1.);
                        }
                        dirty = true;
                        if let Some(mut report) = report_for(item, video) {
                            report.action = if watched { "unwatched" } else { "watched" }.into();
                            report.progress = if watched { 0. } else { 100. };
                            let hub = self.session.as_ref().unwrap().0.clone();
                            tokio::spawn(async move {
                                let _ = hub.scrobble(&report).await;
                            });
                        }
                    }
                    let air_date = video.released.as_deref().and_then(couchmates_desktop::community::release_date);
                    let now = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_secs() as i64;
                    if let Some(date) = air_date.filter(|d| d.timestamp() > now) {
                        ui.weak(format!("Airs {}", date.format("%d %b %Y")));
                    } else if ((!item.in_library && item.kind == "movie") || episode(video).is_some())
                        && ui.button("Request").clicked()
                    {
                        let numbers = episode(video);
                        request = Some(MediaRequestCreate {
                            kind: item.kind.clone(),
                            title_id: item.id.clone(),
                            name: item.name.clone(),
                            year: item.year.clone(),
                            poster: None,
                            season: numbers.map(|n| n.0),
                            episode: numbers.map(|n| n.1),
                            episode_title: numbers.map(|_| video.title.clone()),
                        });
                    }
                });
                if !video.overview.is_empty() {
                    ui.weak(&video.overview);
                }
            }
        }
        self.credits.show(ui, item, &self.session.as_ref().unwrap().0, &mut self.art);
        if dirty {
            self.persist();
        }
        if let Some((item, video, stream, resume)) = play {
            self.play(item, video, &stream, resume);
        }
        if let Some(video) = find {
            self.start(ui.ctx(), async move {
                let streams = video.streams().await?;
                Ok(Update::Versions(video, streams))
            });
        }
        if let Some(request) = request {
            let hub = self.session.as_ref().unwrap().0.clone();
            self.start(ui.ctx(), async move {
                hub.ask_for_title(&request).await?;
                Ok(Update::Requested)
            });
        }
    }
    fn back(&mut self, ctx: &egui::Context) {
        self.error = None;
        self.notice = None;
        self.task = None;
        if self.versions.take().is_some() || self.details.take().is_some() || self.selected_row.take().is_some() {
            return;
        }
        if self.page != "Home" {
            self.browse(ctx, String::new());
        }
    }

    fn play(&mut self, item: Item, video: Video, stream: &Stream, resume: Option<f64>) {
        self.stop();
        match Player::open_stream(stream) {
            Ok(mut player) => {
                let mut prefs = self.preferences.clone();
                prefs.normalize();
                player.set_volume(prefs.volume as f64);
                if prefs.smooth_motion {
                    player.smooth_motion(true);
                }
                player.preferences(&prefs.audio, &prefs.subtitles, prefs.scale as f64 / 100.);
                let tracking =
                    report_for(&item, &video).map(|report| track(self.session.as_ref().unwrap().0.clone(), report));
                #[cfg(windows)]
                media_keys::active(true);
                self.playing = Some(Playing {
                    overlay: Default::default(),
                    item,
                    video,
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
        let stop = transport::show(
            ui,
            &mut p.player,
            &mut p.overlay,
            &mut self.preferences.autoplay,
            &p.video.title,
            &self.session.as_ref().unwrap().0,
            request,
        );
        let next = self
            .details
            .as_ref()
            .filter(|(item, _)| item.id == p.item.id && item.kind == "series" && self.room.code().is_none())
            .and_then(|(_, videos)| {
                videos
                    .windows(2)
                    .find(|pair| pair[0].id == p.video.id && pair[1].season != Some(0))
                    .map(|pair| pair[1].clone())
            });
        let manual_next = ui.input(|i| i.key_pressed(egui::Key::N)) && ui.ctx().memory(|m| m.focused().is_none());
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
            self.stop();
            self.start(ui.ctx(), async move {
                let streams = video.streams().await?;
                Ok(Update::Next(video, streams))
            });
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
    fn social(&mut self, ctx: &egui::Context) {
        let (hub, config) = self.session.as_ref().unwrap();
        let open = self.room.tick(ctx, self.playing.as_mut().map(|p| (&p.item, &p.video, &mut p.player)));
        let code = self.room.code().map(str::to_owned);
        if code != self.voice_code {
            self.guest = None;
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
            episode: (p.item.kind == "series").then(|| p.video.title.clone()),
            meta_type: p.item.kind.clone(),
            meta_id: p.item.id.clone(),
            paused: p.player.paused(),
            room: code,
            poster: None,
            playback: None,
            private: false,
        });
        self.community.presence(ctx, hub, now);
        if let Some(media) = open {
            let config = config.clone();
            let (tx, rx) = oneshot::channel();
            self.guest = Some(rx);
            let ctx = ctx.clone();
            tokio::spawn(async move {
                let result = async {
                    let item = Item::lookup(&config, &media.kind, &media.id, &media.title).await?;
                    let (item, videos) = item.full_details().await?;
                    let video = videos
                        .into_iter()
                        .find(|v| v.id == media.stream_id)
                        .ok_or("The shared episode is unavailable.")?;
                    let stream = video.streams().await?.into_iter().next().ok_or("No matching stream.")?;
                    Ok((item, video, stream))
                }
                .await;
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        }
        if self.room.current_media().is_none() {
            self.guest = None;
        }
        if let Some(rx) = self.guest.as_mut() {
            let reply = match rx.try_recv() {
                Ok(r) => r,
                Err(oneshot::error::TryRecvError::Empty) => return,
                Err(_) => Err("Could not resolve shared title.".into()),
            };
            self.guest = None;
            match reply {
                Ok((item, video, stream)) => {
                    self.play(item, video, &stream, None);
                    if self.playing.is_none() {
                        self.room.unavailable();
                    }
                }
                Err(e) => {
                    self.error = Some(e);
                    self.room.unavailable();
                }
            }
        }
    }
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
fn clock(seconds: f64) -> String {
    let s = seconds as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn poster(ui: &mut Ui, art: &mut Art, item: &Item, w: f32) -> bool {
    ui.allocate_ui_with_layout(vec2(w, w * 1.5 + 29.), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_width(w);
        let (rect, hit) = ui.allocate_exact_size(vec2(w, w * 1.5), egui::Sense::click());
        if ui.is_rect_visible(rect) {
            ui.painter().rect_filled(rect, 0., Color32::from_rgb(36, 40, 54));
            if let Some(url) = &item.poster {
                art.paint(ui, rect, url, false)
            } else {
                design::cover(ui, rect, &item.name);
            }
            if hit.hovered() || hit.has_focus() {
                ui.painter().rect_stroke(rect, 0., (2., ACCENT), egui::StrokeKind::Inside);
            }
        }
        hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &item.name));
        if hit.gained_focus() {
            hit.scroll_to_me(None);
        }
        ui.add(egui::Label::new(&item.name).truncate().sense(egui::Sense::click())).clicked() || hit.clicked()
    })
    .inner
}

fn hero(ui: &mut Ui, art: &mut Art, item: &Item, carousel: Option<(&mut usize, usize)>) -> bool {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, (w * 0.41).clamp(270., 460.)), egui::Sense::hover());
    if let Some(url) = &item.background {
        art.paint(ui, rect, url, true)
    } else {
        design::landscape(ui, rect);
        ui.painter().rect_filled(rect, 0., Color32::from_black_alpha(125));
    }
    let mut content = rect.shrink(22.);
    content.min.y += rect.height() * 0.17;
    content.set_width((w * 0.64).max(275.).min(rect.width() - 44.));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(content));
    child.colored_label(ACCENT, if item.kind == "series" { "SERIES" } else { "MOVIE" });
    child
        .add(
            egui::Label::new(
                RichText::new(&item.name).font(design::title((w * 0.055).clamp(29., 60.))).color(Color32::WHITE),
            )
            .truncate(),
        )
        .on_hover_text(&item.name);
    if !item.subtitle.is_empty() {
        child.add(egui::Label::new(&item.subtitle).truncate());
    }
    if let Some((index, count)) = carousel {
        child.add_space(8.);
        return child
            .horizontal(|ui| {
                let clicked = ui
                    .add_sized(
                        [120., 40.],
                        egui::Button::new(RichText::new("View details").color(BASE).font(design::title(16.)))
                            .fill(ACCENT),
                    )
                    .clicked();
                if count > 1 {
                    if ui.button("<").on_hover_text("Previous title").clicked() {
                        *index = (*index + count - 1) % count;
                    }
                    ui.label(format!("{} / {}", *index + 1, count));
                    if ui.button(">").on_hover_text("Next title").clicked() {
                        *index = (*index + 1) % count;
                    }
                }
                clicked
            })
            .inner;
    }
    false
}

impl eframe::App for Desktop {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.render(ui);
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.stop();
        couchmates_desktop::player::shutdown_graphics();
    }
}
impl Desktop {
    fn render(&mut self, ui: &mut Ui) {
        self.receive(ui.ctx());
        design::theme(ui);
        ui.painter().rect_filled(ui.max_rect(), 0., BASE);
        if self.session.as_ref().is_some_and(|(h, _)| h.revoked()) {
            self.logout(true);
        }
        if self.session.is_none() {
            self.login(ui);
            return;
        }
        self.social(ui.ctx());
        if self.playing.is_some() {
            self.playback(ui);
            return;
        }
        if ui.input(|i| {
            i.key_pressed(egui::Key::Escape)
                || i.pointer.button_clicked(egui::PointerButton::Extra1)
                || i.modifiers.alt && i.key_pressed(egui::Key::ArrowLeft)
        }) {
            self.back(ui.ctx());
        }
        if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::K)) {
            self.clear_page();
            self.page = "Search";
            self.focus_search = true;
            self.searching = true;
            self.query.clear();
            self.rows.clear();
        }
        let mut rect = ui.max_rect();
        let small = self.compact || rect.width() < 880.;
        let mut rail = rect;
        rail.set_width(if small { 70. } else { 207. });
        ui.painter().rect_filled(rail, 0., Color32::from_rgb(12, 14, 20));
        let mut nav = ui.new_child(egui::UiBuilder::new().max_rect(rail.shrink(12.)));
        self.navigation(&mut nav, small);
        if self.session.is_none() {
            return;
        }
        rect.min.x = rail.right();
        let mut pane = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(18.)));
        pane.set_clip_rect(rect);
        if self.task.is_some() || self.guest.is_some() {
            pane.spinner();
        }
        if let Some(e) = &self.error {
            pane.colored_label(Color32::LIGHT_RED, e);
        }
        if let Some(n) = &self.notice {
            pane.colored_label(ACCENT, n);
        }
        #[cfg(any(all(windows, target_arch = "x86_64"), test))]
        self.updates.banner(&mut pane, self.page == "Settings");
        self.community.arrival(&mut pane);
        ScrollArea::vertical()
            .id_salt((self.page, self.details.is_some(), self.versions.is_some(), self.selected_row))
            .show(&mut pane, |ui| {
                let (hub, config) = self.session.as_ref().unwrap();
                match self.page {
                    "Requests" | "Chat" | "Trackers" | "Profile" => self.community.show(ui, hub, config, self.page),
                    "Settings" => {
                        let changed = self.preferences.show(ui);
                        #[cfg(any(all(windows, target_arch = "x86_64"), test))]
                        let changed = self.updates.settings(ui, &mut self.preferences.check_updates) || changed;
                        if changed {
                            self.persist();
                        }
                    }
                    "Watch together" => {
                        self.room.panel(ui, config);
                        self.voice.ui(ui);
                    }
                    _ if self.details.is_some() => self.title(ui),
                    _ => self.library(ui),
                }
            });
        if let Some(request) = self.community.take_title() {
            let config = self.session.as_ref().unwrap().1.clone();
            self.clear_page();
            self.start(ui.ctx(), async move {
                let item = Item::lookup(&config, &request.kind, &request.title_id, &request.name).await?;
                let (item, videos) = item.full_details().await?;
                Ok(Update::Videos(item, videos))
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_time() {
        assert_eq!(clock(8.), "0:08");
        assert_eq!(clock(3599.99), "59:59");
        assert_eq!(clock(3601.), "1:00:01");
    }

    #[tokio::test]
    async fn sign_in_frame_masks_password() {
        let mut app = Desktop { password: "never-display-this".into(), ..Desktop::default() };
        let ctx = egui::Context::default();
        design::fonts(&ctx);
        for size in [vec2(600., 460.), vec2(1160., 740.)] {
            let input = egui::RawInput {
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
            assert!(text.contains(&"Sign in"));
            assert!(!text.iter().any(|s| s.contains(&app.password)));
        }
    }

    #[tokio::test]
    async fn replaced_and_cancelled_results_do_not_overwrite_new_page() {
        let mut app = Desktop::default();
        let ctx = egui::Context::default();
        app.start(&ctx, async { Err("stale".into()) });
        tokio::task::yield_now().await;
        app.start(&ctx, async { Err("current".into()) });
        tokio::task::yield_now().await;
        app.receive(&ctx);
        assert_eq!(app.error.as_deref(), Some("current"));
        app.start(&ctx, async { Err("cancelled".into()) });
        app.clear_page();
        tokio::task::yield_now().await;
        app.receive(&ctx);
        assert!(app.error.is_none());
    }
}
