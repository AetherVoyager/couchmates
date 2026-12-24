//! One upcoming episode per requested show. Air dates are catalog estimates,
//! not a promise that a stream will be available on the Hub.
use crate::catalog;
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use couchmates_core::api::{AppConfig, MediaRequest, request_status};
use serde_json::Value;
use std::{cmp::Reverse, collections::BTreeMap};

pub(super) struct Episode {
    pub at: DateTime<Utc>,
    pub title: String,
    pub poster: Option<String>,
    pub season: u32,
    pub episode: u32,
    pub show: MediaRequest,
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

fn shows(board: &[MediaRequest]) -> Vec<MediaRequest> {
    let mut shows = BTreeMap::new();
    for row in board {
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
            let poster = body["poster"].as_str().filter(|url| catalog::http_url(url)).map(str::to_owned);
            episodes.insert(id.clone(), Episode { at, title, poster, season, episode, show: show.clone() });
        }
    }
    let mut episodes: Vec<_> = episodes.into_values().collect();
    let place = |e: &Episode| shows.iter().position(|s| s.title_id == e.show.title_id);
    episodes.sort_by_key(|e| (e.at, place(e)));
    episodes
}

/// The next episode of up to 24 requested shows, soonest first.
pub(super) async fn find(config: AppConfig, board: Vec<MediaRequest>) -> Result<Vec<Episode>, String> {
    let shows = shows(&board);
    if shows.is_empty() {
        return Ok(Vec::new());
    }
    let ids = shows.iter().map(|r| r.title_id.clone()).collect::<Vec<_>>();
    let metadata = catalog::announced(&config, &ids).await?;
    Ok(schedule(&shows, metadata, Utc::now().timestamp()))
}

/// "Tomorrow", "In 5 days", "In 3 weeks".
pub(super) fn airs(at: NaiveDate, today: NaiveDate) -> String {
    match (at - today).num_days() {
        ..=0 => "Today".into(),
        1 => "Tomorrow".into(),
        days @ 2..14 => format!("In {days} days"),
        days @ 14..60 => format!("In {} weeks", (days as f32 / 7.).round()),
        days => format!("In {} months", (days as f32 / 30.).round()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::board::sample;
    use super::*;
    use serde_json::json;

    #[test]
    fn air_dates_read_as_days_weeks_or_months() {
        let today: NaiveDate = "2026-12-24".parse().unwrap();
        for (days, text) in [
            (0, "Today"),
            (1, "Tomorrow"),
            (13, "In 13 days"),
            (14, "In 2 weeks"),
            (59, "In 8 weeks"),
            (75, "In 3 months"),
        ] {
            assert_eq!(airs(today + chrono::TimeDelta::days(days), today), text);
        }
    }

    #[test]
    fn requests_are_grouped_prioritized_and_limited() {
        let mut data = sample();
        let mut show = data[1].clone();
        data[1].status = "declined".into();
        assert!(shows(&data).is_empty());
        for i in 0..30 {
            show.title_id = format!("show{i}");
            show.updated_at = i;
            data.push(show.clone());
        }
        data[1].status = "pending".into();
        data[1].mine = true;
        data[1].updated_at = 0;
        let result = shows(&data);
        assert_eq!(result.len(), 24);
        assert!(result[0].mine);
        assert_eq!(result[1].title_id, "show29");
    }

    #[test]
    fn schedule_ignores_specials_and_invalid_dates_and_merges_providers() {
        let requested = shows(&sample());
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
