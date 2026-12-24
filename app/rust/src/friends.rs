//! Friends: who is watching what, asking to join them, and the chat. All of it
//! lives in the bubble in the bottom-right corner, as in the Flutter app
//! (app/ui/lib/watch_together and app/ui/lib/chat).
mod chat;
mod emoji;
mod panel;
mod people;
mod talk;
use crate::{
    catalog::Item,
    hub::{Hub, Live},
    preferences::Preferences,
    room::Room,
    toasts,
};
use chat::{Chat, Need};
use couchmates_core::api::*;
use eframe::egui::{self, Key, Popup};
use people::Photos;
use std::{
    collections::{HashMap, HashSet},
    future::Future,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use talk::Talk;
use tokio::{sync::mpsc, task::JoinSet};

const BEAT: Duration = Duration::from_secs(20);

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64
}

/// An answer from the Hub.
enum Done {
    Activity(Result<Activity, String>),
    /// A join request was sent, answered or withdrawn.
    Join {
        busy: String,
        note: Option<String>,
        result: Result<Activity, String>,
    },
    Overview(Result<ChatOverview, String>),
    Page(String, Result<ChatMessages, String>),
    Newer(Vec<ChatMessage>),
    Sent(String, Result<ChatMessage, String>),
    Deleted(String, ChatMessage, Result<OkResponse, String>),
    Muted(String, String, Result<OkResponse, String>),
    Photo(String, Option<egui::ColorImage>),
    Poster(String, Option<String>),
    Nothing,
}

/// A call about joining someone.
enum Join {
    Ask(Person),
    Cancel(String),
    Decline(String),
}

/// Calls in progress. Dropping this on sign-out stops them all.
struct Jobs {
    tasks: JoinSet<()>,
    tx: mpsc::UnboundedSender<Done>,
    rx: mpsc::UnboundedReceiver<Done>,
}

impl Default for Jobs {
    fn default() -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self { tasks: JoinSet::new(), tx, rx }
    }
}

impl Jobs {
    fn run(&mut self, ctx: &egui::Context, job: impl Future<Output = Done> + Send + 'static) {
        while self.tasks.try_join_next().is_some() {}
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        self.tasks.spawn(async move {
            if tx.send(job.await).is_ok() {
                ctx.request_repaint();
            }
        });
    }
}

#[derive(Default)]
pub struct Friends {
    jobs: Jobs,
    live: Option<mpsc::Receiver<Live>>,
    chat: Option<Chat>,
    talk: Talk,
    photos: Photos,
    posters: HashMap<String, Option<String>>,

    activity: Option<Activity>,
    /// The last report failed, so the list may be out of date.
    offline: bool,
    reporting: bool,
    last: Option<Option<NowWatching>>,
    next_beat: Option<Instant>,
    /// Requests already acted on, by id and status.
    answered: HashSet<String>,
    /// People and requests with a call in progress.
    busy: HashSet<String>,
    /// People to let in once there is a room for them.
    letting: Vec<JoinRequest>,
    /// A room for them was asked for.
    making_room: bool,
    /// The accepted request whose room is being joined, and whether that has
    /// begun.
    joining: Option<(JoinRequest, bool)>,
    /// Join calls the Watching list asked for, by who or what they are about.
    joins: Vec<(String, Join)>,

    open: bool,
    /// The panel shows the chat rather than who's watching.
    chatting: bool,
    selected: Option<String>,
    /// How tall the Watching list was when last drawn.
    list_height: f32,
}

/// Every notice about friends replaces the one before it.
fn say(ctx: &egui::Context, text: impl Into<String>) {
    toasts::action(ctx, "friends", text, "");
}

fn ask_tag(request: &JoinRequest) -> String {
    format!("ask:{}", request.id)
}

fn waiting(request: &JoinRequest) -> bool {
    request.incoming && request.status == "pending"
}

fn plain(code: &str) -> String {
    code.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect()
}

impl Friends {
    fn chat(&mut self, config: &AppConfig) -> &mut Chat {
        self.chat.get_or_insert_with(|| Chat::new(&config.user.id))
    }

