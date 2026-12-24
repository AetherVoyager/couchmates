//! Titles and episodes people ask the admin for: the Requests page, the
//! request dialog and the request buttons on titles, as in the Flutter app.
//! Nothing here downloads anything; the admin adds titles by hand.
mod alerts;
mod board;
mod dialog;
mod page;
mod parts;
mod upcoming;
use crate::{
    catalog::{self, Item, Video},
    community::{Job, launch, take},
    hub::Hub,
    toasts,
};
pub use board::Group;
use board::{label, open, others};
use couchmates_core::api::{
    AppConfig, EpisodeAsk, MediaRequest, MediaRequestCancel, MediaRequestCreate, MediaRequestEpisodes, MediaRequests,
};
use eframe::egui::Context;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
pub use upcoming::date as release_date;

/// The Hub takes at most this many episodes in one ask.
const EPISODES_PER_ASK: usize = 40;

/// What a page wants the app to open.
pub enum Open {
    /// A title's page.
    Title(Item),
    /// Play this video of a title in the library at once.
    Play(Item, Vec<Video>, Video),
}

/// What an ask or a withdrawal changed, and what to tell the user.
struct Outcome {
    saved: Vec<MediaRequest>,
    board: Option<MediaRequests>,
    said: Result<Option<String>, String>,
}

/// A lookup that runs again when what it was made for changes.
struct Finding<T> {
    of: Option<String>,
    job: Job<T>,
    result: Option<Result<T, String>>,
}

impl<T> Default for Finding<T> {
    fn default() -> Self {
        Self { of: None, job: None, result: None }
    }
}

#[derive(Default)]
pub struct Requests {
    /// Every request, the most recently changed first, once they arrived.
    board: Option<Vec<MediaRequest>>,
    groups: Vec<Group>,
    load: Job<MediaRequests>,
    next: Option<Instant>,
    error: Option<String>,
    /// Asks and withdrawals under way, by the title or episode they are for.
    work: Vec<(String, Job<Outcome>)>,
    alerts: alerts::Alerts,
    /// "It's in the library now" notices that may still be on screen.
    offers: Vec<(String, MediaRequest)>,
    arrived: Finding<Vec<catalog::Arrived>>,
    upcoming: Finding<Vec<upcoming::Episode>>,
    tab: usize,
    /// The frame the page was last drawn in, to notice when it is opened.
    drawn: u64,
    dialog: Option<dialog::Dialog>,
    wanted: Option<Open>,
}

fn title_key(kind: &str, id: &str) -> String {
    format!("{kind}/{id}")
}

fn episode_key(item: &Item, video: &Video) -> String {
    format!("{}/{:?}:{:?}", title_key(&item.kind, &item.id), video.season, video.episode)
}

fn numbers(video: &Video) -> Option<(u32, u32)> {
    Some((u32::try_from(video.season?).ok()?, u32::try_from(video.episode?).ok()?))
}

fn https(poster: Option<&String>) -> Option<String> {
    poster.filter(|url| url.starts_with("https://")).cloned()
}

fn plural(asked: &[MediaRequest], name: &str) -> String {
    match asked {
        [one] => format!("Requested {}. You'll see when the admin answers.", label(one)),
        _ => format!("Requested {} episodes of {name}. You'll see when the admin answers.", asked.len()),
    }
}

/// Asks for episodes a few dozen at a time. Those saved before a failure count.
async fn ask_all(hub: &Hub, mut ask: MediaRequestEpisodes) -> (Vec<MediaRequest>, Result<(), String>) {
    let mut saved = Vec::new();
    let episodes = std::mem::take(&mut ask.episodes);
    for part in episodes.chunks(EPISODES_PER_ASK) {
        ask.episodes = part.to_vec();
        match hub.ask_for_episodes(&ask).await {
            Ok(answer) => saved.extend(answer.requests),
            Err(e) => return (saved, Err(e)),
        }
    }
    (saved, Ok(()))
}

impl Requests {
    /// Remember what the user has seen in this account's file.
    pub fn remember(&mut self, path: PathBuf) {
        self.alerts = alerts::Alerts::load(path);
    }

    /// Whether the admin answered something the user hasn't looked at.
    pub fn unseen(&self) -> bool {
        self.alerts.unseen()
    }

    /// What a page, dialog or notice asked to open.
    pub fn take_open(&mut self) -> Option<Open> {
        self.wanted.take()
    }

    /// Fetch the requests and what depends on them again.
    pub fn refresh(&mut self) {
        self.next = None;
        self.arrived = Default::default();
        self.upcoming = Default::default();
    }

