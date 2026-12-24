//! Account and social pages. Jobs belong to one signed-in desktop session.
//! Dropping a session closes the receivers and stops outstanding HTTP work.
mod alerts;
mod upcoming;
use crate::{form, hub::Hub};
use couchmates_core::{api::*, rules};
use eframe::egui::{self, Color32, RichText, TextEdit, Ui};
use std::{
    future::Future,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::oneshot;
pub use upcoming::date as release_date;

const GOLD: Color32 = crate::palette::ACCENT;
const MUTED: Color32 = Color32::from_rgb(171, 181, 201);
const GREEN: Color32 = Color32::from_rgb(117, 220, 175);
const ALERT: Color32 = Color32::from_rgb(255, 152, 148);

type Job<T> = Option<oneshot::Receiver<Result<T, String>>>;

fn launch<T: Send + 'static>(
    ctx: &egui::Context,
    job: impl Future<Output = Result<T, String>> + Send + 'static,
) -> Job<T> {
    let (mut tx, rx) = oneshot::channel();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        tokio::select! {
            _=tx.closed()=>{},
            answer=job=>{let _=tx.send(answer); ctx.request_repaint();}
        }
    });
    Some(rx)
}

fn take<T>(job: &mut Job<T>) -> Option<Result<T, String>> {
    let answer = match job.as_mut()?.try_recv() {
        Ok(r) => r,
        Err(oneshot::error::TryRecvError::Empty) => return None,
        Err(_) => Err("The background task stopped. Try again.".into()),
    };
    *job = None;
    Some(answer)
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64
}

fn age(t: i64) -> String {
    let seconds = now().saturating_sub(t);
    match seconds {
        ..60 => "Just now".into(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86400 => format!("{} h ago", seconds / 3600),
        _ => format!("{} d ago", seconds / 86400),
    }
}

fn confirmed(ui: &mut Ui, label: &str) -> bool {
    ui.menu_button(label, |ui| {
        let accepted = ui.button(RichText::new(format!("Confirm {label}")).color(ALERT)).clicked();
        if accepted || ui.button("Cancel").clicked() {
            ui.close();
        }
        accepted
    })
    .inner
    .unwrap_or(false)
}

fn service_name(service: &str) -> &str {
    match service {
        "trakt" => "Trakt",
        "simkl" => "Simkl",
        other => other,
    }
}

async fn prepare(path: std::path::PathBuf) -> Result<Vec<u8>, String> {
    tokio::task::spawn_blocking(move || crate::photo::prepare(&path)).await.map_err(|_| "Unable to prepare photo.")?
}

struct Link {
    service: TrackerRequest,
    token: TrackerLinkStart,
    expires: Instant,
    next: Instant,
}

enum Reply {
    Board(MediaRequests),
    Profile(Profile),
    Trackers(TrackersResponse),
    Link(TrackerRequest, TrackerLinkStart),
    Poll(TrackerLinkPoll),
    Done(&'static str),
}

#[derive(Default)]
pub struct Community {
    page: String,
    job: Job<Reply>,
    error: Option<String>,
    notice: Option<String>,
    refresh: bool,
    profile: Option<Profile>,
    /// The picture shown for the user: its path, then its download or texture.
    portrait: Option<(String, Job<egui::ColorImage>, Option<egui::TextureHandle>)>,
    photo: Job<Vec<u8>>,
    preview: Option<(egui::TextureHandle, Vec<u8>)>,
    name: String,
    current_password: String,
    password: String,
    confirm_password: String,
    board: Option<MediaRequests>,
    alerts: alerts::Alerts,
    selected: Option<MediaRequest>,
    upcoming: upcoming::Upcoming,
    filter: usize,
    search: String,
    trackers: Option<TrackersResponse>,
    link: Option<Link>,
}

fn open(row: &MediaRequest) -> bool {
    matches!(row.status.as_str(), request_status::PENDING | request_status::APPROVED)
}

fn join(row: &MediaRequest) -> Option<MediaRequestCreate> {
    if row.mine || !open(row) || !(row.kind == "movie" || (row.season.is_some() && row.episode.is_some())) {
        return None;
    }
    Some(MediaRequestCreate {
        kind: row.kind.clone(),
        title_id: row.title_id.clone(),
        name: row.name.clone(),
        year: row.year.clone(),
        poster: row.poster.clone(),
        season: row.season,
        episode: row.episode,
        episode_title: row.episode_title.clone(),
    })
}

fn ranked(rows: &MediaRequests, filter: usize, query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    let mut ids: Vec<_> = rows
        .requests
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            let visible = match filter {
                1 => r.mine,
                2 => open(r),
                3 => r.status == request_status::ADDED,
                _ => true,
            };
            visible && (q.is_empty() || r.name.to_lowercase().contains(&q))
        })
        .map(|(i, _)| i)
        .collect();
    ids.sort_by_key(|i| {
        let r = &rows.requests[*i];
        (!open(r), std::cmp::Reverse(if open(r) { r.requested_by.len() } else { 0 }), std::cmp::Reverse(r.updated_at))
    });
    ids
}