    /// Keeps presence and the chat going. Called on every frame while signed
    /// in, whatever page is showing.
    pub fn tick(
        &mut self,
        ctx: &egui::Context,
        hub: &Hub,
        config: &AppConfig,
        prefs: &Preferences,
        room: &mut Room,
        mut watching: Option<NowWatching>,
    ) {
        self.chat(config);
        self.listen(ctx, hub);
        while let Ok(done) = self.jobs.rx.try_recv() {
            self.receive(ctx, prefs, done);
        }
        if !prefs.show_bubble {
            let asked: Vec<_> = self.incoming().filter(|r| toasts::taken(ctx, &ask_tag(r))).cloned().collect();
            for request in asked {
                self.accept(request);
            }
        }
        self.rooms(ctx, hub, config, room);

        if let Some(w) = &mut watching {
            w.private = !prefs.share_activity;
        }
        // Position changes all the time and is not worth a report of its own.
        let mut state = watching.clone();
        if let Some(w) = &mut state {
            w.playback = None;
        }
        let now = Instant::now();
        let due = self.next_beat.is_none_or(|t| t <= now) || self.last.as_ref() != Some(&state);
        if due && !self.reporting && !hub.revoked() {
            self.last = Some(state);
            self.next_beat = Some(now + BEAT);
            self.reporting = true;
            let hub = hub.clone();
            self.jobs.run(ctx, async move {
                Done::Activity(hub.presence(&PresenceUpdate { watching, leaving: false }).await)
            });
        }
        if let Some(t) = self.next_beat {
            ctx.request_repaint_after(t.saturating_duration_since(now).max(Duration::from_millis(50)));
        }

        let viewing = self.on_screen();
        self.chat(config).view(viewing.as_deref());
        self.ask_hub(ctx, hub);
        self.fetch(ctx, hub, config);
    }

    /// The conversation being looked at, if any.
    fn on_screen(&self) -> Option<String> {
        self.selected.clone().filter(|_| self.open && self.chatting)
    }

    fn incoming(&self) -> impl Iterator<Item = &JoinRequest> {
        self.activity.iter().flat_map(|a| &a.requests).filter(|r| waiting(r))
    }

    fn listen(&mut self, ctx: &egui::Context, hub: &Hub) {
        if self.live.is_none() && !hub.revoked() {
            let (tx, rx) = mpsc::channel(64);
            let (h, wake) = (hub.clone(), ctx.clone());
            tokio::spawn(async move { h.live_chat(tx, move || wake.request_repaint()).await });
            self.live = Some(rx);
        }
        let Some(mut rx) = self.live.take() else { return };
        for _ in 0..64 {
            let Ok(signal) = rx.try_recv() else { break };
            self.signal(signal);
        }
        if !rx.is_empty() {
            ctx.request_repaint();
        }
        if !rx.is_closed() || !rx.is_empty() {
            self.live = Some(rx);
        }
    }

    fn signal(&mut self, signal: Live) {
        let Some(chat) = &mut self.chat else { return };
        match signal {
            Live::Connected => {
                chat.live(true);
                self.nudge();
            }
            Live::Offline => chat.live(false),
            Live::Event(event) => match (event.kind.as_str(), event.message) {
                ("message", Some(m)) => chat.receive(m),
                ("deleted", Some(m)) => chat.removed(&m),
                ("refresh", _) => chat.needs.push(Need::Overview),
                ("activity", _) => self.nudge(),
                _ => {}
            },
        }
    }

    /// The Hub says something changed: report soon. Every app hears this at
    /// once, so each waits up to three quarters of a second.
    fn nudge(&mut self) {
        let spread = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().subsec_micros() % 750;
        let soon = Instant::now() + Duration::from_millis(u64::from(spread));
        self.next_beat = Some(self.next_beat.map_or(soon, |t| t.min(soon)));
    }

