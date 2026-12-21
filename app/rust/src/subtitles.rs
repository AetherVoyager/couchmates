//! Each open player owns its search, so a late download can never attach
//! itself to the next episode. Hub credentials stay in the Hub client.
mod lookup;
use crate::hub::Hub;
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
}

fn request_for(mut request: SubtitleSearchRequest, query: &str, languages: &str) -> SubtitleSearchRequest {
    if !query.trim().is_empty() {
        request.query = Some(query.trim().to_owned());
        request.imdb = None;
    }
    request.languages = languages.split(',').map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned).collect();
    request
}

fn description(row: &SubtitleResult) -> String {
    let title = if row.release.is_empty() { row.file_name.as_deref().unwrap_or("Subtitle") } else { &row.release };
    let mut label = format!("{}   {title}", row.language.to_uppercase());
    if row.hash_match {
        label.push_str("  ·  File match");
    }
    if row.hearing_impaired {
        label.push_str("  ·  SDH");
    }
    if row.machine_translated {
        label.push_str("  ·  Auto-translated");
    }
    label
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
                self.message =
                    if tracks.is_empty() { "No matches. Try another language." } else { "Free OpenSubtitles add-on" }
                        .into();
                self.free = tracks;
            }
            Ok(Reply::Results(mut results)) => {
                results.sort_by_key(|s| (!s.hash_match, std::cmp::Reverse(s.downloads)));
                self.message = if results.is_empty() {
                    "No matches. Try another title or language.".into()
                } else {
                    String::new()
                };
                self.results = results;
            }
            Err(e) => self.message = e,
        }
        None
    }

    pub fn panel(&mut self, ui: &mut Ui, hub: &Hub, request: &SubtitleSearchRequest) {
        ui.label("Drop an .srt or .ass file onto the video.");
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        ui.strong("Find subtitles");
        let language = self.language.get_or_insert_with(|| request.languages.join(", "));
        let default = request.query.as_deref().unwrap_or("Current title");
        let field = ui.add(egui::TextEdit::singleline(&mut self.query).hint_text(default).char_limit(160));
        ui.label("Language codes (blank for all)");
        let lang = ui.add(egui::TextEdit::singleline(language).hint_text("en, pt-BR").char_limit(50));
        let submit = (field.lost_focus() || lang.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if self.pending.is_some() || self.loading {
            ui.spinner();
            return;
        }
        if ui.button("Search").clicked() || submit {
            let mut request = request_for(request.clone(), &self.query, language);
            let stream = self.stream.clone();
            self.free.clear();
            let hub = hub.clone();
            self.message.clear();
            self.results.clear();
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
            return;
        }
        if (!self.results.is_empty() || !self.free.is_empty()) && ui.button("Close results").clicked() {
            self.free.clear();
            self.results.clear();
        }
        for row in &self.free {
            if ui.add(egui::Button::new(&row.label).wrap()).clicked() {
                let url = row.url.clone();
                let label = row.label.clone();
                self.start(ui, async move { Ok(Reply::Download(url, label)) });
                return;
            }
        }
        for row in &self.results {
            let title = description(row);
            if ui.add(egui::Button::new(&title).wrap()).clicked() {
                let file_id = row.file_id;
                let hub = hub.clone();
                self.message.clear();
                self.start(ui, async move {
                    let reply = hub.download_subtitle(&SubtitleDownloadRequest { file_id }).await?;
                    Ok(Reply::Download(reply.url, title))
                });
                break;
            }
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
