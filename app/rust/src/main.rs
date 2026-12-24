// A release build opens no console window beside the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use couchmates_core::api::{AppConfig, MediaRequestCreate, NowWatching, PresenceUpdate, ScrobbleRequest};
use couchmates_desktop::{
    art::Art,
    catalog::{self, Item, Row, Stream, Video},
    community::Community,
    fonts, form,
    friends::Friends,
    history::History,
    hub::Hub,
    player::Player,
    requests::{self, Requests},
    room::Room,
    storage::Store,
    toasts, transport,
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
use couchmates_desktop::palette::{self, ACCENT, BACKGROUND as BASE};
/// The settings pages, by the group they are listed under.
const SETTINGS: [(&str, &[&str]); 2] = [
    ("Account", &["Profile", "Password and devices", "Trackers"]),
    ("This app", &["Appearance", "Playback", "Subtitles and audio", "Voice chat", "Friends", "About"]),
];
/// Height of the menu bar, and the page margin beside content.
const BAR: f32 = 64.;
const MARGIN: f32 = 40.;

fn main() -> eframe::Result {
    couchmates_desktop::updater::mark_running();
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
            fonts::install(&cc.egui_ctx);
            design::theme(&cc.egui_ctx);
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
    /// A title opened from the featured banner's Play: its details, then play.
    Start(Item, Vec<Video>, Video, Vec<Stream>),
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
    /// When the check of a saved sign-in began, until its answer arrives.
    restoring: Option<std::time::Instant>,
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
    friends: Friends,
    requests: Requests,
    store: Option<Store>,
    preferences: couchmates_desktop::preferences::Preferences,
    voice: Voice,
    room: Room,
    party_panel: bool,
    voice_code: Option<String>,
    guest: Option<oneshot::Receiver<GuestResult>>,
    notice: Option<String>,
    featured: usize,
    featured_since: Option<std::time::Instant>,
    /// Play the first version as soon as the versions arrive.
    autoplay: bool,
    focus_search: bool,
    season: Option<u64>,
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
                    app.restoring = Some(std::time::Instant::now());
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
        self.restoring = None;
        match result {
            Err(e) => self.error = Some(e),
            Ok(Update::SignedIn(hub, config)) => {
                #[cfg(windows)]
                if let Err(error) = if self.remember { hub.remember() } else { Hub::forget() } {
                    self.notice = Some(error);
                }
                match Store::open(&self.address, &config) {
                    Ok((store, saved, history)) => {
                        self.requests.remember(store.alerts_path());
                        self.preferences = store.preferences.clone();
                        self.store = Some(store);
                        self.saved = saved;
                        self.history = history;
                    }
                    Err(e) => self.notice = Some(e),
                }
                #[cfg(any(all(windows, target_arch = "x86_64"), test))]
                if self.preferences.auto_update {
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
            Ok(Update::Versions(video, streams)) => {
                if std::mem::take(&mut self.autoplay)
                    && let (Some((item, _)), Some(stream)) = (&self.details, streams.first())
                {
                    let item = item.clone();
                    let resume = self.history.resume(&video.id).filter(|_| self.preferences.resume);
                    self.play(item, video.clone(), &stream.clone(), resume);
                }
                self.versions = Some((video, streams));
            }
            Ok(Update::Start(item, videos, video, streams)) => {
                self.season = video.season;
                self.details = Some((item.clone(), videos));
                if let Some(stream) = streams.first() {
                    let resume = self.history.resume(&video.id).filter(|_| self.preferences.resume);
                    self.play(item, video.clone(), &stream.clone(), resume);
                } else {
                    self.error = Some("No playable version of this title yet.".into());
                }
                self.versions = Some((video, streams));
            }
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
                self.requests.refresh();
                self.notice = Some("Request sent. Check Requests for updates.".into());
            }
        }
    }

    /// Shown instead of the sign-in form while a saved sign-in is checked.
    /// The spinner waits a second, so a quick start shows only the logo.
    fn opening(ui: &mut Ui, since: std::time::Instant) {
        const PATIENCE: Duration = Duration::from_secs(1);
        let center = ui.max_rect().center();
        design::mark(ui.painter(), center, 96.);
        match PATIENCE.checked_sub(since.elapsed()) {
            Some(left) if !left.is_zero() => ui.ctx().request_repaint_after(left),
            _ => {
                let spot = egui::Rect::from_center_size(center + vec2(0., 88.), vec2(24., 24.));
                ui.put(spot, egui::Spinner::new().size(24.).color(palette::MUTED));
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
        *self = Self {
            address: self.address.clone(),
            // An update already downloading or waiting outlives the account.
            #[cfg(any(all(windows, target_arch = "x86_64"), test))]
            updates: std::mem::take(&mut self.updates),
            ..Default::default()
        };
        #[cfg(windows)]
        if let Err(error) = Hub::forget() {
            self.error = Some(error);
            return;
        }
        if expired {
            self.error = Some("This device was signed out. Sign in again.".into());
        }
    }

    /// The home page, where the featured banner runs under the menu bar.
    fn at_home(&self) -> bool {
        self.page == "Home"
            && self.details.is_none()
            && self.selected_row.is_none()
            && !self.listing_saved
            && !self.searching
            && self.preferences.backdrops
            && self.rows.iter().flat_map(|r| &r.items).next().is_some()
    }

    /// Play a title's video: at once when its versions are known, otherwise
    /// as soon as they arrive.
    fn play_video(&mut self, ctx: &egui::Context, video: Video) {
        if let (Some((item, _)), Some((known, streams))) = (&self.details, &self.versions)
            && known.id == video.id
            && let Some(stream) = streams.first()
        {
            let (item, stream) = (item.clone(), stream.clone());
            let resume = self.history.resume(&video.id).filter(|_| self.preferences.resume);
            self.play(item, video, &stream, resume);
            return;
        }
        self.versions = None;
        self.autoplay = true;
        self.start(ctx, async move {
            let streams = video.streams().await?;
            Ok(Update::Versions(video, streams))
        });
    }

    /// The video Play starts: a movie's only video, or the episode to watch next.
    fn next_video<'a>(&self, videos: &'a [Video]) -> Option<&'a Video> {
        videos
            .iter()
            .find(|v| self.history.resume(&v.id).is_some())
            .or_else(|| videos.iter().find(|v| v.season != Some(0) && !self.history.watched(&v.id)))
            .or_else(|| videos.first())
    }

    fn request(&mut self, ctx: &egui::Context, item: &Item, video: Option<&Video>) {
        let numbers = video.and_then(episode);
        let request = MediaRequestCreate {
            kind: item.kind.clone(),
            title_id: item.id.clone(),
            name: item.name.clone(),
            year: item.year.clone(),
            poster: None,
            season: numbers.map(|n| n.0),
            episode: numbers.map(|n| n.1),
            episode_title: video.filter(|_| numbers.is_some()).map(|v| v.title.clone()),
        };
        let hub = self.session.as_ref().unwrap().0.clone();
        self.start(ctx, async move {
            hub.ask_for_title(&request).await?;
            Ok(Update::Requested)
        });
    }

    /// Progress, errors and notices above a page's content.
    fn status(&mut self, ui: &mut Ui) {
        if self.task.is_some() || self.guest.is_some() {
            ui.spinner();
        }
        if let Some(e) = &self.error {
            ui.colored_label(Color32::LIGHT_RED, e);
        }
        if let Some(n) = &self.notice {
            ui.colored_label(ACCENT, n);
        }
        #[cfg(any(all(windows, target_arch = "x86_64"), test))]
        self.updates.banner(ui, self.page == "About");
    }

    fn go(&mut self, ctx: &egui::Context, page: &'static str) {
        self.clear_page();
        self.page = if page == "Settings" { "Appearance" } else { page };
        match page {
            "Home" => self.browse(ctx, String::new()),
            "My list" => self.listing_saved = true,
            "Sign out" => self.logout(false),
            _ => {}
        }
        ctx.request_repaint();
    }

    /// The settings list beside the page it opened. Narrow windows put the
    /// list above the page.
    fn settings(&mut self, ui: &mut Ui) {
        const LIST: f32 = 210.;
        let ctx = ui.ctx().clone();
        let mut target = None;
        if ui.available_width() < 740. {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4., 4.);
                for page in SETTINGS.iter().flat_map(|(_, pages)| *pages) {
                    let font = egui::FontId::proportional(15.);
                    let text = ui.painter().layout_no_wrap((*page).into(), font, Color32::WHITE);
                    if form::entry(ui, page, self.page == *page, text.size().x + 24.) {
                        target = Some(*page);
                    }
                }
            });
            ui.add_space(20.);
            self.settings_page(ui);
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
                            if form::entry(ui, page, self.page == *page, LIST) {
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
                    self.settings_page(ui);
                });
            });
        }
        if let Some(page) = target {
            self.go(&ctx, page);
        }
    }

    fn settings_page(&mut self, ui: &mut Ui) {
        self.status(ui);
        let (hub, _) = self.session.as_ref().unwrap();
        if SETTINGS[0].1.contains(&self.page) {
            self.community.show(ui, hub, self.page);
            return;
        }
        form::title(ui, self.page);
        ui.add_space(8.);
        ui.spacing_mut().item_spacing.y = 0.;
        let mut changed = false;
        #[cfg(any(all(windows, target_arch = "x86_64"), test))]
        if self.page == "About" {
            changed = self.updates.settings(ui, &mut self.preferences.auto_update);
        }
        changed |= self.preferences.show(ui, self.page);
        if changed {
            self.persist();
        }
    }

    /// The Plex-style bar across the top: the logo, the main pages, the
    /// Libraries menu, search and the account menu. Narrow windows fold the
    /// pages into one Menu.
    fn menu_bar(&mut self, ui: &mut Ui, screen: egui::Rect) {
        let bar = egui::Rect::from_min_size(screen.min, vec2(screen.width(), BAR));
        let p = ui.painter();
        design::fade(p, bar.with_max_y(bar.bottom() + 26.), Color32::from_black_alpha(215), Color32::TRANSPARENT);
        let mut ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(bar.shrink2(vec2(MARGIN, 0.)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let ctx = ui.ctx().clone();
        let wide = screen.width() >= 1000.;
        let (icon, hit) = ui.allocate_exact_size(vec2(if wide { 160. } else { 40. }, 40.), egui::Sense::click());
        design::logo(ui.painter(), egui::Rect::from_center_size(icon.left_center() + vec2(18., 0.), vec2(34., 34.)));
        if wide {
            ui.painter().text(
                icon.left_center() + vec2(44., 0.),
                egui::Align2::LEFT_CENTER,
                "Couchmates",
                design::title(21.),
                Color32::WHITE,
            );
        }
        if hit.on_hover_text("Home").clicked() {
            self.go(&ctx, "Home");
        }
        ui.add_space(18.);
        let unread = self.requests.unseen();
        let home = self.page == "Home" && !self.listing_saved && self.selected_row.is_none() && !self.searching;
        let mut open_row = None;
        let mut target = None;
        if screen.width() >= 860. {
            if design::tab(&mut ui, "Home", home, false, false).clicked() {
                target = Some("Home");
            }
            let libraries = design::tab(&mut ui, "Libraries", self.selected_row.is_some(), false, true);
            egui::Popup::menu(&libraries).show(|ui| {
                ui.set_min_width(220.);
                for (i, row) in self.rows.iter().enumerate() {
                    if ui.selectable_label(self.selected_row == Some(i), &row.title).clicked() {
                        open_row = Some(i);
                    }
                }
                if self.rows.is_empty() {
                    ui.weak("No catalogs yet.");
                }
            });
            for (name, page) in [("My list", "My list"), ("Requests", "Requests"), ("Watch together", "Watch together")]
            {
                let active = if page == "My list" { self.listing_saved } else { self.page == page };
                if design::tab(&mut ui, name, active, page == "Requests" && unread, false).clicked() {
                    target = Some(page);
                }
            }
        } else {
            let menu = design::tab(&mut ui, "Menu", false, unread, true);
            egui::Popup::menu(&menu).show(|ui| {
                for page in ["Home", "My list", "Requests", "Watch together"] {
                    if ui.button(page).clicked() {
                        target = Some(page);
                    }
                }
                ui.separator();
                for (i, row) in self.rows.iter().enumerate() {
                    if ui.button(&row.title).clicked() {
                        open_row = Some(i);
                    }
                }
            });
        }
        let (mut name, mut picture) = (String::new(), None);
        if let Some((hub, config)) = &self.session {
            name = self.community.me(config).name.clone();
            picture = self.community.picture(&ctx, hub, config);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let account = design::avatar(ui, &name, picture);
            egui::Popup::menu(&account).show(|ui| {
                const WIDTH: f32 = 220.;
                ui.set_width(WIDTH);
                ui.spacing_mut().item_spacing.y = 2.;
                let (r, _) = ui.allocate_exact_size(vec2(WIDTH, 52.), egui::Sense::hover());
                form::face(ui.painter(), r.left_center() + vec2(28., 0.), 17., &name, picture);
                ui.painter().with_clip_rect(r).text(
                    r.left_center() + vec2(56., 0.),
                    egui::Align2::LEFT_CENTER,
                    &name,
                    design::title(16.),
                    Color32::WHITE,
                );
                ui.separator();
                let settings = SETTINGS.iter().flat_map(|(_, pages)| *pages).any(|p| *p == self.page);
                for page in ["Profile", "Settings", "Sign out"] {
                    let here = self.page == page || page == "Settings" && settings && self.page != "Profile";
                    if form::entry(ui, page, here, WIDTH) {
                        target = Some(page);
                        ui.close();
                    }
                }
            });
            ui.add_space(6.);
            let width = (ui.available_width() - 12.).clamp(140., 280.);
            let field = design::search_pill(ui, &mut self.query, width);
            if self.focus_search {
                field.request_focus();
                self.focus_search = false;
            }
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.query.trim().is_empty() {
                let query = self.query.clone();
                self.page = "Search";
                self.browse(&ctx, query);
                self.page = "Search";
            }
        });
        if let Some(page) = target {
            self.go(&ctx, page);
        }
        if let Some(i) = open_row {
            self.clear_page();
            self.selected_row = Some(i);
        }
    }

    fn library(&mut self, ui: &mut Ui) {
        let poster_width = f32::from(self.preferences.poster_width);
        let mut selected = None;
        let mut change = None;
        let mut feature = None;
        let mut together = false;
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
            if let Some(item) = grid(ui, &mut self.art, row.items.iter(), poster_width) {
                selected = Some(item.clone());
            }
            if row.has_more && ui.button("Load more").clicked() {
                change = Some((i, row.clone(), None));
            }
        } else if self.searching {
            let mut seen = std::collections::HashSet::new();
            let found = self.rows.iter().flat_map(|r| &r.items).filter(|i| seen.insert((&i.kind, &i.id)));
            if let Some(item) = grid(ui, &mut self.art, found, poster_width) {
                selected = Some(item.clone());
            }
        } else {
            if self.at_home() {
                let choices: Vec<_> =
                    self.rows.iter().flat_map(|r| &r.items).filter(|i| i.background.is_some()).take(6).collect();
                let choices = if choices.is_empty() {
                    self.rows.iter().flat_map(|r| &r.items).take(1).collect()
                } else {
                    choices
                };
                let since = *self.featured_since.get_or_insert_with(std::time::Instant::now);
                let turn = std::time::Duration::from_secs(9);
                if since.elapsed() >= turn && choices.len() > 1 {
                    self.featured = (self.featured + 1) % choices.len();
                    self.featured_since = Some(std::time::Instant::now());
                }
                ui.ctx().request_repaint_after(turn.saturating_sub(since.elapsed()));
                let before = self.featured;
                let item = choices[self.featured % choices.len()];
                match hero(ui, &mut self.art, item, &mut self.featured, choices.len()) {
                    Some(Pick::Details) => selected = Some(item.clone()),
                    Some(Pick::Play) => feature = Some((item.clone(), true)),
                    Some(Pick::Request) => feature = Some((item.clone(), false)),
                    Some(Pick::Together) => together = true,
                    None => {}
                }
                if self.featured != before {
                    self.featured_since = Some(std::time::Instant::now());
                }
                self.status(ui);
            } else {
                ui.add_space(BAR + 12.);
                self.status(ui);
            }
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
            if shelves.iter().all(|(_, r)| r.items.is_empty()) && self.task.is_none() && self.error.is_none() {
                ui.label(if self.listing_saved {
                    "Open a title and add it to My list."
                } else if self.query.is_empty() && self.searching {
                    "Enter a title to search your catalogs."
                } else {
                    "No titles found."
                });
            }
            for (idx, row) in shelves.into_iter().filter(|(_, r)| !r.items.is_empty() || self.listing_saved) {
                ui.add_space(22.);
                if self.listing_saved {
                    if let Some(item) = grid(ui, &mut self.art, row.items.iter(), poster_width) {
                        selected = Some(item.clone());
                    }
                    continue;
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&row.title).font(design::title(21.)).color(Color32::WHITE));
                    if let Some(i) = idx
                        && ui
                            .add(
                                egui::Label::new(RichText::new("See all  ›").color(palette::MUTED))
                                    .sense(egui::Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                    {
                        self.selected_row = Some(i);
                    }
                });
                ui.add_space(4.);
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
        if together {
            self.go(&ui.ctx().clone(), "Watch together");
        }
        match feature {
            Some((item, true)) => self.start(ui.ctx(), async move {
                let (item, videos) = item.full_details().await?;
                let video = videos.iter().find(|v| v.season != Some(0)).or(videos.first()).cloned();
                let video = video.ok_or("This title has nothing to play yet.")?;
                let streams = video.streams().await?;
                Ok(Update::Start(item, videos, video, streams))
            }),
            Some((item, false)) => self.request(&ui.ctx().clone(), &item, None),
            None => {}
        }
    }

    fn title(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        // Lent out while the page draws, so the page can use the rest of self.
        let details = self.details.take().unwrap();
        let (item, videos) = (&details.0, &details.1);
        let mut dirty = false;
        let mut play = None;
        let mut play_video = None;
        let mut fetch = None;
        let mut request = None;
        let mut leave = false;
        let next = self.next_video(videos).cloned();
        let w = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(w, (w * 0.47).clamp(400., 640.)), egui::Sense::hover());
        backdrop(ui, &mut self.art, item, area);
        let mut back = ui.new_child(
            egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(area.min + vec2(24., 18.), vec2(44., 44.))),
        );
        if design::round(&mut back, design::Glyph::Back, "Back (Esc)").clicked() {
            leave = true;
        }
        let content = egui::Rect::from_min_max(
            egui::pos2(area.left() + MARGIN, area.top() + area.height() * 0.26),
            egui::pos2(area.left() + MARGIN + (w * 0.55).clamp(320., 720.).min(w - 2. * MARGIN), area.bottom() - 24.),
        );
        let mut info =
            ui.new_child(egui::UiBuilder::new().max_rect(content).layout(egui::Layout::bottom_up(egui::Align::Min)));
        // Bottom up: the actions sit on the artwork's lower edge.
        if !item.in_library && item.kind == "movie" {
            info.label(RichText::new("Not in the library yet. A request goes to the admin.").color(palette::MUTED));
        }
        info.horizontal(|ui| {
            let watching = next.as_ref().map(|v| (v, self.history.resume(&v.id).filter(|_| self.preferences.resume)));
            if item.in_library
                && let Some((video, resume)) = &watching
            {
                let label = match (resume, episode(video)) {
                    (Some(p), _) => format!("Resume at {}", clock(*p)),
                    (None, Some((s, e))) if item.kind != "movie" => format!("Play S{s} E{e}"),
                    _ => "Play".into(),
                };
                if design::primary(ui, Some(design::Glyph::Play), &label).clicked() {
                    play_video = Some((*video).clone());
                }
                let versions = design::secondary(ui, Some(design::Glyph::Versions), "Versions");
                let known = self.versions.as_ref().filter(|(v, _)| v.id == video.id);
                if versions.clicked() && known.is_none() {
                    fetch = Some((*video).clone());
                }
                egui::Popup::menu(&versions).show(|ui| {
                    ui.set_min_width(300.);
                    match known {
                        Some((_, streams)) if streams.is_empty() => {
                            ui.weak("No supported versions.");
                        }
                        Some((_, streams)) => {
                            for stream in streams {
                                if ui.button(design::plain(&stream.title)).clicked() {
                                    play = Some(((*video).clone(), stream.clone(), *resume));
                                }
                            }
                        }
                        None => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.weak("Finding versions…");
                            });
                        }
                    }
                });
            } else if !item.in_library
                && item.kind == "movie"
                && design::primary(ui, Some(design::Glyph::Plus), "Request").clicked()
            {
                request = Some(None);
            }
            let index = self.saved.iter().position(|s| s.id == item.id && s.kind == item.kind);
            let (icon, text) =
                if index.is_some() { (design::Glyph::Check, "In my list") } else { (design::Glyph::Plus, "My list") };
            if design::secondary(ui, Some(icon), text).clicked() {
                if let Some(i) = index {
                    self.saved.remove(i);
                } else {
                    self.saved.insert(0, item.clone());
                }
                dirty = true;
            }
        });
        info.add_space(10.);
        if !item.subtitle.is_empty() {
            info.label(RichText::new(&item.subtitle).color(palette::MUTED));
        }
        info.add(
            egui::Label::new(
                RichText::new(&item.name).font(design::title((w * 0.045).clamp(32., 60.))).color(Color32::WHITE),
            )
            .truncate(),
        );
        info.label(RichText::new(if item.kind == "series" { "SERIES" } else { "MOVIE" }).color(ACCENT).strong());

        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(MARGIN as i8, 0)).show(ui, |ui| {
            ui.add_space(8.);
            self.status(ui);
            if !item.description.is_empty() {
                ui.set_max_width(ui.available_width().min(900.));
                ui.label(RichText::new(&item.description).size(16.));
            }
            if item.kind == "movie"
                && let Some(video) = &next
            {
                let watched = self.history.watched(&video.id);
                if ui.button(if watched { "Watched" } else { "Mark watched" }).clicked() {
                    toggle_watched(&mut self.history, self.session.as_ref().unwrap().0.clone(), item, video, watched);
                    dirty = true;
                }
            }
            if item.kind != "movie" {
                let seasons: std::collections::BTreeSet<_> = videos.iter().filter_map(|v| v.season).collect();
                ui.add_space(14.);
                ui.horizontal_wrapped(|ui| {
                    for season in seasons {
                        let name = if season == 0 { "Specials".to_owned() } else { format!("Season {season}") };
                        if design::tab(ui, &name, self.season == Some(season), false, false).clicked() {
                            self.season = Some(season);
                        }
                    }
                });
                for video in videos.iter().filter(|v| v.season == self.season || v.season.is_none()) {
                    ui.add_space(6.);
                    egui::Frame::NONE
                        .fill(palette::CARD)
                        .corner_radius(palette::RADIUS)
                        .inner_margin(egui::Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                let watched = self.history.watched(&video.id);
                                ui.label(RichText::new(&video.title).strong().color(Color32::WHITE));
                                if let Some(seconds) = self.history.resume(&video.id) {
                                    ui.colored_label(ACCENT, format!("Resume at {}", clock(seconds)));
                                } else if watched {
                                    ui.colored_label(ACCENT, "Watched");
                                }
                                let air_date = video.released.as_deref().and_then(requests::release_date);
                                let now = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_secs() as i64;
                                if let Some(date) = air_date.filter(|d| d.timestamp() > now) {
                                    ui.weak(format!("Airs {}", date.format("%d %b %Y")));
                                    return;
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if episode(video).is_some() && ui.button("Request").clicked() {
                                        request = Some(Some(video.clone()));
                                    }
                                    if ui.button(if watched { "Mark unwatched" } else { "Mark watched" }).clicked() {
                                        toggle_watched(
                                            &mut self.history,
                                            self.session.as_ref().unwrap().0.clone(),
                                            item,
                                            video,
                                            watched,
                                        );
                                        dirty = true;
                                    }
                                    if item.in_library
                                        && ui
                                            .add(
                                                egui::Button::new(RichText::new("Play").color(palette::ON_ACCENT))
                                                    .fill(ACCENT),
                                            )
                                            .clicked()
                                    {
                                        play_video = Some(video.clone());
                                    }
                                });
                            });
                            if !video.overview.is_empty() {
                                ui.weak(&video.overview);
                            }
                        });
                }
            }
            ui.add_space(16.);
            self.credits.show(ui, item, &self.session.as_ref().unwrap().0, &mut self.art);
        });
        let item = item.clone();
        self.details = Some(details);
        if dirty {
            self.persist();
        }
        if leave {
            self.back(&ctx);
            return;
        }
        if let Some((video, stream, resume)) = play {
            self.play(item.clone(), video, &stream, resume);
        }
        if let Some(video) = play_video {
            self.play_video(&ctx, video);
        }
        if let Some(video) = fetch {
            self.autoplay = false;
            self.start(&ctx, async move {
                let streams = video.streams().await?;
                Ok(Update::Versions(video, streams))
            });
        }
        if let Some(video) = request {
            self.request(&ctx, &item, video.as_ref());
        }
    }
    fn back(&mut self, ctx: &egui::Context) {
        self.error = None;
        self.notice = None;
        self.task = None;
        self.versions = None;
        self.autoplay = false;
        if self.details.take().is_some()
            || self.selected_row.take().is_some()
            || std::mem::take(&mut self.listing_saved)
        {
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
fn clock(seconds: f64) -> String {
    let s = seconds as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn toggle_watched(history: &mut History<Item>, hub: Hub, item: &Item, video: &Video, watched: bool) {
    if watched {
        history.forget(&video.id);
    } else {
        history.save(&item.id, &video.id, item.clone(), 1., 1.);
    }
    if let Some(mut report) = report_for(item, video) {
        report.action = if watched { "unwatched" } else { "watched" }.into();
        report.progress = if watched { 0. } else { 100. };
        tokio::spawn(async move {
            let _ = hub.scrobble(&report).await;
        });
    }
}

fn poster(ui: &mut Ui, art: &mut Art, item: &Item, w: f32) -> bool {
    ui.allocate_ui_with_layout(vec2(w, w * 1.5 + 44.), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_width(w);
        let (rect, hit) = ui.allocate_exact_size(vec2(w, w * 1.5), egui::Sense::click());
        let hot = hit.hovered() || hit.has_focus();
        if ui.is_rect_visible(rect) {
            let radius = palette::RADIUS;
            ui.painter().rect_filled(rect, radius, palette::CARD);
            if let Some(url) = &item.poster {
                art.paint_rounded(ui, rect, url, false, radius)
            } else {
                design::cover(ui, rect, &item.name);
            }
            if hot {
                ui.painter().rect_stroke(rect, radius, (2.5, ACCENT), egui::StrokeKind::Inside);
            }
        }
        hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &item.name));
        if hit.gained_focus() {
            hit.scroll_to_me(None);
        }
        ui.add_space(2.);
        let ink = if hot { Color32::WHITE } else { Color32::from_rgb(220, 222, 235) };
        let name =
            ui.add(egui::Label::new(RichText::new(&item.name).color(ink)).truncate().sense(egui::Sense::click()));
        if let Some(year) = &item.year {
            ui.label(RichText::new(year).small().color(palette::FAINT));
        }
        name.clicked() || hit.clicked()
    })
    .inner
}

