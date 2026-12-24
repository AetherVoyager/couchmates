//! Which titles on the shelves the library has, so posters can say so. Titles
//! from a library catalog are known to be there. Others are looked up when
//! their poster comes into view, a few at a time and once per session.
use crate::{catalog::Item, work::Job};
use std::collections::HashMap;

/// How many titles are looked up at the same time.
const AT_ONCE: usize = 3;

enum Answer {
    Asking(Job<Option<bool>>),
    /// None when it couldn't be found out. Such a poster isn't marked.
    Known(Option<bool>),
}

#[derive(Default)]
pub struct Owned(HashMap<(String, String), Answer>);

impl Owned {
    /// Whether the library has a title, once that is known.
    pub fn get(&mut self, ctx: &eframe::egui::Context, item: &Item) -> Option<bool> {
        if item.in_library {
            return Some(true);
        }
        let key = (item.kind.clone(), item.id.clone());
        if let Some(Answer::Known(known)) = self.0.get(&key) {
            return *known;
        }
        for answer in self.0.values_mut() {
            if let Answer::Asking(job) = answer {
                let known = job.take();
                if known.is_some() || !job.busy() {
                    *answer = Answer::Known(known.flatten());
                }
            }
        }
        let asking = self.0.values().filter(|a| matches!(a, Answer::Asking(_))).count();
        if asking < AT_ONCE && !self.0.contains_key(&key) {
            let item = item.clone();
            self.0.insert(key, Answer::Asking(Job::new(ctx, async move { item.owned().await })));
        }
        None
    }

    /// Forget the answers, so titles added since are found.
    pub fn clear(&mut self) {
        self.0.clear();
    }
}