    /// Runs once per frame while signed in: collects answers, checks for
    /// news every few minutes and offers titles that just arrived.
    pub fn tick(&mut self, ctx: &Context, hub: &Hub, config: &AppConfig) {
        if let Some(answer) = take(&mut self.load) {
            match answer {
                Ok(board) => {
                    self.error = None;
                    self.next = Some(Instant::now() + Duration::from_secs(300));
                    self.keep(ctx, board.requests);
                }
                Err(e) => {
                    self.error = Some(e);
                    self.next = Some(Instant::now() + Duration::from_secs(60));
                }
            }
        }
        let mut done = Vec::new();
        self.work.retain_mut(|(_, job)| match take(job) {
            Some(outcome) => {
                done.push(outcome);
                false
            }
            None => true,
        });
        for outcome in done {
            self.finish(ctx, outcome);
        }
        let now = Instant::now();
        if self.load.is_none() && self.next.is_none_or(|t| t <= now) && !hub.revoked() {
            let hub = hub.clone();
            self.load = launch(ctx, async move { hub.requests().await });
            self.next = Some(now + Duration::from_secs(60));
        }
        if let Some(at) = self.next {
            ctx.request_repaint_after(at.saturating_duration_since(now));
        }
        let watch = self.offers.iter().position(|(tag, _)| toasts::taken(ctx, tag));
        if let Some(i) = watch {
            let (_, row) = self.offers.remove(i);
            self.open_title(config, &row);
        }
    }

    fn keep(&mut self, ctx: &Context, rows: Vec<MediaRequest>) {
        for row in self.alerts.update(&rows) {
            let tag = format!("request/{}", title_key(&row.kind, &row.title_id));
            let text = format!("{} is in the library now. You asked for it.", label(&row));
            toasts::offer(ctx, &tag, text, "Watch");
            self.offers.retain(|(t, _)| *t != tag);
            self.offers.push((tag, row));
        }
        self.groups = board::grouped(&rows);
        self.board = Some(rows);
    }

    fn finish(&mut self, ctx: &Context, outcome: Result<Outcome, String>) {
        let said = match outcome {
            Ok(outcome) => {
                let rows = match outcome.board {
                    Some(board) => board.requests,
                    None => {
                        let mut rows = outcome.saved;
                        let old = self.board.take().unwrap_or_default();
                        rows.extend(old.into_iter().filter(|r| rows.iter().all(|s| s.id != r.id)).collect::<Vec<_>>());
                        rows
                    }
                };
                self.keep(ctx, rows);
                // An answer already on its way may predate this change.
                self.load = None;
                self.next = None;
                outcome.said
            }
            Err(e) => Err(e),
        };
        match said {
            Ok(Some(text)) => toasts::success(ctx, text),
            Ok(None) => {}
            Err(e) => toasts::error(ctx, e),
        }
    }

    fn busy(&self, key: &str) -> bool {
        self.work.iter().any(|(k, _)| k == key)
    }

    fn run(&mut self, ctx: &Context, key: String, job: impl Future<Output = Outcome> + Send + 'static) {
        if !self.busy(&key) {
            self.work.push((key, launch(ctx, async move { Ok(job.await) })));
        }
    }

    /// The request for a movie or a whole show, if anyone asked for it.
    pub fn of(&self, item: &Item) -> Option<&MediaRequest> {
        self.group(item)?.rows.iter().find(|r| r.season.is_none() || r.episode.is_none())
    }

    /// Every request for a title and its episodes.
    pub fn group(&self, item: &Item) -> Option<&Group> {
        self.groups.iter().find(|g| g.first().kind == item.kind && g.first().title_id == item.id)
    }

    fn of_episode(&self, item: &Item, video: &Video) -> Option<&MediaRequest> {
        let (s, e) = numbers(video)?;
        self.group(item)?.rows.iter().find(|r| r.season == Some(s) && r.episode == Some(e))
    }

    /// The episodes that are out and the user could still ask for: nobody
    /// asked, only someone else did, or it was declined.
    fn askable(&self, item: &Item, videos: &[Video]) -> Vec<Video> {
        let can = |v: &&Video| catalog::requestable(v) && can_ask(self.of_episode(item, v));
        videos.iter().filter(can).cloned().collect()
    }

