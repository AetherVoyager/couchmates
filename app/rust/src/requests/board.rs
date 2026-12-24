//! The requests as the pages show them: grouped by title, most wanted first.
//! As the Flutter app's request_board.dart.
use couchmates_core::api::{MediaRequest, request_status};
use std::cmp::Reverse;

/// Still waiting for the admin.
pub(super) fn open(row: &MediaRequest) -> bool {
    matches!(row.status.as_str(), request_status::PENDING | request_status::APPROVED)
}

/// "Breaking Bad S2 E5", or the name.
pub(super) fn label(row: &MediaRequest) -> String {
    match (row.season, row.episode) {
        (Some(s), Some(e)) => format!("{} S{s} E{e}", row.name),
        _ => row.name.clone(),
    }
}

/// A movie or show and the requests for it: one, or one per episode in
/// order. Never empty.
#[derive(Clone, PartialEq, Debug)]
pub struct Group {
    pub rows: Vec<MediaRequest>,
}

impl Group {
    pub fn first(&self) -> &MediaRequest {
        &self.rows[0]
    }
    pub fn mine(&self) -> bool {
        self.rows.iter().any(|r| r.mine)
    }
    pub fn episodes(&self) -> bool {
        self.rows.iter().any(|r| r.season.is_some() && r.episode.is_some())
    }
    /// The status that matters most: waiting, then approved, added, declined.
    pub fn status(&self) -> &str {
        [request_status::PENDING, request_status::APPROVED, request_status::ADDED]
            .into_iter()
            .find(|s| self.rows.iter().any(|r| r.status == *s))
            .unwrap_or(request_status::DECLINED)
    }
    pub(super) fn waiting(&self) -> bool {
        self.rows.iter().any(open)
    }
    pub(super) fn changed_at(&self) -> i64 {
        self.rows.iter().map(|r| r.updated_at).max().unwrap_or_default()
    }
    /// When it was last marked as added, if it was.
    pub(super) fn added_at(&self) -> Option<i64> {
        self.rows.iter().filter(|r| r.status == request_status::ADDED).map(|r| r.updated_at).max()
    }
    /// Everyone who asked for any part of it, first askers first.
    pub(super) fn askers(&self) -> Vec<&str> {
        let mut names: Vec<&str> = Vec::new();
        for name in self.rows.iter().flat_map(|r| &r.requested_by) {
            if !names.contains(&name.as_str()) {
                names.push(name);
            }
        }
        names
    }
    /// The waiting requests the user isn't on yet. A whole-show request from
    /// an older app can't be joined; its episodes are asked for on its page.
    pub(super) fn joinable(&self) -> impl Iterator<Item = &MediaRequest> {
        self.rows
            .iter()
            .filter(|r| open(r) && !r.mine && (r.kind == "movie" || (r.season.is_some() && r.episode.is_some())))
    }
    /// The user's requests that can still be withdrawn.
    pub(super) fn withdrawable(&self) -> impl Iterator<Item = &MediaRequest> {
        self.rows.iter().filter(|r| open(r) && r.mine)
    }
    /// "S1 E2, E3 · S2 E1" for episodes.
    pub(super) fn episodes_text(&self) -> Option<String> {
        let mut text = String::new();
        let mut last = None;
        for (s, e) in self.rows.iter().filter_map(|r| Some((r.season?, r.episode?))) {
            if last == Some(s) {
                text.push_str(&format!(", E{e}"));
            } else {
                text.push_str(&format!("{}S{s} E{e}", if text.is_empty() { "" } else { " · " }));
            }
            last = Some(s);
        }
        (!text.is_empty()).then_some(text)
    }
    /// "Movie · 1999 · You and 2 others asked".
    pub(super) fn summary(&self) -> String {
        let (first, askers) = (self.first(), self.askers());
        let who = match askers.len() {
            0 | 1 if self.mine() => Some("You asked".to_owned()),
            0 => None,
            n if self.mine() => Some(format!("You and {} asked", others(n - 1))),
            n => {
                let more = if n > 3 { format!(" +{}", n - 3) } else { String::new() };
                Some(format!("Asked by {}{more}", askers[..n.min(3)].join(", ")))
            }
        };
        let kind = if first.kind == "series" { "Series" } else { "Movie" };
        [Some(kind.to_owned()), first.year.clone(), self.episodes_text(), who]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
    }
    /// The admin's notes, each once.
    pub(super) fn notes(&self) -> Vec<&str> {
        let mut notes: Vec<&str> = Vec::new();
        for note in self.rows.iter().filter_map(|r| r.note.as_deref()) {
            if !notes.contains(&note) {
                notes.push(note);
            }
        }
        notes
    }
}