    fn receive(&mut self, ctx: &egui::Context, prefs: &Preferences, done: Done) {
        let Some(chat) = &mut self.chat else { return };
        match done {
            Done::Activity(result) => {
                self.reporting = false;
                self.offline = result.is_err();
                if let Ok(activity) = result {
                    self.apply(ctx, prefs, activity);
                }
            }
            Done::Join { busy, note, result } => {
                self.busy.remove(&busy);
                match result {
                    Ok(activity) => {
                        if let Some(note) = note {
                            say(ctx, note);
                        }
                        self.apply(ctx, prefs, activity);
                    }
                    Err(e) => say(ctx, e),
                }
            }
            Done::Overview(Ok(overview)) => chat.overview(overview),
            Done::Overview(Err(_)) | Done::Nothing => {}
            Done::Page(id, result) => {
                if let Err(e) = &result {
                    self.talk.failed(&id, e);
                }
                chat.page(&id, result.ok());
            }
            Done::Newer(messages) => messages.into_iter().for_each(|m| chat.receive(m)),
            Done::Sent(channel, result) => {
                match &result {
                    Ok(m) => chat.receive(m.clone()),
                    // Perhaps muted: learn until when, so the composer can say so.
                    Err(_) => chat.needs.push(Need::Overview),
                }
                self.talk.sent(&channel, result.map(|_| ()));
            }
            Done::Deleted(channel, m, result) => match result {
                Ok(_) => chat.removed(&m),
                Err(e) => self.talk.failed(&channel, &e),
            },
            Done::Muted(channel, note, result) => match result {
                Ok(_) => self.talk.noted(&channel, note),
                Err(e) => self.talk.failed(&channel, &e),
            },
            Done::Photo(path, pixels) => {
                let texture = pixels.map(|p| ctx.load_texture("friend", p, egui::TextureOptions::LINEAR));
                self.photos.arrived(path, texture);
            }
            Done::Poster(key, url) => {
                self.posters.insert(key, url);
            }
        }
    }

    fn apply(&mut self, ctx: &egui::Context, prefs: &Preferences, activity: Activity) {
        for r in &activity.requests {
            if !self.answered.insert(format!("{}:{}", r.id, r.status)) {
                continue;
            }
            match r.status.as_str() {
                "pending" if r.incoming => {
                    // Open, so the answer is one click away.
                    self.open = true;
                    self.chatting = false;
                    if !prefs.show_bubble {
                        toasts::action(ctx, &ask_tag(r), format!("{} wants to join you", r.person.name), "Let in");
                    }
                }
                "accepted" if !r.incoming && r.room.is_some() => self.joining = Some((r.clone(), false)),
                "declined" if !r.incoming => say(ctx, format!("{} can't right now", r.person.name)),
                _ => {}
            }
        }
        for old in self.activity.iter().flat_map(|a| &a.requests).filter(|r| waiting(r)) {
            if !activity.requests.iter().any(|r| r.id == old.id && waiting(r)) {
                toasts::dismiss(ctx, &ask_tag(old));
            }
        }
        self.activity = Some(activity);
    }

    /// Lets people in once there is a room, and joins the room of someone who
    /// said yes.
    fn rooms(&mut self, ctx: &egui::Context, hub: &Hub, config: &AppConfig, room: &mut Room) {
        if let Some((request, begun)) = &mut self.joining {
            let person = &request.person;
            let wanted = plain(request.room.as_deref().unwrap_or_default());
            if room.code().is_some_and(|c| plain(c) == wanted) {
                self.joins.push((person.id.clone(), Join::Cancel(request.id.clone())));
                self.busy.remove(&person.id);
                self.joining = None;
            } else if !*begun {
                *begun = true;
                say(ctx, format!("{} let you in. Joining…", person.name));
                self.busy.insert(person.id.clone());
                room.leave();
                room.connect(ctx, config, Some(wanted));
            } else if !room.connecting() {
                say(ctx, room.problem().unwrap_or("Couldn't join the watch party."));
                self.busy.remove(&person.id);
                self.joining = None;
            }
            return;
        }
        if self.letting.is_empty() {
            return;
        }
        if let Some(code) = room.code() {
            self.making_room = false;
            for request in std::mem::take(&mut self.letting) {
                let (hub, code) = (hub.clone(), code.to_owned());
                self.jobs.run(ctx, async move {
                    let answer = JoinRequestAnswer { id: request.id.clone(), accept: true, room: Some(code) };
                    let result = hub.answer_join_request(&answer).await;
                    Done::Join { busy: request.id, note: Some(format!("{} is joining", request.person.name)), result }
                });
            }
        } else if room.connecting() {
        } else if std::mem::take(&mut self.making_room) {
            say(ctx, room.problem().unwrap_or("Couldn't start a watch party."));
            for request in std::mem::take(&mut self.letting) {
                self.busy.remove(&request.id);
            }
        } else {
            self.making_room = true;
            room.connect(ctx, config, None);
        }
    }