    /// Ask for a title, or one episode of it, or join whoever asked before.
    fn ask(&mut self, ctx: &Context, hub: &Hub, item: &Item, video: Option<&Video>) {
        let key = video.map_or_else(|| title_key(&item.kind, &item.id), |v| episode_key(item, v));
        let episode = video.and_then(numbers);
        let body = MediaRequestCreate {
            kind: item.kind.clone(),
            title_id: item.id.clone(),
            name: item.name.clone(),
            year: item.year.clone(),
            poster: https(item.poster.as_ref()),
            season: episode.map(|n| n.0),
            episode: episode.map(|n| n.1),
            episode_title: video.map(|v| v.name.clone()).filter(|n| episode.is_some() && !n.is_empty()),
        };
        let hub = hub.clone();
        self.run(ctx, key, async move {
            match hub.ask_for_title(&body).await {
                Ok(row) => {
                    let said = match row.requested_by.len().saturating_sub(1) {
                        0 => format!("Requested {}. You'll see when the admin answers.", label(&row)),
                        n => {
                            let who = if n == 1 { "1 other person".into() } else { others(n) };
                            format!("Added you to the request for {}. {who} asked too.", label(&row))
                        }
                    };
                    Outcome { saved: vec![row], board: None, said: Ok(Some(said)) }
                }
                Err(e) => Outcome { saved: Vec::new(), board: None, said: Err(e) },
            }
        });
    }

    fn ask_for_episodes(&mut self, ctx: &Context, hub: &Hub, item: &Item, key: String, videos: &[Video]) {
        let ask = MediaRequestEpisodes {
            title_id: item.id.clone(),
            name: item.name.clone(),
            year: item.year.clone(),
            poster: https(item.poster.as_ref()),
            episodes: videos
                .iter()
                .filter_map(|v| {
                    let (season, episode) = numbers(v)?;
                    Some(EpisodeAsk { season, episode, title: Some(v.name.clone()).filter(|n| !n.is_empty()) })
                })
                .collect(),
        };
        let (hub, name) = (hub.clone(), item.name.clone());
        self.run(ctx, key, async move {
            let (saved, result) = ask_all(&hub, ask).await;
            let said = result.map(|()| Some(plural(&saved, &name)));
            Outcome { saved, board: None, said }
        });
    }

    /// "I want it too", for every part of it the user isn't on yet.
    fn join(&mut self, ctx: &Context, hub: &Hub, group: &Group) {
        let first = group.first();
        let (name, key) = (first.name.clone(), title_key(&first.kind, &first.title_id));
        let said = format!("Added you to the request for {name}.");
        let hub = hub.clone();
        if first.kind == "movie" {
            let body = MediaRequestCreate {
                kind: first.kind.clone(),
                title_id: first.title_id.clone(),
                name,
                year: first.year.clone(),
                poster: https(first.poster.as_ref()),
                season: None,
                episode: None,
                episode_title: None,
            };
            self.run(ctx, key, async move {
                match hub.ask_for_title(&body).await {
                    Ok(row) => Outcome { saved: vec![row], board: None, said: Ok(Some(said)) },
                    Err(e) => Outcome { saved: Vec::new(), board: None, said: Err(e) },
                }
            });
            return;
        }
        let ask = MediaRequestEpisodes {
            title_id: first.title_id.clone(),
            name,
            year: first.year.clone(),
            poster: https(first.poster.as_ref()),
            episodes: group
                .joinable()
                .filter_map(|r| {
                    Some(EpisodeAsk { season: r.season?, episode: r.episode?, title: r.episode_title.clone() })
                })
                .collect(),
        };
        self.run(ctx, key, async move {
            let (saved, result) = ask_all(&hub, ask).await;
            Outcome { saved, board: None, said: result.map(|()| Some(said)) }
        });
    }

    /// Take the user off these requests of a title.
    fn withdraw(&mut self, ctx: &Context, hub: &Hub, key: String, ids: Vec<String>, said: Option<String>) {
        let hub = hub.clone();
        self.run(ctx, key, async move {
            let mut result = Ok(said);
            for id in ids {
                if let Err(e) = hub.withdraw_request(&MediaRequestCancel { id }).await {
                    result = Err(e);
                    break;
                }
            }
            Outcome { saved: Vec::new(), board: hub.requests().await.ok(), said: result }
        });
    }

    fn open_title(&mut self, config: &AppConfig, row: &MediaRequest) {
        if let Ok(item) = Item::requested(config, row) {
            self.wanted = Some(Open::Title(item));
        }
    }
}

fn can_ask(request: Option<&MediaRequest>) -> bool {
    request.is_none_or(|r| r.status == couchmates_core::api::request_status::DECLINED || (!r.mine && open(r)))
}
