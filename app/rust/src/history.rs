//! Watch history follows app/core/lib/src/library/progress.dart. Keep the latest
//! episode per show on Home even if an older episode is still resumable.
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};

#[derive(Serialize, Deserialize)]
pub struct History<T> {
    entries: VecDeque<Entry<T>>,
}

/// The newest watched video of a title.
pub struct Latest<'a, T> {
    pub item: &'a T,
    pub video: &'a str,
    /// The video's own name, such as the episode's.
    pub label: &'a str,
    /// Watched part, from 0 to 1.
    pub fraction: f32,
}

/// Marking a long show watched must not push out everything else.
const KEPT: usize = 2000;

#[derive(Serialize, Deserialize)]
struct Entry<T> {
    title: String,
    video: String,
    #[serde(default)]
    label: String,
    position: f64,
    duration: f64,
    item: T,
}

impl<T> Entry<T> {
    fn resumable(&self) -> bool {
        self.position >= 60. && !self.finished()
    }
    fn finished(&self) -> bool {
        self.position / self.duration >= 0.92
    }
}

impl<T> Default for History<T> {
    fn default() -> Self {
        Self { entries: VecDeque::new() }
    }
}
impl<T> History<T> {
    pub fn save(&mut self, title: &str, video: &str, item: T, position: f64, duration: f64) {
        if !position.is_finite() || !duration.is_finite() || duration <= 0. || position < 0. {
            return;
        }
        let old = self.entries.iter().position(|e| e.video == video).and_then(|i| self.entries.remove(i));
        let label = old.map(|e| e.label).unwrap_or_default();
        let (title, video) = (title.to_owned(), video.to_owned());
        self.entries.push_front(Entry { title, video, label, position, duration, item });
        self.entries.truncate(KEPT);
    }
    /// Name a watched video, for the card that continues it.
    pub fn label(&mut self, video: &str, label: &str) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.video == video) {
            label.clone_into(&mut e.label);
        }
    }
    pub fn watched(&self, video: &str) -> bool {
        self.entries.iter().any(|e| e.video == video && e.finished())
    }
    pub fn forget(&mut self, video: &str) {
        self.entries.retain(|e| e.video != video);
    }
    pub(crate) fn try_map<U>(&self, mut transform: impl FnMut(&T) -> Result<U, String>) -> Result<History<U>, String> {
        let mut output = History::default();
        for e in self.entries.iter().rev() {
            output.save(&e.title, &e.video, transform(&e.item)?, e.position, e.duration);
            output.label(&e.video, &e.label);
        }
        Ok(output)
    }
    pub fn resume(&self, video: &str) -> Option<f64> {
        self.entries.iter().find(|e| e.video == video && e.resumable()).map(|e| e.position)
    }
    /// Seconds and part watched of a video that can be resumed.
    pub fn progress(&self, video: &str) -> Option<(f64, f32)> {
        let e = self.entries.iter().find(|e| e.video == video && e.resumable())?;
        Some((e.position, (e.position / e.duration) as f32))
    }
    /// The titles to continue, the newest first.
    pub fn continuing(&self) -> impl Iterator<Item = Latest<'_, T>> {
        let mut seen = HashSet::new();
        self.entries.iter().filter(move |e| seen.insert(&e.title) && e.resumable()).map(|e| Latest {
            item: &e.item,
            video: &e.video,
            label: &e.label,
            fraction: (e.position / e.duration) as f32,
        })
    }
    /// The video of a title that was watched last, and whether to its end.
    pub fn latest(&self, title: &str) -> Option<(&str, bool)> {
        self.entries.iter().find(|e| e.title == title).map(|e| (e.video.as_str(), e.finished()))
    }
    /// Every remembered title, to refresh what is known about them.
    pub fn items_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.entries.iter_mut().map(|e| &mut e.item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundary_and_latest_episode() {
        let mut h = History::default();
        h.save("series", "s1", "one", 59., 1000.);
        assert_eq!(h.resume("s1"), None);
        h.save("series", "s1", "one", 60., 1000.);
        h.save("film", "f", "movie", 91., 100.);
        assert_eq!(h.continuing().map(|c| *c.item).collect::<Vec<_>>(), ["movie", "one"]);
        h.save("series", "s2", "two", 92., 100.);
        assert_eq!(h.continuing().map(|c| *c.item).collect::<Vec<_>>(), ["movie"]);
        assert_eq!(h.resume("s1"), Some(60.));
        assert_eq!(h.resume("s2"), None);
        assert!(h.watched("s2"));
        assert_eq!(h.latest("series"), Some(("s2", true)));
        h.forget("s2");
        assert!(!h.watched("s2"));
        assert_eq!(h.continuing().map(|c| *c.item).collect::<Vec<_>>(), ["movie", "one"]);
    }
    #[test]
    fn bounded_and_ignores_unknown_duration() {
        let mut h = History::default();
        for i in 0..=KEPT {
            h.save(&i.to_string(), &i.to_string(), i, 100., 1000.);
        }
        let last = KEPT.to_string();
        h.save(&last, &last, KEPT, 0., 0.);
        assert_eq!(h.resume("0"), None);
        assert_eq!(h.resume(&last), Some(100.));
        assert_eq!(h.continuing().count(), KEPT);
    }
}