    /// Send the join calls the Watching list asked for.
    fn ask_hub(&mut self, ctx: &egui::Context, hub: &Hub) {
        for (busy, join) in std::mem::take(&mut self.joins) {
            if !self.busy.insert(busy.clone()) {
                continue;
            }
            let hub = hub.clone();
            self.jobs.run(ctx, async move {
                let (note, result) = match join {
                    Join::Ask(person) => (
                        Some(format!("Asked {} to let you join", person.name)),
                        hub.ask_to_join(&JoinRequestCreate { to_user_id: person.id }).await,
                    ),
                    Join::Cancel(id) => (None, hub.cancel_join_request(&JoinRequestCancel { id }).await),
                    Join::Decline(id) => {
                        (None, hub.answer_join_request(&JoinRequestAnswer { id, accept: false, room: None }).await)
                    }
                };
                Done::Join { busy, note, result }
            });
        }
        for call in std::mem::take(&mut self.talk.calls) {
            let hub = hub.clone();
            self.jobs.run(ctx, async move {
                match call {
                    talk::Call::Send(body) => {
                        let result = hub.send_chat(&body).await;
                        Done::Sent(body.channel, result)
                    }
                    talk::Call::Delete(m) => {
                        let result = hub.delete_chat(&ChatDelete { id: m.id }).await;
                        Done::Deleted(m.channel.clone(), m, result)
                    }
                    talk::Call::Mute { channel, body, note } => {
                        let result = hub.mute_chat(&body).await;
                        Done::Muted(channel, note, result)
                    }
                }
            });
        }
    }

    fn accept(&mut self, request: JoinRequest) {
        if self.busy.insert(request.id.clone()) {
            self.letting.push(request);
        }
    }

    /// Runs what the chat and the drawing asked for.
    fn fetch(&mut self, ctx: &egui::Context, hub: &Hub, config: &AppConfig) {
        let mut needs = self.chat.as_mut().map(|c| std::mem::take(&mut c.needs)).unwrap_or_default();
        needs.dedup();
        for need in needs {
            let hub = hub.clone();
            self.jobs.run(ctx, async move {
                match need {
                    Need::Overview => Done::Overview(hub.chat_channels().await),
                    Need::Page(id, before) => {
                        let result = hub.chat_messages(&id, before, None).await;
                        Done::Page(id, result)
                    }
                    Need::Newer(id, mut after) => {
                        let mut all = Vec::new();
                        while let Ok(page) = hub.chat_messages(&id, None, Some(after)).await {
                            let Some(last) = page.messages.last() else { break };
                            after = last.id;
                            all.extend(page.messages);
                            if !page.more {
                                break;
                            }
                        }
                        Done::Newer(all)
                    }
                    Need::Read(read) => {
                        let _ = hub.mark_chat_read(&read).await;
                        Done::Nothing
                    }
                }
            });
        }
        for path in std::mem::take(&mut self.photos.wanted) {
            let hub = hub.clone();
            self.jobs.run(ctx, async move {
                let pixels = match hub.photo(&path).await {
                    Some(bytes) => {
                        tokio::task::spawn_blocking(move || crate::photo::pixels(&bytes)).await.ok().flatten()
                    }
                    None => None,
                };
                Done::Photo(path, pixels)
            });
        }
        // Posters come from this user's own catalog: friends' links can carry
        // their tokens, so the Hub never passes them on.
        let watched = self.activity.iter().flat_map(|a| &a.friends).filter_map(|f| f.watching.as_ref());
        let missing: Vec<_> = watched
            .filter(|w| self.open && !self.posters.contains_key(&poster_key(w)))
            .map(|w| (poster_key(w), w.clone()))
            .collect();
        for (key, w) in missing {
            self.posters.insert(key.clone(), None);
            let config = config.clone();
            self.jobs.run(ctx, async move {
                let found = async {
                    let item = Item::lookup(&config, &w.meta_type, &w.meta_id, &w.title).await.ok()?;
                    if item.poster.is_some() {
                        return item.poster;
                    }
                    item.full_details().await.ok()?.0.poster
                };
                Done::Poster(key, found.await)
            });
        }
    }

    /// Open the bubble on the private chat with someone.
    fn message(&mut self, person: &Person) {
        let Some(chat) = &mut self.chat else { return };
        self.selected = Some(chat.direct(person));
        self.chatting = true;
        self.open = true;
    }

