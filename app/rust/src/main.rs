use couchmates_core::api::{AppConfig, MediaRequests, Profile};
use couchmates_desktop::{
    art::Art,
    catalog::{self, Item, Row, Stream, Video},
    history::History,
    hub::Hub,
    player::Player,
};
use eframe::egui::{self, Color32, RichText, ScrollArea, Ui, vec2};
use std::{future::Future, time::Duration};
use tokio::sync::oneshot;

const BASE: Color32 = Color32::from_rgb(16, 19, 26);
const ACCENT: Color32 = Color32::from_rgb(255, 190, 100);

fn main() -> eframe::Result {
    let runtime = tokio::runtime::Runtime::new().expect("start desktop workers");
    let _guard = runtime.enter();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1160., 740.]).with_min_inner_size([600., 460.]),
        ..Default::default()
    };
    eframe::run_native(
        "Couchmates",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            Ok(Box::new(Desktop::default()))
        }),
    )
}

enum Update {
    SignedIn(Hub, Box<AppConfig>),
    Browse(Vec<Row>),
    Videos(Item, Vec<Video>),
    Versions(Video, Vec<Stream>),
    Requests(MediaRequests),
    Profile(Profile),
}

struct Playing {
    item: Item,
    video: Video,
    player: Player,
    resume: Option<f64>,
    preview: Option<f64>,
}
#[derive(Default)]
struct Desktop {
    address: String,
    username: String,
    password: String,
    session: Option<(Hub, Box<AppConfig>)>,
    task: Option<oneshot::Receiver<Result<Update, String>>>,
    error: Option<String>,
    query: String,
    rows: Vec<Row>,
    saved: Vec<Item>,
    listing_saved: bool,
    details: Option<(Item, Vec<Video>)>,
    versions: Option<(Video, Vec<Stream>)>,
    requests: Option<MediaRequests>,
    profile: Option<Profile>,
    art: Art,
    playing: Option<Playing>,
    history: History<Item>,
    searching: bool,
}