/// Posters wrapped into as many columns as fit.
fn grid<'a>(ui: &mut Ui, art: &mut Art, items: impl Iterator<Item = &'a Item>, w: f32) -> Option<&'a Item> {
    let cols = ((ui.available_width() + 12.) / (w + 12.)).floor().max(1.) as usize;
    let items: Vec<_> = items.collect();
    let mut picked = None;
    for group in items.chunks(cols) {
        ui.horizontal(|ui| {
            for item in group {
                if poster(ui, art, item, w) {
                    picked = Some(*item);
                }
            }
        });
        ui.add_space(6.);
    }
    picked
}

enum Pick {
    Details,
    Play,
    Request,
    Together,
}

/// A title's artwork across the whole window, darkened on the left and the
/// bottom so text reads over it and the page below blends in.
fn backdrop(ui: &Ui, art: &mut Art, item: &Item, rect: egui::Rect) {
    if let Some(url) = item.background.as_ref().or(item.poster.as_ref()) {
        art.paint(ui, rect, url, true);
    } else {
        design::landscape(ui, rect);
    }
    let p = ui.painter();
    let left = rect.with_max_x(rect.left() + rect.width() * 0.7);
    design::fade_across(p, left, Color32::from_black_alpha(215), Color32::TRANSPARENT);
    let low = rect.with_min_y(rect.bottom() - rect.height() * 0.4);
    design::fade(p, low, Color32::TRANSPARENT, BASE);
    let top = rect.with_max_y(rect.top() + 110.);
    design::fade(p, top, Color32::from_black_alpha(150), Color32::TRANSPARENT);
}

