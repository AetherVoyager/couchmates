//! One upcoming episode per requested show. Air dates are catalog estimates,
//! not a promise that a stream will be available on the Hub.
use super::{ALERT, GOLD, Job, MUTED, launch, now, take};
use crate::catalog;
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use couchmates_core::api::{AppConfig, MediaRequest, MediaRequests, request_status};
use eframe::egui::{RichText, Ui};
use serde_json::Value;
use std::{cmp::Reverse, collections::BTreeMap};

struct Episode {
    at: DateTime<Utc>,
    title: String,
    season: u32,
    episode: u32,
    show: MediaRequest,
}

pub fn date(text: &str) -> Option<DateTime<Utc>> {
    if let Ok(t) = DateTime::parse_from_rfc3339(text) {
        return Some(t.to_utc());
    }
    if let Ok(t) = text.parse::<NaiveDateTime>() {
        return Some(t.and_utc());
    }
    Some(text.parse::<NaiveDate>().ok()?.and_hms_opt(0, 0, 0)?.and_utc())
}

fn number(value: &Value) -> Option<u32> {
    let n = value.as_u64().or_else(|| value.as_str()?.parse().ok())?;
    u32::try_from(n).ok().filter(|v| *v > 0)
}

fn shows(board: &MediaRequests) -> Vec<MediaRequest> {
    let mut shows = BTreeMap::new();
    for row in &board.requests {
        if row.kind != "series" || row.status == request_status::DECLINED {
            continue;
        }
        let entry = shows.entry(&row.title_id).or_insert_with(|| row.clone());
        entry.mine |= row.mine;
        entry.updated_at = entry.updated_at.max(row.updated_at);
    }
    let mut group: Vec<_> = shows.into_values().collect();
    group.sort_by_key(|r| (!r.mine, Reverse(r.updated_at)));
    group.truncate(24);
    group
}

fn schedule(shows: &[MediaRequest], meta: Vec<(String, Value)>, start: i64) -> Vec<Episode> {
    let mut episodes = BTreeMap::<String, Episode>::new();
    for (id, body) in meta {
        let Some(show) = shows.iter().find(|s| s.title_id == id) else { continue };
        let Some(videos) = body["videos"].as_array() else { continue };
        for video in videos {
            let Some(at) = video["released"].as_str().and_then(date) else { continue };
            if at.timestamp() <= start || at.timestamp() > start + 180 * 86400 {
                continue;
            }
            let (Some(season), Some(episode)) = (number(&video["season"]), number(&video["episode"])) else { continue };
            if episodes.get(&id).is_some_and(|old| (old.at, old.season, old.episode) <= (at, season, episode)) {
                continue;
            }
            let title = video["title"].as_str().or_else(|| video["name"].as_str()).unwrap_or_default().to_owned();
            episodes.insert(id.clone(), Episode { at, title, season, episode, show: show.clone() });
        }
    }
    let mut episodes: Vec<_> = episodes.into_values().collect();
    episodes.sort_by_key(|e| e.at);
    episodes
}

#[derive(Default)]
pub(super) struct Upcoming {
    job: Job<Vec<Episode>>,
    result: Option<Result<Vec<Episode>, String>>,
}

impl Upcoming {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        config: &AppConfig,
        board: &MediaRequests,
        filter: &str,
    ) -> Option<MediaRequest> {
        if let Some(result) = take(&mut self.job) {
            self.result = Some(result);
        }
        if self.job.is_none() && self.result.is_none() {
            let shows = shows(board);
            if shows.is_empty() {
                ui.label("No requested shows to check.");
                return None;
            }
            let config = config.clone();
            self.job = launch(ui.ctx(), async move {
                let ids = shows.iter().map(|r| r.title_id.clone()).collect::<Vec<_>>();
                let metadata = catalog::announced(&config, &ids).await?;
                Ok(schedule(&shows, metadata, now()))
            });
        }
        ui.colored_label(
            MUTED,
            "Next air dates for up to 24 requested shows over the next 180 days. Library availability may differ.",
        );
        let Some(result) = &self.result else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Checking episode schedules…");
            });
            return None;
        };
        let rows = match result {
            Ok(rows) => rows,
            Err(e) => {
                ui.colored_label(ALERT, e);
                return None;
            }
        };
        let mut selected = None;
        let mut count = 0;
        let query = filter.trim().to_lowercase();
        for row in rows.iter().filter(|r| r.at.timestamp() > now() && r.show.name.to_lowercase().contains(&query)) {
            count += 1;
            ui.separator();
            ui.push_id(&row.show.title_id, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(row.at.format("%b %d, %Y").to_string()).size(17.).strong().color(GOLD))
                        .on_hover_text(row.at.format("%a, %b %d at %H:%M UTC").to_string());
                    if ui.button(RichText::new(&row.show.name).size(18.).strong()).clicked() {
                        selected = Some(row.show.clone());
                    }
                    ui.colored_label(MUTED, format!("S{:02}  E{:02}", row.season, row.episode));
                    ui.label(&row.title);
                })
            });
        }
        if count == 0 {
            ui.label(if query.is_empty() { "No upcoming episodes announced." } else { "No matching shows." });
        }
        selected
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn requests_are_grouped_prioritized_and_limited() {
        let mut data: MediaRequests =
            serde_json::from_str(include_str!("../../../../core/contract/media_requests.json")).unwrap();
        let mut show = data.requests[1].clone();
        data.requests[1].status = "declined".into();
        assert!(shows(&data).is_empty());
        for i in 0..30 {
            show.title_id = format!("show{i}");
            show.updated_at = i;
            data.requests.push(show.clone());
        }
        data.requests[1].status = "pending".into();
        data.requests[1].mine = true;
        data.requests[1].updated_at = 0;
        let result = shows(&data);
        assert_eq!(result.len(), 24);
        assert!(result[0].mine);
        assert_eq!(result[1].title_id, "show29");
    }

    #[test]
    fn schedule_ignores_specials_and_invalid_dates_and_merges_providers() {
        let board: MediaRequests =
            serde_json::from_str(include_str!("../../../../core/contract/media_requests.json")).unwrap();
        let requested = shows(&board);
        let id = requested[0].title_id.clone();
        let start = date("2026-12-21").unwrap().timestamp();
        let data = vec![
            (
                id.clone(),
                json!({"videos":[
                    {"season":0,"episode":1,"released":"2026-12-22"},
                    {"season":2,"episode":2,"released":"2026-12-20"},
                    {"season":2,"episode":3,"released":"2026-12-35"},
                    {"season":2,"episode":4,"released":"2027-01-21"},
                    {"season":2,"episode":5,"released":"2027-12-31"}
                ]}),
            ),
            (
                id,
                json!({"videos":[
                    {"season":"2","episode":"3","released":"2026-12-22T23:45:00-05:00","title":"Snow"}
                ]}),
            ),
        ];
        let episodes = schedule(&requested, data, start);
        assert_eq!(episodes.len(), 1);
        assert_eq!(episodes[0].at, date("2026-12-23T04:45:00").unwrap());
        assert_eq!(episodes[0].title, "Snow");
        assert_eq!(episodes[0].episode, 3);
    }
}