impl Desktop {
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
        self.requests = None;
        self.profile = None;
        self.details = None;
        self.versions = None;
        self.listing_saved = false;
    }

    fn browse(&mut self, ctx: &egui::Context, query: String) {
        self.clear_page();
        let config = self.session.as_ref().unwrap().1.clone();
        self.searching = !query.trim().is_empty();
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
                self.session = Some((hub, config));
                self.browse(ctx, String::new());
            }
            Ok(Update::Browse(rows)) => self.rows = rows,
            Ok(Update::Videos(item, videos)) => self.details = Some((item, videos)),
            Ok(Update::Versions(video, streams)) => self.versions = Some((video, streams)),
            Ok(Update::Requests(board)) => self.requests = Some(board),
            Ok(Update::Profile(profile)) => self.profile = Some(profile),
        }
    }

    fn login(&mut self, ui: &mut Ui) {
        ui.add_space(((ui.available_height() - 390.) * 0.42).max(0.));
        ui.vertical_centered(|ui| {
            ui.set_max_width(360.);
            ui.heading(RichText::new("Couchmates").size(34.).color(ACCENT));
            ui.label("Sign in to your Hub");
            ui.add_space(12.);
            ui.add_enabled_ui(self.task.is_none(), |ui| {
                for (name, field, secret) in [
                    ("Hub address", &mut self.address, false),
                    ("Username", &mut self.username, false),
                    ("Password", &mut self.password, true),
                ] {
                    let label = ui.label(name);
                    ui.add_sized(
                        [340., 36.],
                        egui::TextEdit::singleline(field).password(secret).hint_text(if name == "Hub address" {
                            "https://hub.example.com"
                        } else {
                            ""
                        }),
                    )
                    .labelled_by(label.id);
                }
                ui.add_space(10.);
                if (ui
                    .add_sized(
                        [340., 40.],
                        egui::Button::new(RichText::new("Sign in").strong().color(BASE)).fill(ACCENT),
                    )
                    .clicked()
                    || (ui.is_enabled() && ui.input(|i| i.key_pressed(egui::Key::Enter))))
                    && self.task.is_none()
                {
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
        });
    }

    fn navigation(&mut self, ui: &mut Ui) {
        let hub = self.session.as_ref().unwrap().0.clone();
        ui.horizontal_wrapped(|ui| {
            ui.heading(RichText::new("Couchmates").color(ACCENT));
            if ui.button("Home").clicked() {
                self.browse(ui.ctx(), String::new())
            }
            if ui.button("My list").clicked() {
                self.clear_page();
                self.listing_saved = true
            }
            if ui.button("Requests").clicked() {
                self.clear_page();
                let hub = hub.clone();
                self.start(ui.ctx(), async move { hub.requests().await.map(Update::Requests) });
            }
            if ui.button("Profile").clicked() {
                self.clear_page();
                let hub = hub.clone();
                self.start(ui.ctx(), async move { hub.profile().await.map(Update::Profile) });
            }
            if ui.button("Sign out").clicked() {
                *self = Self { address: self.address.clone(), ..Default::default() };
                tokio::spawn(async move {
                    let _ = hub.logout().await;
                });
            }
        });
        if self.session.is_none() {
            return;
        }
        ui.horizontal(|ui| {
            let input =
                ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Movies and shows").desired_width(260.));
            if ui.button("Search").clicked() || input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.browse(ui.ctx(), self.query.clone());
            }
        });
        ui.separator();
    }

    fn library(&mut self, ui: &mut Ui) {
        let mut selected = None;
        let saved;
        let mut shelves: Vec<&Row> = Vec::new();
        let continuing = Row { title: "Continue watching".into(), items: self.history.continuing().cloned().collect() };
        if !self.searching && !self.listing_saved && !continuing.items.is_empty() {
            shelves.push(&continuing);
        }
        let rows = if self.listing_saved {
            saved = vec![Row { title: "My list · this session".into(), items: self.saved.clone() }];
            &saved
        } else {
            &self.rows
        };
        if let Some(item) = rows.iter().flat_map(|r| &r.items).next() {
            if hero(ui, &mut self.art, item, true) {
                selected = Some(item.clone())
            }
        } else if self.task.is_none() && self.error.is_none() {
            ui.label(if self.listing_saved {
                "Open a title to add it to your list for this session."
            } else {
                "No titles found."
            });
        }
        shelves.extend(rows);
        for (index, row) in shelves.into_iter().enumerate() {
            ui.add_space(12.);
            ui.heading(&row.title);
            ScrollArea::horizontal().id_salt(("shelf", index)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for item in &row.items {
                        ui.allocate_ui_with_layout(vec2(142., 244.), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_width(142.);
                            let (rect, response) = ui.allocate_exact_size(vec2(142., 206.), egui::Sense::click());
                            if ui.is_rect_visible(rect) {
                                ui.painter().rect_filled(rect, 6., Color32::from_rgb(35, 40, 53));
                                if let Some(url) = &item.poster {
                                    self.art.paint(ui, rect, url, false)
                                }
                                if response.hovered() || response.has_focus() {
                                    ui.painter().rect_stroke(rect, 6., (2., ACCENT), egui::StrokeKind::Inside);
                                }
                            }
                            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &item.name));
                            if ui.add(egui::Label::new(&item.name).truncate().sense(egui::Sense::click())).clicked()
                                || response.clicked()
                            {
                                selected = Some(item.clone())
                            }
                        });
                    }
                });
            });
        }
        if let Some(item) = selected {
            self.start(ui.ctx(), async move {
                let videos = item.details().await?;
                Ok(Update::Videos(item, videos))
            })
        }
    }

    fn title(&mut self, ui: &mut Ui) {
        if ui.button("Back").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.task = None;
            self.error = None;
            if self.versions.take().is_none() {
                self.details = None
            }
            return;
        }
        let (item, videos) = self.details.as_ref().unwrap();
        hero(ui, &mut self.art, item, false);
        let index = self.saved.iter().position(|s| s.id == item.id && s.kind == item.kind);
        if ui.button(if index.is_some() { "Remove from my list" } else { "Add to my list" }).clicked() {
            if let Some(i) = index {
                self.saved.remove(i);
            } else {
                self.saved.push(item.clone())
            }
        }
        ui.label(&item.description);
        if let Some((video, streams)) = &self.versions {
            ui.heading(&video.title);
            if streams.is_empty() {
                ui.label("No supported streams available.");
            }
            let resume = self.history.resume(&video.id);
            let action = resume.map(|p| format!("Resume at {}", clock(p))).unwrap_or_else(|| "Play".into());
            for stream in streams {
                if ui.button(format!("{action}   ·   {}", stream.title)).clicked() {
                    match Player::open(&stream.url) {
                        Ok(player) => {
                            self.playing = Some(Playing {
                                item: item.clone(),
                                video: video.clone(),
                                player,
                                resume,
                                preview: None,
                            });
                            self.error = None
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
            }
        } else {
            if videos.is_empty() {
                ui.label("No videos available.");
            }
            for video in videos {
                if ui.button(format!("Find streams   ·   {}", video.title)).clicked() {
                    let video = video.clone();
                    self.start(ui.ctx(), async move {
                        let streams = video.streams().await?;
                        Ok(Update::Versions(video, streams))
                    });
                    break;
                }
            }
        }
    }

    fn playback(&mut self, ui: &mut Ui) {
        if let Some(Playing { item, video, player, resume, preview }) = &mut self.playing {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
            let mut stop = player.finished();
            ui.horizontal_wrapped(|ui| {
                ui.strong(&video.title);
                if let (Some(pos), Some(total)) = (player.position(), player.duration()) {
                    if let Some(target) = resume.take() {
                        if target < total {
                            player.seek_to(target);
                        }
                    } else if pos > 0. {
                        self.history.save(&item.id, &video.id, item.clone(), pos, total);
                    }
                    let mut value = preview.unwrap_or(pos);
                    let slider = ui.add(egui::Slider::new(&mut value, 0.0..=total).show_value(false).text("Seek"));
                    if slider.dragged() {
                        *preview = Some(value);
                    } else if slider.drag_stopped() || slider.changed() {
                        *preview = None;
                        player.seek_to(value);
                    }
                    ui.label(format!("{} / {}", clock(value), clock(total)));
                }
                if ui.button("−10 s").clicked() {
                    player.seek_relative(-10);
                }
                if ui.button("Play / pause").clicked() {
                    player.toggle_pause();
                }
                if ui.button("+10 s").clicked() {
                    player.seek_relative(10);
                }
                stop |= ui.button("Stop").clicked();
            });
            if stop {
                if player.failed() {
                    self.error = Some("Playback failed. Try a different version.".into());
                }
                self.playing = None
            }
        }
    }

    fn content(&mut self, ui: &mut Ui) {
        if let Some(board) = &self.requests {
            ui.heading("Requests");
            if board.requests.is_empty() {
                ui.label("No requests yet.");
            }
            for req in &board.requests {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(&req.name);
                    if let (Some(s), Some(e)) = (req.season, req.episode) {
                        ui.label(format!("S{s} E{e}"));
                    }
                    ui.colored_label(ACCENT, &req.status);
                    if req.mine {
                        ui.label("Requested by you");
                    }
                });
                if let Some(note) = &req.note {
                    ui.label(note);
                }
            }
        } else if let Some(profile) = &self.profile {
            ui.heading(&profile.user.name);
            ui.strong("Signed-in devices");
            for device in &profile.devices {
                ui.horizontal(|ui| {
                    ui.label(&device.name);
                    if device.current {
                        ui.colored_label(ACCENT, "This device");
                    }
                });
            }
        } else if self.details.is_some() {
            self.title(ui)
        } else {
            self.library(ui)
        }
    }
}

