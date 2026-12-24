//! Which of the user's requests changed since they last looked, which just
//! reached the library, and which answered ones they cleared from the list.
//! Only request IDs and status strings are persisted, scoped to the account.
use super::board::{Group, open};
use couchmates_core::api::{MediaRequest, request_status};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Default, Serialize, Deserialize, Clone, PartialEq)]
struct Status {
    seen: String,
    notified: String,
    #[serde(default)]
    hidden: Option<String>,
}

#[derive(Default)]
pub(super) struct Alerts {
    memory: BTreeMap<String, Status>,
    path: Option<PathBuf>,
}

fn read(path: &Path) -> io::Result<BTreeMap<String, Status>> {
    let mut data = Vec::new();
    fs::File::open(path)?.take(4 * 1024 * 1024).read_to_end(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}

fn replace(path: &Path, memory: &BTreeMap<String, Status>) -> io::Result<()> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(parent)?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut out = options.open(&tmp)?;
    let result = (|| {
        out.write_all(&serde_json::to_vec(memory)?)?;
        out.sync_all()?;
        drop(out);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

impl Alerts {
    /// An unreadable file is left alone and this session keeps its own notes.
    pub(super) fn load(path: PathBuf) -> Self {
        match read(&path) {
            Ok(memory) => Self { memory, path: Some(path) },
            Err(e) if e.kind() == io::ErrorKind::NotFound => Self { path: Some(path), ..Default::default() },
            Err(_) => Self::default(),
        }
    }

    // Failing to save only means a notice may show again after a restart.
    fn persist(&self) {
        if let Some(path) = &self.path {
            let _ = replace(path, &self.memory);
        }
    }

    /// Compares with what was known. Gives back the user's requests that just
    /// reached the library, one per title.
    pub(super) fn update(&mut self, board: &[MediaRequest]) -> Vec<MediaRequest> {
        let mut next = BTreeMap::new();
        let mut arrivals: Vec<MediaRequest> = Vec::new();
        for row in board {
            let mut state = self.memory.get(&row.id).cloned().unwrap_or_default();
            if !row.mine || state.seen.is_empty() {
                state.seen = row.status.clone();
                state.notified = row.status.clone();
            }
            if state.hidden.as_ref() != Some(&row.status) {
                state.hidden = None;
            }
            if row.mine
                && row.status == request_status::ADDED
                && state.notified != row.status
                && !arrivals.iter().any(|r| r.kind == row.kind && r.title_id == row.title_id)
            {
                arrivals.push(row.clone());
            }
            state.notified = row.status.clone();
            next.insert(row.id.clone(), state);
        }
        if next != self.memory {
            self.memory = next;
            self.persist();
        }
        arrivals
    }

    /// The user is looking at the requests.
    pub(super) fn seen(&mut self) {
        let mut changed = false;
        for s in self.memory.values_mut() {
            if s.seen != s.notified {
                s.seen = s.notified.clone();
                changed = true;
            }
        }
        if changed {
            self.persist();
        }
    }

    /// Whether there are changes the user hasn't looked at.
    pub(super) fn unseen(&self) -> bool {
        self.memory.values().any(|s| s.seen != s.notified)
    }

    /// Cleared from the list, and unchanged since.
    pub(super) fn cleared(&self, group: &Group) -> bool {
        group
            .rows
            .iter()
            .all(|row| !open(row) && self.memory.get(&row.id).is_some_and(|s| s.hidden.as_ref() == Some(&row.status)))
    }

    /// Clear answered titles from the list until their status changes.
    pub(super) fn clear<'a>(&mut self, groups: impl Iterator<Item = &'a Group>) {
        for row in groups.flat_map(|g| &g.rows) {
            if let Some(state) = self.memory.get_mut(&row.id) {
                state.hidden = Some(row.status.clone());
            }
        }
        self.persist();
    }
}

#[cfg(test)]
mod tests {
    use super::super::board::{grouped, sample};
    use super::*;

    #[test]
    fn first_check_is_quiet_and_only_my_changes_count() {
        let mut alerts = Alerts::default();
        let mut rows = sample();
        assert!(alerts.update(&rows).is_empty() && !alerts.unseen());
        rows[1].status = "added".into();
        assert!(alerts.update(&rows).is_empty() && !alerts.unseen());
        rows[0].status = "declined".into();
        alerts.update(&rows);
        assert!(alerts.unseen());
        alerts.seen();
        assert!(!alerts.unseen());
        alerts.update(&[]);
        assert!(alerts.memory.is_empty());
    }

    #[test]
    fn cleared_titles_return_when_they_change() {
        let mut alerts = Alerts::default();
        let mut rows = sample();
        rows[0].status = "declined".into();
        alerts.update(&rows);
        let groups = grouped(&rows);
        alerts.clear(groups.iter().filter(|g| !g.waiting()));
        assert!(alerts.cleared(&groups[0]) && !alerts.cleared(&groups[1]));
        rows[0].status = "pending".into();
        alerts.update(&rows);
        assert!(!alerts.cleared(&grouped(&rows)[0]));
    }

    #[test]
    fn one_arrival_per_show_persists_without_storing_titles() {
        let path = std::env::temp_dir().join(format!("cm-test-alerts-{}.json", std::process::id()));
        let _ = fs::remove_file(&path);
        let mut alerts = Alerts::load(path.clone());
        let mut a = sample().remove(1);
        (a.mine, a.season, a.episode) = (true, Some(2), Some(4));
        let mut b = a.clone();
        (b.id, b.episode) = ("another".into(), Some(5));
        let mut rows = [a, b];
        alerts.update(&rows);
        rows.iter_mut().for_each(|r| r.status = "added".into());
        assert_eq!(alerts.update(&rows).len(), 1);
        assert!(!fs::read_to_string(&path).unwrap().contains(&rows[0].name));
        let mut restored = Alerts::load(path.clone());
        assert!(restored.update(&rows).is_empty() && restored.unseen());
        restored.seen();
        assert!(!Alerts::load(path.clone()).unseen());
        fs::remove_file(path).unwrap();
    }
}