pub(super) fn others(n: usize) -> String {
    if n == 1 { "1 other".into() } else { format!("{n} others") }
}

/// The requests by title, in the order their newest request comes.
pub(super) fn grouped(rows: &[MediaRequest]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for row in rows {
        match groups.iter_mut().find(|g| g.first().kind == row.kind && g.first().title_id == row.title_id) {
            Some(group) => group.rows.push(row.clone()),
            None => groups.push(Group { rows: vec![row.clone()] }),
        }
    }
    for group in &mut groups {
        group.rows.sort_by_key(|r| (r.season, r.episode));
    }
    groups
}

/// Most wanted first: waiting ones by how many people asked, then the newest
/// change. Answered ones follow, newest first.
pub(super) fn most_wanted(mut groups: Vec<&Group>) -> Vec<&Group> {
    groups.sort_by_cached_key(|g| {
        let waiting = g.waiting();
        (!waiting, Reverse(if waiting { g.askers().len() } else { 0 }), Reverse(g.changed_at()))
    });
    groups
}

#[cfg(test)]
pub(super) fn sample() -> Vec<MediaRequest> {
    let text = include_str!("../../../../core/contract/media_requests.json");
    serde_json::from_str::<couchmates_core::api::MediaRequests>(text).unwrap().requests
}

#[cfg(test)]
mod tests {
    use super::*;

    fn episode(s: u32, e: u32, status: &str, mine: bool) -> MediaRequest {
        let mut row = sample().remove(1);
        (row.id, row.season, row.episode) = (format!("{s}:{e}"), Some(s), Some(e));
        (row.status, row.mine) = (status.into(), mine);
        row
    }

    #[test]
    fn episodes_share_one_group_with_the_status_that_matters() {
        let mut rows = vec![episode(2, 1, "added", true), sample().remove(0)];
        rows.extend([episode(1, 3, "approved", true), episode(1, 2, "pending", false)]);
        let groups = grouped(&rows);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].episodes_text().unwrap(), "S1 E2, E3 · S2 E1");
        assert_eq!(groups[0].status(), "pending");
        assert_eq!(groups[0].joinable().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["1:2"]);
        assert_eq!(groups[0].withdrawable().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["1:3"]);
        assert_eq!(groups[1].summary(), "Movie · 1999 · You and 1 other asked");
    }

    #[test]
    fn whole_show_requests_cannot_be_joined() {
        assert_eq!(grouped(&sample())[1].joinable().count(), 0);
    }

    #[test]
    fn waiting_titles_with_most_askers_come_first() {
        let named = |id: &str, status: &str, by: usize, at: i64| {
            let mut row = sample().remove(0);
            (row.title_id, row.status, row.updated_at) = (id.into(), status.into(), at);
            row.requested_by = (0..by).map(|i| format!("P{i}")).collect();
            row
        };
        let rows = [
            named("done", "added", 9, 90),
            named("one", "pending", 1, 80),
            named("older", "approved", 3, 10),
            named("newer", "pending", 3, 20),
            named("no", "declined", 1, 95),
        ];
        let groups = grouped(&rows);
        let order: Vec<_> = most_wanted(groups.iter().collect()).iter().map(|g| g.first().title_id.as_str()).collect();
        assert_eq!(order, ["newer", "older", "one", "no", "done"]);
        assert_eq!(groups[2].summary(), "Movie · 1999 · You and 2 others asked");
    }

    #[test]
    fn long_lists_of_other_askers_are_cut() {
        let mut row = sample().remove(0);
        row.mine = false;
        row.requested_by = ["A", "B", "C", "D", "E"].map(String::from).to_vec();
        assert_eq!(grouped(&[row])[0].summary(), "Movie · 1999 · Asked by A, B, C +2");
    }
}
