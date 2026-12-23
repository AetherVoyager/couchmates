//! Each open player owns its search, so a late download can never attach
//! itself to the next episode. Hub credentials stay in the Hub client.
mod lookup;
use crate::{
    hub::Hub,
    languages,
    transport::menus::{Mark, row},
};
use couchmates_core::api::{SubtitleDownloadRequest, SubtitleResult, SubtitleSearchRequest};
use eframe::egui::{self, Ui};
use tokio::sync::oneshot;

enum Reply {
    Results(Vec<SubtitleResult>),
    Download(String, String),
    Free(Vec<lookup::Track>),
}

#[derive(Default)]
pub(crate) struct Search {
    pub stream: String,
    free: Vec<lookup::Track>,
    query: String,
    language: Option<String>,
    results: Vec<SubtitleResult>,
    pending: Option<oneshot::Receiver<Result<Reply, String>>>,
    pub message: String,
    pub loading: bool,
    /// Whether the last subtitle file opened.
    pub loaded: bool,
    searched: bool,
}

fn request_for(mut request: SubtitleSearchRequest, query: &str, languages: &str) -> SubtitleSearchRequest {
    if !query.trim().is_empty() {
        request.query = Some(query.trim().to_owned());
        request.imdb = None;
    }
    request.languages = languages.split(',').map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned).collect();
    request
}

/// The file it was made for, and what sets it apart.
fn description(row: &SubtitleResult) -> (String, String) {
    let title = if row.release.is_empty() { row.file_name.as_deref().unwrap_or("Subtitle") } else { &row.release };
    let mut note = if row.hash_match { "Best match".into() } else { languages::name(&row.language) };
    if row.hearing_impaired {
        note.push_str(" · SDH");
    }
    if row.machine_translated {
        note.push_str(" · Auto");
    }
    (title.to_owned(), note)
}

impl Search {
    fn start(&mut self, ui: &Ui, work: impl Future<Output = Result<Reply, String>> + Send + 'static) {
        let (tx, rx) = oneshot::channel();
        let ctx = ui.ctx().clone();
        self.pending = Some(rx);
        tokio::spawn(async move {
            let mut tx = tx;
            tokio::select! {
                _=tx.closed()=>{},
                result=work=>{let _=tx.send(result);ctx.request_repaint();}
            }
        });
    }

    pub fn poll(&mut self) -> Option<(String, String)> {
        let result = match self.pending.as_mut()?.try_recv() {
            Ok(result) => result,
            Err(oneshot::error::TryRecvError::Empty) => return None,
            Err(_) => Err("Subtitle request interrupted. Please retry.".into()),
        };
        self.pending = None;
        match result {
            Ok(Reply::Download(url, title)) => return Some((url, title)),
            Ok(Reply::Free(tracks)) => {
                self.message = if tracks.is_empty() { "Nothing found. Try another language." } else { "" }.into();
                self.free = tracks;
            }
            Ok(Reply::Results(mut results)) => {
                results.sort_by_key(|s| (!s.hash_match, std::cmp::Reverse(s.downloads)));
                self.message = if results.is_empty() {
                    "Nothing found. Try another name or language.".into()
                } else {
                    String::new()
                };
                self.results = results;
            }
            Err(e) => self.message = e,
        }
        None
    }

    fn search(&mut self, ui: &Ui, hub: &Hub, request: &SubtitleSearchRequest, languages: &str) {
        let mut request = request_for(request.clone(), &self.query, languages);
        let stream = self.stream.clone();
        let hub = hub.clone();
        self.searched = true;
        self.free.clear();
        self.results.clear();
        self.message.clear();
        self.start(ui, async move {
            if request.hash.is_none() && request.imdb.is_some() {
                request.hash = lookup::file_match(&stream).await;
            }
            let reply = hub.search_subtitles(&request).await?;
            if !reply.available {
                return lookup::fallback(&request).await.map(Reply::Free);
            }
            Ok(Reply::Results(reply.results))
        });
    }