impl Community {
    /// Called on every frame while signed in.
    pub fn tick(&mut self, ctx: &egui::Context, hub: &Hub) {
        self.tick_alerts(ctx, hub);
    }

    pub fn refresh_requests(&mut self) {
        self.board = None;
        self.alerts.invalidate();
        if self.page == "Requests" {
            self.refresh = true;
        }
    }

    fn receive(&mut self) {
        let Some(result) = take(&mut self.job) else { return };
        match result {
            Err(err) => {
                self.error = Some(err);
                self.link = None;
            }
            Ok(reply) => {
                self.error = None;
                match reply {
                    Reply::Board(board) => {
                        self.apply_board(board);
                        self.upcoming = Default::default();
                    }
                    Reply::Profile(p) => {
                        self.name = p.user.name.clone();
                        self.profile = Some(p);
                    }
                    Reply::Trackers(trackers) => self.trackers = Some(trackers),
                    Reply::Link(service, token) => {
                        let now = Instant::now();
                        self.link = Some(Link {
                            service,
                            next: now + Duration::from_secs(token.interval.clamp(2, 300)),
                            expires: now + Duration::from_secs(token.expires_in.min(86400)),
                            token,
                        });
                    }
                    Reply::Poll(poll) => {
                        if poll.status == "pending" {
                            if let Some(l) = &mut self.link {
                                l.next = Instant::now() + Duration::from_secs(l.token.interval.clamp(2, 300));
                            }
                        } else {
                            self.link = None;
                            if poll.status == "linked" {
                                self.notice = Some("Account linked.".into());
                                self.refresh = true;
                            } else {
                                self.error = Some(
                                    "Authorization expired or was declined. Start again to get a new code.".into(),
                                );
                            }
                        }
                    }
                    Reply::Done(text) => {
                        self.notice = Some(text.into());
                        self.refresh = true;
                    }
                }
            }
        }
    }

    fn load(&mut self, ctx: &egui::Context, hub: &Hub) {
        self.refresh = false;
        let h = hub.clone();
        self.job = match self.page.as_str() {
            "Profile" | "Password and devices" => launch(ctx, async move { h.profile().await.map(Reply::Profile) }),
            "Requests" => launch(ctx, async move { h.requests().await.map(Reply::Board) }),
            "Trackers" => launch(ctx, async move { h.trackers().await.map(Reply::Trackers) }),
            _ => None,
        };
    }

