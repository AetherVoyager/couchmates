//! Watch history follows app/core/lib/src/library/progress.dart. Keep the latest
//! episode per show on Home even if an older episode is still resumable.
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};

#[derive(Serialize, Deserialize)]
pub struct History<T> {
    entries: VecDeque<Entry<T>>,
}

#[derive(Serialize, Deserialize)]
struct Entry<T> {
    title: String,
    video: String,
    position: f64,
    duration: f64,
    item: T,
}

impl<T> Entry<T> {
    fn resumable(&self) -> bool {
        self.position >= 60. && self.position / self.duration < 0.92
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
        self.entries.retain(|e| e.video != video);
        self.entries.push_front(Entry { title: title.to_owned(), video: video.to_owned(), position, duration, item });
        self.entries.truncate(200);
    }
    pub fn watched(&self, video: &str) -> bool {
        self.entries.iter().any(|e| e.video == video && e.position / e.duration >= 0.92)
    }
    pub fn forget(&mut self, video: &str) {
        self.entries.retain(|e| e.video != video);
    }
    pub(crate) fn try_map<U>(&self, mut transform: impl FnMut(&T) -> Result<U, String>) -> Result<History<U>, String> {
        let mut output = History::default();
        for e in self.entries.iter().take(200).rev() {
            output.save(&e.title, &e.video, transform(&e.item)?, e.position, e.duration);
        }
        Ok(output)
    }
    pub fn resume(&self, video: &str) -> Option<f64> {
        self.entries.iter().find(|e| e.video == video && e.resumable()).map(|e| e.position)
    }
    pub fn continuing(&self) -> impl Iterator<Item = &T> {
        let mut seen = HashSet::new();
        self.entries.iter().filter(move |e| seen.insert(&e.title) && e.resumable()).map(|e| &e.item)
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
        assert_eq!(h.continuing().copied().collect::<Vec<_>>(), ["movie", "one"]);
        h.save("series", "s2", "two", 92., 100.);
        assert_eq!(h.continuing().copied().collect::<Vec<_>>(), ["movie"]);
        assert_eq!(h.resume("s1"), Some(60.));
        assert_eq!(h.resume("s2"), None);
        assert!(h.watched("s2"));
        h.forget("s2");
        assert!(!h.watched("s2"));
        assert_eq!(h.continuing().copied().collect::<Vec<_>>(), ["movie", "one"]);
    }
    #[test]
    fn bounded_and_ignores_unknown_duration() {
        let mut h = History::default();
        for i in 0..201 {
            h.save(&i.to_string(), &i.to_string(), i, 100., 1000.);
        }
        h.save("200", "200", 200, 0., 0.);
        assert_eq!(h.resume("0"), None);
        assert_eq!(h.resume("200"), Some(100.));
        assert_eq!(h.continuing().count(), 200);
    }
}