    /// Searches for the current title as soon as it opens. One click on a
    /// result downloads it and turns it on.
    pub fn panel(&mut self, ui: &mut Ui, hub: &Hub, request: &SubtitleSearchRequest) {
        let preferred = if request.languages.is_empty() { "en".to_owned() } else { request.languages.join(",") };
        let mut language = self.language.clone().unwrap_or_else(|| preferred.clone());
        let before = language.clone();
        let names = |codes: &str| match codes {
            "" => "All languages".to_owned(),
            codes => codes.split(',').map(languages::name).collect::<Vec<_>>().join(", "),
        };
        let mut submit = !self.searched;
        ui.spacing_mut().item_spacing.y = 6.;
        egui::ComboBox::from_id_salt("subtitle-language")
            .width(ui.available_width())
            .selected_text(names(&language))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut language, preferred.clone(), names(&preferred));
                for (code, name) in languages::all().filter(|(code, _)| *code != preferred) {
                    ui.selectable_value(&mut language, code.into(), name);
                }
                ui.selectable_value(&mut language, String::new(), "All languages");
            });
        submit |= language != before;
        let field = ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .hint_text("Wrong title? Type its name")
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::symmetric(10, 8))
                .char_limit(160),
        );
        submit |= field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        self.language = Some(language.clone());
        if submit && !self.loading {
            self.search(ui, hub, request, &language);
        }
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        if self.pending.is_some() || self.loading {
            ui.spinner();
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.;
        let mut picked = None;
        for (i, track) in self.free.iter().enumerate() {
            if ui.push_id(i, |ui| row(ui, &track.label, Mark::Act(&track.language))).inner {
                let title = format!("{} · {}", track.language, track.label);
                picked = Some((track.url.clone(), title));
            }
        }
        if let Some((url, title)) = picked {
            self.start(ui, async move { Ok(Reply::Download(url, title)) });
            return;
        }
        let mut picked = None;
        for result in &self.results {
            let (title, note) = description(result);
            if ui.push_id(result.file_id, |ui| row(ui, &title, Mark::Act(&note))).inner {
                picked = Some((result.file_id, format!("{} · {title}", languages::name(&result.language))));
            }
        }
        if let Some((file_id, title)) = picked {
            let hub = hub.clone();
            self.message.clear();
            self.start(ui, async move {
                let reply = hub.download_subtitle(&SubtitleDownloadRequest { file_id }).await?;
                Ok(Reply::Download(reply.url, title))
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn override_keeps_episode_and_clears_imdb() {
        let request = SubtitleSearchRequest {
            imdb: Some("tt0123".into()),
            season: Some(2),
            episode: Some(3),
            query: None,
            languages: vec![],
            hash: None,
        };
        let edited = request_for(request.clone(), "  New title ", " en, , pt-BR ");
        assert_eq!(edited.imdb, None);
        assert_eq!(edited.episode, Some(3));
        assert_eq!(edited.query.as_deref(), Some("New title"));
        assert_eq!(edited.languages, ["en", "pt-BR"]);
        assert_eq!(request_for(request.clone(), " ", ""), request);
    }
    #[test]
    fn exact_matches_sort_before_popularity() {
        let row = |downloads, hash_match| SubtitleResult {
            downloads,
            hash_match,
            file_id: 1,
            language: "en".into(),
            release: "test".into(),
            file_name: None,
            hearing_impaired: false,
            machine_translated: false,
        };
        let (tx, rx) = oneshot::channel();
        let mut s = Search { pending: Some(rx), ..Search::default() };
        assert!(tx.send(Ok(Reply::Results(vec![row(100, false), row(2, true), row(8, true)]))).is_ok());
        assert!(s.poll().is_none());
        assert_eq!(s.results.iter().map(|r| r.downloads).collect::<Vec<_>>(), [8, 2, 100]);
    }
}