    pub fn show(&mut self, ui: &mut Ui, hub: &Hub, config: &AppConfig, page: &str) {
        if self.page != page {
            self.page = page.to_owned();
            self.job = None;
            self.error = None;
            self.notice = None;
            self.link = None;
            self.photo = None;
            self.preview = None;
            self.current_password.clear();
            self.password.clear();
            self.confirm_password.clear();
            self.refresh = true;
        }
        self.receive();
        ui.spacing_mut().item_spacing = egui::vec2(10., 8.);
        ui.spacing_mut().button_padding = egui::vec2(12., 7.);
        let settings = matches!(page, "Profile" | "Password and devices" | "Trackers");
        ui.horizontal_wrapped(|ui| {
            if settings {
                form::title(ui, page);
                if self.job.is_some() {
                    ui.spinner();
                } else if self.error.is_some() && form::button(ui, "Try again") {
                    self.error = None;
                    self.refresh = true;
                }
                return;
            }
            ui.heading(RichText::new(page).size(30.).strong());
            if self.job.is_some() {
                ui.spinner();
            } else if ui.button("Refresh").clicked() {
                self.notice = None;
                self.refresh = true;
            }
        });
        if let Some(err) = &self.error {
            ui.colored_label(ALERT, err);
        }
        if let Some(note) = &self.notice {
            ui.colored_label(GREEN, note);
        }
        if self.refresh && self.job.is_none() {
            self.load(ui.ctx(), hub);
        }
        ui.push_id(page, |ui| match page {
            "Profile" => self.account(ui, hub),
            "Password and devices" => self.security(ui, hub),
            "Requests" => self.requests(ui, hub, config),
            "Trackers" => self.tracking(ui, hub),
            _ => {}
        });
        if self.refresh && self.job.is_none() {
            ui.ctx().request_repaint();
        }
    }