    /// Escape closes an open menu, then the panel, before the page sees it.
    pub fn keys(&mut self, ctx: &egui::Context) {
        if self.open && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            if Popup::is_any_open(ctx) {
                Popup::close_all(ctx);
            } else {
                self.open = false;
            }
        }
    }

    /// Tells the Hub this device is going away, so friends see it offline at
    /// once. Gives up after a second and a half.
    pub fn leave(&mut self, hub: &Hub) {
        // A report already on its way mustn't bring the device back online.
        self.jobs = Jobs::default();
        self.live = None;
        let gone = PresenceUpdate { watching: None, leaving: true };
        if let Ok(runtime) = tokio::runtime::Handle::try_current()
            && !hub.revoked()
        {
            let _ = runtime
                .block_on(async { tokio::time::timeout(Duration::from_millis(1500), hub.presence(&gone)).await });
        }
    }
}

fn poster_key(w: &FriendWatching) -> String {
    format!("{}/{}", w.meta_type, w.meta_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> AppConfig {
        serde_json::from_str(include_str!("../../../core/contract/config_response.json")).unwrap()
    }
    fn activity() -> Activity {
        serde_json::from_str(include_str!("../../../core/contract/activity.json")).unwrap()
    }

    #[tokio::test]
    async fn a_request_to_join_opens_the_bubble_once() {
        let ctx = egui::Context::default();
        let prefs = Preferences::default();
        let mut friends = Friends { chatting: true, ..Default::default() };
        friends.chat(&config());
        friends.receive(&ctx, &prefs, Done::Activity(Ok(activity())));
        assert!(friends.open && !friends.chatting);
        assert_eq!(friends.incoming().count(), 1);
        // Bob let this user in, so his room is joined.
        assert_eq!(friends.joining.as_ref().unwrap().0.room.as_deref(), Some("K7MQ2X"));
        friends.open = false;
        friends.receive(&ctx, &prefs, Done::Activity(Ok(activity())));
        assert!(!friends.open);
        friends.receive(&ctx, &prefs, Done::Activity(Err("offline".into())));
        assert!(friends.offline && friends.activity.is_some());
    }

    #[tokio::test]
    async fn letting_in_happens_once_per_request() {
        let mut friends = Friends::default();
        let request = activity().requests.remove(0);
        friends.accept(request.clone());
        friends.accept(request);
        assert_eq!(friends.letting.len(), 1);
    }

    #[tokio::test]
    async fn live_events_reach_the_chat_and_presence() {
        let mut friends = Friends::default();
        friends.chat(&config());
        friends.next_beat = Some(Instant::now() + BEAT);
        let message: ChatEvent = serde_json::from_str(include_str!("../../../core/contract/chat_event.json")).unwrap();
        friends.signal(Live::Event(Box::new(message)));
        assert_eq!(friends.chat.as_ref().unwrap().unread(), 1);
        friends.signal(Live::Connected);
        assert!(friends.chat.as_ref().unwrap().connected);
        assert!(friends.next_beat.unwrap() < Instant::now() + Duration::from_secs(1));
    }

    #[tokio::test]
    async fn every_view_draws_at_every_window_size() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let config = config();
        let (mut art, mut prefs) = (crate::art::Art::default(), Preferences::default());
        let room = Room::default();
        let page: ChatMessages =
            serde_json::from_str(include_str!("../../../core/contract/chat_messages.json")).unwrap();
        let overview =
            serde_json::from_str(include_str!("../../../core/contract/chat_overview_moderator.json")).unwrap();
        for size in [[600., 460.], [1160., 740.]] {
            for (chatting, selected, expect) in
                [(false, None, "Watching"), (true, None, "Start a private chat"), (true, Some("public"), "Message")]
            {
                let mut friends = Friends { open: true, chatting, ..Default::default() };
                friends.selected = selected.map(str::to_owned);
                let chat = friends.chat(&config);
                chat.view(selected);
                chat.page("public", Some(page.clone()));
                chat.overview(
                    serde_json::from_value(serde_json::to_value::<&ChatOverview>(&overview).unwrap()).unwrap(),
                );
                friends.activity = Some(activity());
                let mut texts = Vec::new();
                for time in 0..4 {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size.into())),
                        time: Some(f64::from(time)),
                        ..Default::default()
                    };
                    let mut output = ctx.run_ui(input, |ui| {
                        friends.show(ui.ctx(), &mut art, &mut prefs, &room, None);
                    });
                    output.textures_delta.clear();
                    texts = output
                        .shapes
                        .iter()
                        .filter_map(|s| match &s.shape {
                            egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                            _ => None,
                        })
                        .collect();
                }
                assert!(texts.iter().any(|t| t == expect), "{expect} in {texts:?}");
            }
        }
    }
}