fn clock(seconds: f64) -> String {
    let s = seconds as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn hero(ui: &mut Ui, art: &mut Art, item: &Item, show_details: bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 224.), egui::Sense::hover());
    if let Some(url) = &item.background {
        art.paint(ui, rect, url, true)
    }
    let mut content = rect.shrink(20.);
    content.set_width((rect.width() * 0.52).max(260.));
    ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
        ui.add_space(30.);
        ui.colored_label(ACCENT, item.kind.to_uppercase());
        ui.add(egui::Label::new(RichText::new(&item.name).size(30.).strong()).truncate());
        ui.add_space(12.);
        show_details && ui.button("View details").clicked()
    })
    .inner
}

impl eframe::App for Desktop {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.render(ui);
    }
}

impl Desktop {
    fn render(&mut self, ui: &mut Ui) {
        self.receive(ui.ctx());
        egui::Frame::new().fill(BASE).inner_margin(18).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            for style in [egui::TextStyle::Body, egui::TextStyle::Button] {
                ui.style_mut().text_styles.insert(style, egui::FontId::proportional(16.));
            }
            ui.visuals_mut().override_text_color = Some(Color32::from_rgb(224, 229, 239));
            ui.spacing_mut().item_spacing = vec2(12., 8.);
            ui.spacing_mut().button_padding = vec2(12., 8.);
            if self.session.is_some() {
                self.navigation(ui)
            }
            self.playback(ui);
            if self.task.is_some() {
                ui.spinner();
            }
            if let Some(error) = &self.error {
                ui.colored_label(Color32::LIGHT_RED, error);
            }
            if self.session.is_none() {
                ScrollArea::vertical().show(ui, |ui| self.login(ui));
            } else {
                ScrollArea::vertical()
                    .id_salt((
                        "page",
                        self.details.is_some(),
                        self.listing_saved,
                        self.requests.is_some(),
                        self.profile.is_some(),
                    ))
                    .show(ui, |ui| self.content(ui));
            }
        });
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