    fn requests(&mut self, ui: &mut Ui, hub: &Hub, config: &AppConfig) {
        let Some(board) = &self.board else { return };
        self.alerts.seen();
        ui.horizontal_wrapped(|ui| {
            for (i, label) in ["All requests", "Mine", "Waiting", "Added", "Coming soon"].iter().enumerate() {
                ui.selectable_value(&mut self.filter, i, *label);
            }
            ui.add(TextEdit::singleline(&mut self.search).hint_text("Filter by title").desired_width(190.));
        });
        if self.filter == 4 {
            if let Some(row) = self.upcoming.show(ui, config, board, &self.search) {
                self.selected = Some(row);
            }
            return;
        }
        let mut rows = ranked(board, self.filter, &self.search);
        if self.filter < 2 {
            self.alerts.filters(ui, board);
            rows.retain(|i| !self.alerts.hidden(&board.requests[*i]));
        }
        if rows.is_empty() {
            ui.label(if board.requests.is_empty() { "No requests yet." } else { "No matching requests." });
        }
        for i in rows {
            let row = &board.requests[i];
            ui.separator();
            ui.push_id(&row.id, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let (label, color) = match row.status.as_str() {
                        "pending" => ("Requested", GOLD),
                        "approved" => ("Approved", GREEN),
                        "declined" => ("Declined", ALERT),
                        "added" => ("Added", GREEN),
                        _ => ("Unknown", MUTED),
                    };
                    ui.label(RichText::new(label.to_uppercase()).color(color).size(12.).strong());
                    if ui.button(RichText::new(&row.name).size(19.).strong()).clicked() {
                        self.selected = Some(row.clone());
                    }
                    if let Some(year) = &row.year {
                        ui.colored_label(MUTED, year);
                    }
                    if let (Some(s), Some(e)) = (row.season, row.episode) {
                        ui.strong(format!("S{s:02} E{e:02}"));
                        if let Some(title) = &row.episode_title {
                            ui.label(title);
                        }
                    }
                });
                if let Some(note) = &row.note {
                    ui.label(note);
                }
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(MUTED, format!("{}   ·   {}", row.requested_by.join(", "), age(row.updated_at)));
                    if row.mine {
                        ui.colored_label(GOLD, "Yours");
                    }
                    if self.job.is_none() {
                        let h = hub.clone();
                        if row.mine && open(row) && confirmed(ui, "Withdraw") {
                            let id = row.id.clone();
                            self.job = launch(ui.ctx(), async move {
                                h.withdraw_request(&MediaRequestCancel { id }).await?;
                                Ok(Reply::Done("Request withdrawn."))
                            });
                        } else if let Some(body) = join(row)
                            && ui.button("I want it too").clicked()
                        {
                            self.job = launch(ui.ctx(), async move {
                                h.ask_for_title(&body).await?;
                                Ok(Reply::Done("You joined the request."))
                            });
                        }
                    }
                });
            });
        }
    }

    /// The signed-in user, with any change made since sign-in.
    pub fn me<'a>(&'a self, config: &'a AppConfig) -> &'a UserInfo {
        self.profile.as_ref().map_or(&config.user, |p| &p.user)
    }

    /// The signed-in user's picture, once it has arrived from the Hub.
    pub fn picture(&mut self, ctx: &egui::Context, hub: &Hub, config: &AppConfig) -> Option<egui::TextureId> {
        let Some(path) = self.me(config).photo.clone() else {
            self.portrait = None;
            return None;
        };
        if self.portrait.as_ref().is_none_or(|(known, ..)| *known != path) {
            let (h, from) = (hub.clone(), path.clone());
            let job = launch(ctx, async move {
                let bytes = h.photo(&from).await.ok_or("")?;
                tokio::task::spawn_blocking(move || crate::photo::pixels(&bytes))
                    .await
                    .ok()
                    .flatten()
                    .ok_or_else(String::new)
            });
            self.portrait = Some((path, job, None));
        }
        let (_, job, texture) = self.portrait.as_mut()?;
        if let Some(Ok(pixels)) = take(job) {
            *texture = Some(ctx.load_texture("Profile photo", pixels, egui::TextureOptions::LINEAR));
        }
        texture.as_ref().map(|t| t.id())
    }

    fn account(&mut self, ui: &mut Ui, hub: &Hub) {
        let Some(profile) = &self.profile else { return };
        let ready = self.job.is_none();
        let mut chosen = None;
        if ready {
            chosen = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned()));
        }
        if let Some(result) = take(&mut self.photo) {
            match result {
                Err(e) => self.error = Some(e).filter(|e| !e.is_empty()),
                Ok(bytes) => {
                    if let Some(pixels) = crate::photo::pixels(&bytes) {
                        let texture =
                            ui.ctx().load_texture("Profile photo preview", pixels, egui::TextureOptions::LINEAR);
                        self.preview = Some((texture, bytes));
                    }
                }
            }
        }
        let current = self.portrait.as_ref().and_then(|(_, _, texture)| texture.as_ref());
        let picture = self.preview.as_ref().map(|(texture, _)| texture).or(current).map(|t| t.id());
        let mut browse = false;
        let mut close = false;
        ui.add_space(14.);
        ui.horizontal(|ui| {
            const RADIUS: f32 = 56.;
            let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(RADIUS * 2.), egui::Sense::hover());
            form::face(ui.painter(), r.center(), RADIUS, &profile.user.name, picture);
            ui.add_space(14.);
            ui.vertical(|ui| {
                ui.add_space(8.);
                ui.spacing_mut().item_spacing.y = 2.;
                let name = RichText::new(&profile.user.name).size(24.).strong().color(Color32::WHITE);
                ui.add(egui::Label::new(name).truncate());
                if self.preview.is_some() {
                    form::hint(ui, "Everyone on your Hub will see this photo.");
                } else if let Some(username) = &profile.user.username {
                    form::hint(ui, &format!("Signs in as {username}"));
                }
                ui.add_space(12.);
                ui.horizontal(|ui| {
                    if self.photo.is_some() {
                        ui.spinner();
                    } else if let Some((_, bytes)) = &self.preview {
                        if form::primary(ui, "Use this photo", ready) {
                            use base64::Engine;
                            let image = base64::engine::general_purpose::STANDARD.encode(bytes);
                            let h = hub.clone();
                            self.job = launch(ui.ctx(), async move {
                                h.upload_photo(&ProfilePhotoUpload { image }).await.map(Reply::Profile)
                            });
                            close = true;
                        }
                        close |= form::button(ui, "Cancel");
                    } else {
                        let has = profile.user.photo.is_some();
                        browse = form::button(ui, if has { "Change photo" } else { "Add a photo" });
                        if has && form::confirm(ui, "Remove", "Your initial shows instead of the photo.") && ready {
                            let h = hub.clone();
                            self.job = launch(ui.ctx(), async move { h.remove_photo().await.map(Reply::Profile) });
                        }
                    }
                });
            });
        });
        if close {
            self.preview = None;
        }
        if browse {
            // Opened here, on the window's own thread. An empty error means
            // the user closed the dialog.
            let dialog = rfd::AsyncFileDialog::new()
                .set_title("Choose a profile photo")
                .add_filter("Photos", &["jpg", "jpeg", "png", "webp"])
                .pick_file();
            self.error = None;
            self.photo = launch(ui.ctx(), async move {
                let file = dialog.await.ok_or("")?;
                prepare(file.path().to_owned()).await
            });
        } else if let Some(path) = chosen {
            self.preview = None;
            self.error = None;
            self.photo = launch(ui.ctx(), prepare(path));
        }
        ui.add_space(18.);
        ui.spacing_mut().item_spacing.y = 0.;
        form::row(ui, "Display name", "What friends see.", |ui| {
            let name = self.name.trim();
            let changed = ready && !name.is_empty() && name != profile.user.name;
            let mut save = form::primary(ui, "Save", changed);
            let width = ui.available_width().min(210.);
            let edit = form::field(ui, &mut self.name, width, 60, false, "Display name");
            save |= changed && edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if save {
                let (h, name) = (hub.clone(), self.name.trim().to_owned());
                self.job = launch(ui.ctx(), async move { h.rename(&ProfileUpdate { name }).await.map(Reply::Profile) });
            }
        });
    }

    fn security(&mut self, ui: &mut Ui, hub: &Hub) {
        let Some(profile) = &self.profile else { return };
        let ready = self.job.is_none();
        ui.spacing_mut().item_spacing.y = 0.;
        form::group(ui, "Signed-in devices");
        for device in &profile.devices {
            ui.push_id(&device.id, |ui| {
                let seen = if device.current {
                    "This device".to_owned()
                } else {
                    format!("Last used {}", age(device.last_seen).to_lowercase())
                };
                form::row(ui, &device.name, &seen, |ui| {
                    if !device.current
                        && form::confirm(ui, "Sign out", "That device will need your password to get back in.")
                        && ready
                    {
                        let h = hub.clone();
                        let device_id = device.id.clone();
                        self.job = launch(ui.ctx(), async move {
                            h.sign_out_device(&DeviceSignOut { device_id }).await?;
                            Ok(Reply::Done("Device signed out."))
                        });
                    }
                });
            });
        }
        form::group(ui, "Change password");
        for (title, text) in [
            ("Current password", &mut self.current_password),
            ("New password", &mut self.password),
            ("Repeat new password", &mut self.confirm_password),
        ] {
            form::row(ui, title, "", |ui| {
                let width = ui.available_width().min(260.);
                form::field(ui, text, width, 256, true, title);
            });
        }
        ui.add_space(16.);
        let filled = [&self.current_password, &self.password, &self.confirm_password].iter().all(|p| !p.is_empty());
        if form::primary(ui, "Change password", ready && filled) {
            if let Some(problem) = rules::password_problem(&self.password) {
                self.error = Some(problem);
            } else if self.password != self.confirm_password {
                self.error = Some("The new passwords do not match.".into());
            } else {
                let h = hub.clone();
                let body = PasswordChangeRequest {
                    current_password: std::mem::take(&mut self.current_password),
                    new_password: std::mem::take(&mut self.password),
                };
                self.confirm_password.clear();
                self.job = launch(ui.ctx(), async move {
                    h.change_password(&body).await?;
                    Ok(Reply::Done("Password changed."))
                });
            }
        }
    }

    fn tracking(&mut self, ui: &mut Ui, hub: &Hub) {
        let Some(trackers) = &self.trackers else { return };
        ui.spacing_mut().item_spacing.y = 0.;
        form::hint(ui, "Keep your watch history on Trakt or Simkl up to date as you watch.");
        ui.add_space(12.);
        for tracker in &trackers.trackers {
            let name = service_name(&tracker.service);
            let status = match (&tracker.username, tracker.linked, tracker.available) {
                (Some(user), true, _) => format!("Linked as {user}"),
                (None, true, _) => "Linked".into(),
                (_, _, true) => "Not linked".into(),
                _ => "Ask your Hub admin to turn this on.".into(),
            };
            form::row(ui, name, &status, |ui| {
                let service = TrackerRequest { service: tracker.service.clone() };
                let ready = self.job.is_none();
                if tracker.linked {
                    if form::confirm(ui, "Unlink", "New watches will no longer be sent there.") && ready {
                        let h = hub.clone();
                        self.job = launch(ui.ctx(), async move {
                            h.tracker_unlink(&service).await?;
                            Ok(Reply::Done("Account unlinked."))
                        });
                    }
                } else if tracker.available
                    && self.link.as_ref().is_none_or(|l| l.service.service != tracker.service)
                    && form::primary(ui, "Link account", ready && self.link.is_none())
                {
                    let h = hub.clone();
                    self.job = launch(ui.ctx(), async move {
                        let token = h.tracker_link(&service).await?;
                        Ok(Reply::Link(service, token))
                    });
                }
            });
        }
        if let Some(link) = &self.link {
            let now = Instant::now();
            form::group(ui, &format!("Link {}", service_name(&link.service.service)));
            form::hint(ui, &format!("Enter this code at {}", link.token.verification_url));
            ui.add_space(12.);
            ui.label(RichText::new(&link.token.user_code).size(38.).strong().color(GOLD));
            ui.add_space(14.);
            let mut cancel = false;
            ui.horizontal(|ui| {
                if form::primary(ui, "Copy code and open site", true) {
                    ui.ctx().copy_text(link.token.user_code.clone());
                    if link.token.verification_url.starts_with("https://") {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(&link.token.verification_url));
                    }
                }
                cancel = form::button(ui, "Cancel");
            });
            if now >= link.expires {
                self.link = None;
                self.job = None;
                self.error = Some("This code expired. Start again to get another.".into());
                ui.ctx().request_repaint();
            } else if cancel {
                self.link = None;
                self.job = None;
            } else if self.job.is_none() {
                if now >= link.next {
                    let (h, s) = (hub.clone(), link.service.clone());
                    self.job = launch(ui.ctx(), async move { h.tracker_poll(&s).await.map(Reply::Poll) });
                } else {
                    ui.ctx().request_repaint_after(link.next.min(link.expires) - now);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deliver(view: &mut Community, reply: Reply) {
        let (tx, rx) = oneshot::channel();
        view.job = Some(rx);
        assert!(tx.send(Ok(reply)).is_ok());
        view.receive();
    }

    #[test]
    fn requests_rank_waiting_first_and_filter_by_name_or_owner() {
        let mut board: MediaRequests =
            serde_json::from_str(include_str!("../../../core/contract/media_requests.json")).unwrap();
        assert_eq!(ranked(&board, 0, ""), [0, 1]);
        assert_eq!(ranked(&board, 1, ""), [0]);
        assert_eq!(ranked(&board, 0, " BREAKING "), [1]);
        board.requests[0].status = "added".into();
        assert_eq!(ranked(&board, 0, ""), [1, 0]);
        assert_eq!(ranked(&board, 3, ""), [0]);
        assert_eq!(ranked(&board, 2, ""), [1]);
    }

    #[test]
    fn join_preserves_episode_and_excludes_closed_owned_and_legacy_requests() {
        let mut board: MediaRequests =
            serde_json::from_str(include_str!("../../../core/contract/media_requests.json")).unwrap();
        assert!(join(&board.requests[0]).is_none());
        let series = &mut board.requests[1];
        assert!(join(series).is_none());
        series.season = Some(1);
        series.episode = Some(3);
        let request = join(series).unwrap();
        assert_eq!((request.season, request.episode), (Some(1), Some(3)));
        assert_eq!(request.title_id, series.title_id);
        series.status = "declined".into();
        assert!(join(series).is_none());
    }

    #[test]
    fn tracker_pending_polls_and_completion_refreshes_status() {
        let mut view = Community::default();
        let token = serde_json::from_str(include_str!("../../../core/contract/tracker_link_start.json")).unwrap();
        deliver(&mut view, Reply::Link(TrackerRequest { service: "trakt".into() }, token));
        deliver(&mut view, Reply::Poll(TrackerLinkPoll { status: "pending".into(), username: None }));
        assert!(view.link.as_ref().unwrap().next > Instant::now());
        deliver(&mut view, Reply::Poll(TrackerLinkPoll { status: "linked".into(), username: None }));
        assert!(view.link.is_none() && view.refresh);
    }
}
