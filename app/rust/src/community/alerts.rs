//! Only request IDs and status strings are persisted, scoped to the account.
use super::{Community, GOLD, GREEN, Job, MUTED, launch, take};
use crate::hub::Hub;
use couchmates_core::api::{MediaRequest, MediaRequests, request_status};
use eframe::egui::{self, RichText, Ui};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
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
    arrivals: VecDeque<MediaRequest>,
    path: Option<PathBuf>,
    poll: Job<MediaRequests>,
    next: Option<Instant>,
    failed: bool,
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
    pub(super) fn invalidate(&mut self) {
        self.poll = None;
        self.next = None;
    }

    fn persist(&mut self) {
        if let Some(path) = &self.path {
            self.failed = replace(path, &self.memory).is_err();
        }
    }

    pub(super) fn update(&mut self, board: &MediaRequests) {
        let mut next = BTreeMap::new();
        self.arrivals
            .retain(|old| board.requests.iter().any(|r| r.mine && r.id == old.id && r.status == request_status::ADDED));
        for row in &board.requests {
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
                && !self.arrivals.iter().any(|r| r.kind == row.kind && r.title_id == row.title_id)
            {
                self.arrivals.push_back(row.clone());
            }
            state.notified = row.status.clone();
            next.insert(row.id.clone(), state);
        }
        if next != self.memory {
            self.memory = next;
            self.persist();
        }
        self.next = Some(Instant::now() + Duration::from_secs(300));
    }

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

    pub(super) fn hidden(&self, row: &MediaRequest) -> bool {
        self.memory.get(&row.id).is_some_and(|s| s.hidden.as_ref() == Some(&row.status))
    }

    pub(super) fn filters(&mut self, ui: &mut Ui, board: &MediaRequests) {
        if self.failed {
            ui.colored_label(GOLD, "Request alerts are available for this session only. Check your library folder.");
        }
        ui.horizontal_wrapped(|ui| {
            let answered = board.requests.iter().filter(|r| !super::open(r) && !self.hidden(r)).count();
            if answered > 0
                && ui
                    .button(format!("Clear answered ({answered})"))
                    .on_hover_text("Hide on this device until their status changes")
                    .clicked()
            {
                for row in &board.requests {
                    if !super::open(row)
                        && let Some(state) = self.memory.get_mut(&row.id)
                    {
                        state.hidden = Some(row.status.clone());
                    }
                }
                self.persist();
            }
            let hidden = self.memory.values().filter(|s| s.hidden.is_some()).count();
            if hidden > 0 && ui.button(format!("Restore {hidden} hidden")).clicked() {
                for state in self.memory.values_mut() {
                    state.hidden = None;
                }
                self.persist();
            }
        });
    }
}

impl Community {
    pub fn load_alerts(&mut self, path: PathBuf) {
        self.alerts = Alerts::default();
        match read(&path) {
            Ok(memory) => self.alerts.memory = memory,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(_) => {
                self.alerts.failed = true;
                return;
            }
        }
        self.alerts.path = Some(path);
    }

    pub fn unseen_count(&self) -> usize {
        self.alerts.memory.values().filter(|s| s.seen != s.notified).count()
    }

    pub fn take_title(&mut self) -> Option<MediaRequest> {
        self.selected.take()
    }

    pub(super) fn tick_alerts(&mut self, ctx: &egui::Context, hub: &Hub) {
        if let Some(result) = take(&mut self.alerts.poll) {
            match result {
                Ok(board) => self.apply_board(board),
                Err(_) => self.alerts.next = Some(Instant::now() + Duration::from_secs(60)),
            }
        }
        if self.alerts.poll.is_none()
            && self.alerts.next.is_none_or(|t| t <= Instant::now())
            && !(self.page == "Requests" && self.job.is_some())
        {
            let h = hub.clone();
            self.alerts.poll = launch(ctx, async move { h.requests().await });
        }
    }

    pub(super) fn apply_board(&mut self, board: MediaRequests) {
        self.alerts.poll = None;
        if self.board.as_ref() != Some(&board) {
            self.upcoming = Default::default();
        }
        self.alerts.update(&board);
        self.board = Some(board);
    }

    pub fn arrival(&mut self, ui: &mut Ui) {
        let Some(row) = self.alerts.arrivals.front() else { return };
        let mut dismiss = false;
        egui::Frame::new().fill(egui::Color32::from_rgb(24, 40, 40)).corner_radius(8).inner_margin(12).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("ADDED TO YOUR LIBRARY").size(12.).strong().color(GREEN));
                ui.strong(&row.name);
                if ui.button("View title").clicked() {
                    self.selected = Some(row.clone());
                    dismiss = true;
                }
                if ui.button("Dismiss").clicked() {
                    dismiss = true;
                }
                let more = self.alerts.arrivals.len() - 1;
                if more > 0 {
                    ui.colored_label(MUTED, format!("+{more} more"));
                }
            });
        });
        ui.add_space(8.);
        if dismiss {
            self.alerts.arrivals.pop_front();
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn board() -> MediaRequests {
        serde_json::from_str(include_str!("../../../../core/contract/media_requests.json")).unwrap()
    }

    #[test]
    fn first_check_is_quiet_and_only_my_changes_count() {
        let mut view = Community::default();
        let mut data = board();
        view.apply_board(data.clone());
        assert_eq!(view.unseen_count(), 0);
        data.requests[1].status = "added".into();
        view.apply_board(data.clone());
        assert!(view.alerts.arrivals.is_empty());
        assert_eq!(view.unseen_count(), 0);
        data.requests[0].status = "declined".into();
        view.apply_board(data.clone());
        assert_eq!(view.unseen_count(), 1);
        view.alerts.seen();
        assert_eq!(view.unseen_count(), 0);
        let row = &mut data.requests[0];
        view.alerts.memory.get_mut(&row.id).unwrap().hidden = Some(row.status.clone());
        assert!(view.alerts.hidden(row));
        row.status = "pending".into();
        view.apply_board(data.clone());
        assert!(!view.alerts.hidden(&data.requests[0]));
        view.apply_board(MediaRequests { requests: vec![] });
        assert!(view.alerts.memory.is_empty());
    }

    #[test]
    fn one_arrival_per_show_persists_without_storing_titles() {
        let path =
            std::env::temp_dir().join(format!("cm-test-alerts-{}-{}.json", std::process::id(), super::super::now()));
        let mut view = Community::default();
        view.load_alerts(path.clone());
        let mut a = board().requests.remove(1);
        a.mine = true;
        a.season = Some(2);
        a.episode = Some(4);
        let mut b = a.clone();
        b.id = "another".into();
        b.episode = Some(5);
        let mut data = MediaRequests { requests: vec![a, b] };
        view.apply_board(data.clone());
        for r in &mut data.requests {
            r.status = "added".into();
        }
        view.apply_board(data.clone());
        assert_eq!(view.alerts.arrivals.len(), 1);
        assert_eq!(view.unseen_count(), 2);
        assert!(!fs::read_to_string(&path).unwrap().contains(&data.requests[0].name));
        let mut restored = Community::default();
        restored.load_alerts(path.clone());
        restored.apply_board(data);
        assert!(restored.alerts.arrivals.is_empty());
        assert_eq!(restored.unseen_count(), 2);
        restored.alerts.seen();
        assert_eq!(restored.unseen_count(), 0);
        fs::remove_file(path).unwrap();
    }
}