/// The home page's featured banner, edge to edge under the menu bar.
fn hero(ui: &mut Ui, art: &mut Art, item: &Item, index: &mut usize, count: usize) -> Option<Pick> {
    let w = ui.available_width();
    let full = (w * 0.44).clamp(380., 600.);
    let (space, _) = ui.allocate_exact_size(vec2(w, full - BAR - 12.), egui::Sense::hover());
    let rect = egui::Rect::from_min_max(
        egui::pos2(space.left() - MARGIN, space.top() - BAR - 12.),
        egui::pos2(space.right() + MARGIN, space.bottom()),
    );
    backdrop(ui, art, item, rect);
    let width = (w * 0.5).clamp(320., 640.);
    let content = egui::Rect::from_min_max(
        egui::pos2(space.left(), rect.top() + BAR + 20.),
        egui::pos2(space.left() + width, space.bottom() - 30.),
    );
    let mut ui =
        ui.new_child(egui::UiBuilder::new().max_rect(content).layout(egui::Layout::bottom_up(egui::Align::Min)));
    let mut pick = None;
    ui.horizontal(|ui| {
        if item.in_library {
            if design::primary(ui, Some(design::Glyph::Play), "Play").clicked() {
                pick = Some(Pick::Play);
            }
        } else if item.kind == "movie" && design::primary(ui, Some(design::Glyph::Plus), "Request").clicked() {
            pick = Some(Pick::Request);
        }
        if design::secondary(ui, Some(design::Glyph::Info), "Details").clicked() {
            pick = Some(Pick::Details);
        }
        if design::secondary(ui, Some(design::Glyph::People), "Watch together").clicked() {
            pick = Some(Pick::Together);
        }
    });
    ui.add_space(10.);
    if !item.description.is_empty() {
        let mut job = egui::text::LayoutJob::single_section(
            item.description.clone(),
            egui::TextFormat::simple(egui::FontId::proportional(15.5), Color32::from_rgb(215, 218, 232)),
        );
        job.wrap.max_rows = 3;
        job.wrap.max_width = width;
        ui.label(job);
    }
    if !item.subtitle.is_empty() {
        ui.label(RichText::new(&item.subtitle).color(palette::MUTED));
    }
    ui.add(
        egui::Label::new(
            RichText::new(&item.name).font(design::title((w * 0.048).clamp(34., 64.))).color(Color32::WHITE),
        )
        .truncate(),
    )
    .on_hover_text(&item.name);
    ui.label(RichText::new(if item.kind == "series" { "SERIES" } else { "MOVIE" }).color(ACCENT).strong());
    if count > 1 {
        let (dash, gap) = (24., 6.);
        let total = count as f32 * (dash + gap) - gap;
        let y = space.bottom() - 40.;
        for i in 0..count {
            let x = space.right() - total + i as f32 * (dash + gap);
            let hit_rect = egui::Rect::from_min_size(egui::pos2(x, y - 8.), vec2(dash, 16.));
            let hit = ui.interact(hit_rect, ui.scope_id().with(("hero-dash", i)), egui::Sense::click());
            let on = i == *index % count;
            let ink = if on { Color32::WHITE } else { Color32::from_white_alpha(if hit.hovered() { 150 } else { 70 }) };
            ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(x, y - 2.), vec2(dash, 4.)), 2., ink);
            if hit.on_hover_text(format!("Title {} of {count}", i + 1)).clicked() {
                *index = i;
            }
        }
    }
    pick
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
        ui.painter().rect_filled(ui.max_rect(), 0., BASE);
        if self.session.as_ref().is_some_and(|(h, _)| h.revoked()) {
            self.logout(true);
        }
        if self.session.is_none() {
            match self.restoring {
                Some(since) => Self::opening(ui, since),
                None => self.login(ui),
            }
            return;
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
        if self.task.is_none() && ui.input(|i| i.viewport().fullscreen == Some(true)) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        // Escape closes an open menu before it leaves the page.
        let menu = egui::Popup::is_any_open(ui.ctx()) || self.requests.dialog_open();
        if ui.input(|i| {
            i.key_pressed(egui::Key::Escape) && !menu
                || i.pointer.button_clicked(egui::PointerButton::Extra1)
                || i.modifiers.alt && i.key_pressed(egui::Key::ArrowLeft)
        }) {
            self.back(ui.ctx());
        }
        if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::K)) {
            self.focus_search = true;
        }
        let screen = ui.max_rect();
        // The featured banner and a title's artwork run under the menu bar.
        let under_bar = self.details.is_some() || self.at_home();
        let mut pane = ui.new_child(egui::UiBuilder::new().max_rect(screen));
        pane.set_clip_rect(screen);
        if self.page == "Requests" && self.details.is_none() {
            // Its title and tabs stay put while its lists scroll.
            pane.add_space(BAR);
            let (hub, config) = self.session.as_ref().unwrap();
            let width = f32::from(self.preferences.poster_width);
            self.requests.page(&mut pane, hub, config, &mut self.art, width);
            self.menu_bar(ui, screen);
            self.after_page(ui.ctx());
            return;
        }
        ScrollArea::vertical()
            .id_salt((self.page, self.details.is_some(), self.selected_row, self.listing_saved))
            .auto_shrink(false)
            .show(&mut pane, |ui| {
                if !under_bar {
                    ui.add_space(BAR + 12.);
                }
                let side = if self.details.is_some() { 0. } else { MARGIN };
                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(side as i8, 0)).show(ui, |ui| {
                    if SETTINGS.iter().any(|(_, pages)| pages.contains(&self.page)) {
                        self.settings(ui);
                        ui.add_space(40.);
                        return;
                    }
                    if !under_bar {
                        self.status(ui);
                    }
                    let (_, config) = self.session.as_ref().unwrap();
                    match self.page {
                        "Watch together" => {
                            self.room.panel(ui, config);
                            self.voice.ui(ui);
                        }
                        _ if self.details.is_some() => self.title(ui),
                        _ => self.library(ui),
                    }
                    ui.add_space(40.);
                });
            });
        if self.details.is_none() {
            self.menu_bar(ui, screen);
        }
        self.after_page(ui.ctx());
    }

    /// The request dialog, and what it, a notice or the Requests page opened.
    fn after_page(&mut self, ctx: &egui::Context) {
        self.requests.show_dialog(ctx, &self.session.as_ref().unwrap().0, &mut self.art);
        match self.requests.take_open() {
            Some(requests::Open::Title(item)) => {
                self.clear_page();
                self.start(ctx, async move {
                    let found = item.look_up().await?;
                    Ok(Update::Videos(found.item, found.videos))
                });
            }
            Some(requests::Open::Play(item, videos, video)) => self.start(ctx, async move {
                let streams = video.streams().await?;
                Ok(Update::Start(item, videos, video, streams))
            }),
            None => {}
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
        fonts::install(&ctx);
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
    async fn saved_sign_in_never_flashes_the_form() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let shows_form = |app: &mut Desktop| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1160., 740.))),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.render(ui));
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
            output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Welcome back"))
        };
        let (answer, task) = oneshot::channel();
        let now = std::time::Instant::now();
        let mut app = Desktop { restoring: Some(now), task: Some(task), ..Desktop::default() };
        assert!(!shows_form(&mut app));
        app.restoring = now.checked_sub(Duration::from_secs(5));
        assert!(!shows_form(&mut app));
        // A refused or failed check falls back to the form, with the reason.
        assert!(answer.send(Err("offline".into())).is_ok());
        assert!(shows_form(&mut app));
        assert_eq!(app.error.as_deref(), Some("offline"));
    }

    #[tokio::test]
    async fn every_settings_page_draws_and_leaves_choices_alone() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        design::theme(&ctx);
        for size in [vec2(600., 460.), vec2(1160., 740.)] {
            for page in SETTINGS[1].1 {
                let mut app = Desktop { page, ..Desktop::default() };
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
