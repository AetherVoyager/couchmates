//! The profile page and linked trackers, after the Flutter app's
//! profile_screen.dart and trackers_screen.dart. Jobs belong to one signed-in desktop session.
//! Dropping a session closes the receivers and stops outstanding HTTP work.
use crate::{buttons, cards, dialog, fields::Field, fonts, form, form::Tile, hub::Hub, icons, palette, toasts};
use couchmates_core::{api::*, rules};
use eframe::egui::{
    self, Align, Color32, CursorIcon, Frame, Layout, Margin, Popup, Rect, Role, Sense, Stroke, Ui, UiBuilder,
    WidgetInfo, pos2, vec2,
};
use std::{
    future::Future,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::oneshot;

pub(crate) type Job<T> = Option<oneshot::Receiver<Result<T, String>>>;

pub(crate) fn launch<T: Send + 'static>(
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

pub(crate) fn take<T>(job: &mut Job<T>) -> Option<Result<T, String>> {
    let answer = match job.as_mut()?.try_recv() {
        Ok(r) => r,
        Err(oneshot::error::TryRecvError::Empty) => return None,
        Err(_) => Err("The background task stopped. Try again.".into()),
    };
    *job = None;
    Some(answer)
}

/// How long ago something happened, given in Unix seconds.
fn ago(at: i64) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    match now.saturating_sub(at) {
        ..60 => "just now".into(),
        s @ 60..3600 => format!("{} min ago", s / 60),
        s @ 3600..86400 => format!("{} h ago", s / 3600),
        s if s < 30 * 86400 => format!("{} days ago", s / 86400),
        _ => chrono::DateTime::from_timestamp(at, 0).map(|d| d.format("%-d/%-m/%Y").to_string()).unwrap_or_default(),
    }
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

async fn send_photo(hub: Hub, path: std::path::PathBuf) -> Result<Reply, String> {
    use base64::Engine;
    let image = base64::engine::general_purpose::STANDARD.encode(prepare(path).await?);
    hub.upload_photo(&ProfilePhotoUpload { image }).await.map(|p| Reply::Profile(p, "Profile picture changed."))
}

/// Linking a tracker: its code, then waiting for it to be entered.
struct Link {
    service: TrackerRequest,
    start: Option<TrackerLinkStart>,
    expires: Instant,
    next: Instant,
    error: Option<String>,
    done: Option<String>,
}

enum Reply {
    /// What changed about the user, and how to say so.
    Profile(Profile, &'static str),
    Link(TrackerLinkStart),
    Poll(TrackerLinkPoll),
    /// Something the page shows changed.
    Done(String),
}

enum Dialog {
    Name(String),
    Password { current: String, next: String, reveal: [bool; 2], error: Option<String> },
}

#[derive(Default)]
pub struct Community {
    /// The last frame that drew one of these pages. Coming back asks again.
    drawn: u64,
    /// What the pages show, fetched when they open.
    load: Job<Box<(Profile, TrackersResponse)>>,
    refresh: bool,
    profile: Option<Profile>,
    trackers: Option<TrackersResponse>,
    /// Why the pages have nothing to show.
    error: Option<String>,
    /// One change at a time.
    job: Job<Reply>,
    /// The change is to the user's picture.
    photo: bool,
    /// The picture shown for the user: its path, then its download or texture.
    portrait: Option<(String, Job<egui::ColorImage>, Option<egui::TextureHandle>)>,
    dialog: Option<Dialog>,
    link: Option<Link>,
    /// Asked to open the Trackers page.
    trackers_wanted: bool,
}

impl Community {
    fn receive(&mut self, ctx: &egui::Context, hub: &Hub) {
        let frame = ctx.cumulative_frame_nr();
        self.refresh |= self.drawn + 1 < frame;
        self.drawn = frame;
        match take(&mut self.load) {
            Some(Ok(answer)) => {
                let (profile, trackers) = *answer;
                (self.profile, self.trackers, self.error) = (Some(profile), Some(trackers), None);
            }
            Some(Err(error)) if self.profile.is_none() => self.error = Some(error),
            _ => {}
        }
        if self.refresh && self.load.is_none() {
            self.refresh = false;
            let h = hub.clone();
            self.load = launch(ctx, async move { Ok(Box::new(tokio::try_join!(h.profile(), h.trackers())?)) });
        }
        if let Some(answer) = take(&mut self.job) {
            self.photo = false;
            self.settle(ctx, answer);
        }
    }

    fn settle(&mut self, ctx: &egui::Context, answer: Result<Reply, String>) {
        match answer {
            Err(error) if error.is_empty() => {}
            Err(problem) => match (&mut self.dialog, &mut self.link) {
                (Some(Dialog::Password { error, .. }), _) => *error = Some(problem),
                (_, Some(link)) => link.error = Some(problem),
                _ => toasts::error(ctx, problem),
            },
            Ok(Reply::Profile(profile, text)) => {
                self.profile = Some(profile);
                self.dialog = None;
                toasts::success(ctx, text);
            }
            Ok(Reply::Done(text)) => {
                self.dialog = None;
                self.refresh = true;
                toasts::success(ctx, text);
            }
            Ok(Reply::Link(start)) => {
                let Some(link) = &mut self.link else { return };
                let now = Instant::now();
                link.next = now + Duration::from_secs(start.interval.clamp(2, 300));
                link.expires = now + Duration::from_secs(start.expires_in.min(86400));
                link.start = Some(start);
            }
            Ok(Reply::Poll(poll)) => {
                let Some(link) = &mut self.link else { return };
                match poll.status.as_str() {
                    "pending" => {
                        let wait = link.start.as_ref().map_or(5, |s| s.interval.clamp(2, 300));
                        link.next = Instant::now() + Duration::from_secs(wait);
                    }
                    "linked" => {
                        let name = poll.username.map(|u| format!(" as {u}")).unwrap_or_default();
                        link.done = Some(format!("Linked{name}."));
                        self.refresh = true;
                    }
                    "denied" => {
                        let name = service_name(&link.service.service);
                        link.error = Some(format!("Linking was declined on {name}."));
                    }
                    _ => link.error = Some("The code expired. Close this and try again.".into()),
                }
            }
        }
    }

    /// True once after the profile page asked for the trackers.
    pub fn take_trackers(&mut self) -> bool {
        std::mem::take(&mut self.trackers_wanted)
    }

    /// A spinner or what went wrong, until there is something to show.
    fn waiting(&mut self, ui: &mut Ui) {
        match &self.error {
            Some(error) => {
                if cards::message(ui, icons::CLOUD_OFF, error, true) {
                    self.error = None;
                    self.refresh = true;
                    ui.ctx().request_repaint();
                }
            }
            None => cards::waiting(ui),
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

    /// The user: name, picture, devices, password and trackers. True when
    /// they sign out here.
    pub fn show_profile(&mut self, ui: &mut Ui, hub: &Hub, config: &AppConfig) -> bool {
        self.receive(ui.ctx(), hub);
        let Some(Profile { user, devices }) = self.profile.clone() else {
            self.waiting(ui);
            return false;
        };
        let ctx = ui.ctx().clone();
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.), Sense::hover());
        let picture = self.picture(&ctx, hub, config);
        let center = row.left_top() + vec2(40., 40.);
        form::face(ui.painter(), center, 40., &user.name, picture);
        if self.photo {
            ui.painter().circle_filled(center, 40., Color32::from_black_alpha(115));
            ui.put(Rect::from_center_size(center, vec2(32., 32.)), egui::Spinner::new().color(palette::accent()));
        }
        self.photo_menu(ui, row.left_top() + vec2(69., 69.), hub, user.photo.is_some());
        let place = UiBuilder::new().max_rect(row).layout(Layout::right_to_left(Align::Center));
        let edge = ui.scope_builder(place, |ui| {
            if buttons::outlined(ui, Some(icons::EDIT), "Change name").clicked() {
                self.dialog = Some(Dialog::Name(user.name.clone()));
            }
            ui.min_rect().left()
        });
        let left = row.left() + 104.;
        let most = edge.inner - left - 16.;
        let p = ui.painter();
        let name = cards::lines(p, &user.name, fonts::heading(24.), Color32::WHITE, most, 1, 0.);
        let handle = format!("@{} · {}", user.username.as_deref().unwrap_or_default(), hub.host());
        let handle = cards::lines(p, &handle, fonts::body(14.), palette::MUTED, most, 1, 0.);
        let top = row.center().y - (name.size().y + handle.size().y + 4.) / 2.;
        let below = top + name.size().y + 4.;
        p.galley(pos2(left, top), name, Color32::WHITE);
        p.galley(pos2(left, below), handle, Color32::WHITE);

        form::section(ui, "Signed in on");
        for device in &devices {
            let icon = if device.current { icons::COMPUTER } else { icons::DEVICES_OTHER };
            let title = if device.current { format!("{} (this device)", device.name) } else { device.name.clone() };
            let note = format!("Signed in {} · last used {}", ago(device.signed_in_at), ago(device.last_seen));
            let row = Tile::new(&title).icon(icon).note(&note);
            if device.current {
                row.show(ui);
                continue;
            }
            let out = ui.push_id(&device.id, |ui| {
                row.with(ui, 80., |ui| buttons::text(ui, None, "Sign out", palette::accent()).clicked()).1
            });
            if out.inner && self.job.is_none() {
                let (h, name) = (hub.clone(), device.name.clone());
                let body = DeviceSignOut { device_id: device.id.clone() };
                self.job = launch(&ctx, async move {
                    h.sign_out_device(&body).await?;
                    Ok(Reply::Done(format!("{name} is signed out.")))
                });
            }
        }

        form::section(ui, "Account");
        let note = "Signs you out on your other devices";
        if Tile::new("Change password").icon(icons::PASSWORD).note(note).click().show(ui).clicked() {
            let (current, next) = Default::default();
            self.dialog = Some(Dialog::Password { current, next, reveal: [false; 2], error: None });
        }
        let linked = self.trackers.iter().flat_map(|t| &t.trackers).filter(|t| t.linked);
        let linked = linked.map(|t| service_name(&t.service)).collect::<Vec<_>>().join(", ");
        let note = if linked.is_empty() { "Not linked".to_owned() } else { format!("Linked: {linked}") };
        let row = Tile::new("Trackers").icon(icons::TRACK_CHANGES).note(&note).click();
        let (hit, _) = row.with(ui, 24., |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(24., 24.), Sense::hover());
            icons::paint(ui.painter(), r.center(), 24., icons::CHEVRON_RIGHT, palette::MUTED);
        });
        self.trackers_wanted |= hit.clicked();
        let note = if config.voice.available { "Available in watch parties" } else { "Not set up on your Hub" };
        Tile::new("Voice chat").icon(icons::RECORD_VOICE_OVER).note(note).show(ui);
        ui.add_space(16.);
        let out = buttons::danger(ui, Some(icons::LOGOUT), "Sign out of this device").clicked();
        self.dialogs(&ctx, hub, &user.name);
        out
    }

    /// The camera on the picture, to change or remove it. A picture can also
    /// be dropped on the page.
    fn photo_menu(&mut self, ui: &mut Ui, center: egui::Pos2, hub: &Hub, has: bool) {
        let ctx = ui.ctx().clone();
        let spot = Rect::from_center_size(center, vec2(34., 34.));
        let hit = ui.interact(spot, ui.scope_id().with("photo"), Sense::click());
        hit.widget_info(|| WidgetInfo::labeled(Role::Button, self.job.is_none(), "Change your picture"));
        let p = ui.painter();
        p.circle_filled(center, 17., palette::background());
        p.circle_filled(center, 14., palette::accent());
        if hit.hovered() || hit.has_focus() {
            p.circle_stroke(center, 15.5, Stroke::new(2., Color32::WHITE));
        }
        icons::paint(p, center, 16., icons::PHOTO_CAMERA, palette::on_accent());
        let hit = hit.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Change your picture");
        let (mut browse, mut remove) = (false, false);
        let frame = Frame::NONE
            .fill(palette::PANEL)
            .corner_radius(palette::RADIUS)
            .inner_margin(Margin::symmetric(0, 8))
            .shadow(egui::Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(140) });
        Popup::menu(&hit).frame(frame).show(|ui| {
            ui.set_width(200.);
            ui.spacing_mut().item_spacing.y = 0.;
            browse = Tile::new("Choose a picture…").click().show(ui).clicked();
            remove = has && Tile::new("Remove picture").click().show(ui).clicked();
            if browse || remove {
                ui.close();
            }
        });
        if self.job.is_some() {
            return;
        }
        let dropped = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned()));
        let h = hub.clone();
        if browse {
            // Opened here, on the window's own thread. An empty error means
            // the user closed the dialog.
            let dialog = rfd::AsyncFileDialog::new()
                .set_title("Choose a profile picture")
                .add_filter("Pictures", &["jpg", "jpeg", "png", "webp"])
                .pick_file();
            self.job = launch(&ctx, async move {
                let file = dialog.await.ok_or("")?;
                send_photo(h, file.path().to_owned()).await
            });
        } else if let Some(path) = dropped {
            self.job = launch(&ctx, send_photo(h, path));
        } else if remove {
            let work = async move { h.remove_photo().await.map(|p| Reply::Profile(p, "Profile picture removed.")) };
            self.job = launch(&ctx, work);
        }
        self.photo = self.job.is_some();
    }

    fn dialogs(&mut self, ctx: &egui::Context, hub: &Hub, name: &str) {
        let ready = self.job.is_none();
        let Some(mut dialog) = self.dialog.take() else { return };
        let (mut cancel, mut save) = (false, false);
        let enter = ctx.input(|i| i.key_pressed(egui::Key::Enter));
        let buttons = |ui: &mut Ui, label: &str, cancel: &mut bool, save: &mut bool| {
            dialog::buttons(ui, |ui| {
                *save |= ui.add_enabled_ui(ready, |ui| buttons::filled(ui, None, label)).inner.clicked();
                *cancel |= buttons::text(ui, None, "Cancel", palette::accent()).clicked();
            });
        };
        let closed = match &mut dialog {
            Dialog::Name(text) => dialog::show(ctx, "name", "Your name", 420., |ui| {
                dialog::body(ui, |ui| {
                    let field = Field::new("Name").limit(60).show(ui, text, ui.available_width());
                    save = field.lost_focus() && enter;
                    ui.add_space(6.);
                    let hint = "What others see in watch parties and voice chat";
                    cards::paragraph(ui, hint, fonts::body(12.), palette::MUTED, 0, 0.);
                });
                buttons(ui, "Save", &mut cancel, &mut save);
            }),
            Dialog::Password { current, next, reveal: [one, two], error } => {
                dialog::show(ctx, "password", "Change password", 420., |ui| {
                    dialog::body(ui, |ui| {
                        let width = ui.available_width();
                        Field::new("Current password").secret(one).limit(256).show(ui, current, width);
                        ui.add_space(12.);
                        let field = Field::new("New password").secret(two).limit(256).show(ui, next, width);
                        save = field.lost_focus() && enter;
                        if let Some(error) = error {
                            ui.add_space(12.);
                            cards::paragraph(ui, error, fonts::body(14.), palette::ERROR, 0, 0.);
                        }
                    });
                    buttons(ui, "Change", &mut cancel, &mut save);
                })
            }
        };
        if closed || cancel {
            return;
        }
        if save && ready {
            let h = hub.clone();
            match &mut dialog {
                Dialog::Name(text) if text.trim().is_empty() || text.trim() == name => return,
                Dialog::Name(text) => {
                    let name = text.trim().to_owned();
                    self.job = launch(ctx, async move {
                        h.rename(&ProfileUpdate { name }).await.map(|p| Reply::Profile(p, "Name changed."))
                    });
                }
                Dialog::Password { current, next, error, .. } => {
                    *error = if current.is_empty() {
                        Some("Enter your current password.".into())
                    } else {
                        rules::password_problem(next)
                    };
                    if error.is_none() {
                        let body =
                            PasswordChangeRequest { current_password: current.clone(), new_password: next.clone() };
                        self.job = launch(ctx, async move {
                            h.change_password(&body).await?;
                            Ok(Reply::Done("Password changed.".into()))
                        });
                    }
                }
            }
        }
        self.dialog = Some(dialog);
    }

    /// Trakt and Simkl.
    pub fn show_trackers(&mut self, ui: &mut Ui, hub: &Hub) {
        self.receive(ui.ctx(), hub);
        let Some(trackers) = self.trackers.clone() else {
            self.waiting(ui);
            return;
        };
        let ctx = ui.ctx().clone();
        form::note(
            ui,
            "Link an account and Couchmates records what you watch there (scrobbling), including in watch parties.",
        );
        if !trackers.trackers.iter().any(|t| t.available) {
            let note = "Your admin can turn on Trakt or Simkl in the Hub's settings.";
            Tile::new("No trackers are set up on your Hub").icon(icons::INFO_OUTLINE).note(note).show(ui);
        }
        for tracker in trackers.trackers.iter().filter(|t| t.available) {
            let note = match &tracker.username {
                Some(user) if tracker.linked => format!("Linked as {user}"),
                _ if tracker.linked => "Linked".into(),
                _ => "Not linked".into(),
            };
            let row = Tile::new(service_name(&tracker.service)).icon(icons::TRACK_CHANGES).note(&note);
            let (_, clicked) = row.with(ui, 90., |ui| {
                if tracker.linked {
                    buttons::outlined(ui, None, "Unlink").clicked()
                } else {
                    buttons::filled(ui, None, "Link").clicked()
                }
            });
            if !clicked || self.job.is_some() {
                continue;
            }
            let (h, service) = (hub.clone(), TrackerRequest { service: tracker.service.clone() });
            if tracker.linked {
                self.job = launch(&ctx, async move {
                    h.tracker_unlink(&service).await?;
                    Ok(Reply::Done(format!("{} is unlinked.", service_name(&service.service))))
                });
            } else {
                let now = Instant::now();
                let link =
                    Link { service: service.clone(), start: None, expires: now, next: now, error: None, done: None };
                self.link = Some(link);
                self.job = launch(&ctx, async move { h.tracker_link(&service).await.map(Reply::Link) });
            }
        }
        self.link_dialog(&ctx, hub);
    }

    /// The code to enter on the tracker's site, until it was.
    fn link_dialog(&mut self, ctx: &egui::Context, hub: &Hub) {
        let Some(link) = &mut self.link else { return };
        let mut close = false;
        let waiting = link.done.is_none() && link.error.is_none();
        let title = format!("Link {}", service_name(&link.service.service));
        close |= dialog::show(ctx, "link", &title, 428., |ui| {
            dialog::body(ui, |ui| {
                let say = |ui: &mut Ui, text: &str, ink| {
                    cards::paragraph(ui, text, fonts::body(14.), ink, 0, 1.43);
                };
                if let Some(done) = &link.done {
                    say(ui, done, Color32::WHITE);
                } else if let Some(error) = &link.error {
                    say(ui, error, palette::ERROR);
                } else if let Some(start) = &link.start {
                    say(ui, &format!("1. Open {}", start.verification_url), Color32::WHITE);
                    ui.add_space(4.);
                    say(ui, "2. Sign in and enter this code:", Color32::WHITE);
                    ui.add_space(12.);
                    let mut format = egui::TextFormat::simple(fonts::heading(28.), Color32::WHITE);
                    format.extra_letter_spacing = 4.;
                    let job = egui::text::LayoutJob::single_section(start.user_code.clone(), format);
                    ui.vertical_centered(|ui| ui.add(egui::Label::new(job).selectable(true)));
                    ui.add_space(12.);
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(16.).color(palette::accent()));
                        ui.add_space(10.);
                        say(ui, "Waiting for you to enter it…", Color32::WHITE);
                    });
                } else {
                    ui.vertical_centered(|ui| ui.add(egui::Spinner::new().size(36.).color(palette::accent())));
                }
            });
            dialog::buttons(ui, |ui| {
                if let Some(start) = link.start.as_ref().filter(|_| waiting) {
                    let open = buttons::filled(ui, None, "Open site").clicked();
                    if open && start.verification_url.starts_with("https://") {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(&start.verification_url));
                    }
                    if buttons::text(ui, None, "Copy code", palette::accent()).clicked() {
                        ui.ctx().copy_text(start.user_code.clone());
                    }
                }
                let word = if link.done.is_some() { "Done" } else { "Close" };
                close |= buttons::text(ui, None, word, palette::accent()).clicked();
            });
        });
        if close {
            self.link = None;
            self.job = None;
            return;
        }
        if !waiting || link.start.is_none() || self.job.is_some() {
            return;
        }
        let now = Instant::now();
        if now >= link.expires {
            link.error = Some("The code expired. Close this and try again.".into());
            ctx.request_repaint();
        } else if now >= link.next {
            let (h, service) = (hub.clone(), link.service.clone());
            self.job = launch(ctx, async move { h.tracker_poll(&service).await.map(Reply::Poll) });
        } else {
            ctx.request_repaint_after(link.next.min(link.expires) - now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tracker_waits_for_its_code_then_refreshes() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let service = TrackerRequest { service: "trakt".into() };
        let link = Link { service, start: None, expires: now, next: now, error: None, done: None };
        let mut view = Community { link: Some(link), ..Default::default() };
        let start = serde_json::from_str(include_str!("../../../core/contract/tracker_link_start.json")).unwrap();
        view.settle(&ctx, Ok(Reply::Link(start)));
        view.settle(&ctx, Ok(Reply::Poll(TrackerLinkPoll { status: "pending".into(), username: None })));
        assert!(view.link.as_ref().unwrap().next > Instant::now());
        view.settle(&ctx, Ok(Reply::Poll(TrackerLinkPoll { status: "linked".into(), username: Some("ann".into()) })));
        assert_eq!(view.link.as_ref().unwrap().done.as_deref(), Some("Linked as ann."));
        assert!(view.refresh);
    }
}
