//! Who is in a title and who made it. The Hub and the public metadata service
//! fill gaps in the catalog's credits; a newer title cancels the older request.
use super::*;
use crate::{hub::Hub, work::Job};
use couchmates_core::api::{CastMember, Credits, Extra};

#[derive(Default, Clone)]
pub(super) struct Metadata {
    tmdb: Option<u64>,
    imdb: Option<String>,
    directors: Vec<String>,
    writers: Vec<String>,
    released: Option<String>,
    countries: Vec<String>,
    videos: Vec<Extra>,
}

fn imdb(id: &str) -> bool {
    id.strip_prefix("tt").is_some_and(|d| (5..=12).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()))
}
/// The page of a trailer.
pub fn youtube(id: &str) -> Option<String> {
    (id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
        .then(|| format!("https://www.youtube.com/watch?v={id}"))
}
impl Item {
    /// The IMDb id, when the catalog gives one.
    pub fn imdb(&self) -> Option<&str> {
        self.credits.imdb.as_deref().or_else(|| imdb(&self.id).then_some(&self.id))
    }
}
impl Metadata {
    pub(super) fn update(&mut self, m: &Value) {
        self.tmdb = number(&m["moviedb_id"]).filter(|n| *n > 0).or(self.tmdb);
        if let Some(id) = field(m, "imdb_id").filter(|s| imdb(s)) {
            self.imdb = Some(id.into());
        }
        for (key, category, target) in
            [("director", "Directors", &mut self.directors), ("writer", "Writers", &mut self.writers)]
        {
            let mut names = values(m, key, category);
            if names.is_empty()
                && let Some(name) = field(m, key)
            {
                names.push(name.to_owned());
            }
            if !names.is_empty() {
                *target = names;
            }
        }
        if let Some(date) = field(m, "released") {
            self.released = Some(date.split('T').next().unwrap_or_default().into());
        }
        if let Some(country) = field(m, "country") {
            self.countries = vec![country.into()];
        }
        for trailer in list(&m["trailers"]).iter().chain(list(&m["trailerStreams"])) {
            if let Some(id) = field(trailer, "source").or_else(|| field(trailer, "ytId"))
                && youtube(id).is_some()
                && !self.videos.iter().any(|v| v.youtube == id)
            {
                self.videos.push(Extra {
                    youtube: id.into(),
                    name: field(trailer, "title").unwrap_or_default().into(),
                    kind: field(trailer, "type").unwrap_or("Trailer").into(),
                });
            }
        }
    }
    fn fallback(&self, names: &[String]) -> Credits {
        Credits {
            available: false,
            cast: names.iter().map(|n| CastMember { name: n.clone(), character: None, photo: None }).collect(),
            directors: self.directors.clone(),
            writers: self.writers.clone(),
            countries: self.countries.clone(),
            released: self.released.clone(),
            videos: self.videos.clone(),
            studios: vec![],
            tagline: None,
            certification: None,
        }
    }
}

fn fill(mut credits: Credits, other: Credits) -> Credits {
    if credits.cast.is_empty() {
        credits.cast = other.cast;
    }
    if credits.directors.is_empty() {
        credits.directors = other.directors;
    }
    if credits.writers.is_empty() {
        credits.writers = other.writers;
    }
    if credits.countries.is_empty() {
        credits.countries = other.countries;
    }
    if credits.released.is_none() {
        credits.released = other.released;
    }
    if credits.videos.is_empty() {
        credits.videos = other.videos;
    }
    credits
}
async fn load(item: Item, hub: Hub) -> Credits {
    let meta = &item.credits;
    let id = meta.imdb.as_deref().or_else(|| imdb(&item.id).then_some(item.id.as_str()));
    let local = meta.fallback(&item.cast);
    if meta.tmdb.is_none() && id.is_none() {
        return local;
    }
    let mut result = match hub.credits(&item.kind, meta.tmdb, id).await {
        Ok(c) if c.available => fill(c, local),
        _ => local,
    };
    if let Some(id) = id
        && (result.cast.is_empty() || result.videos.is_empty() || result.directors.is_empty())
        && matches!(item.kind.as_str(), "movie" | "series")
    {
        let url = format!("{}/meta/{}/{id}.json", discovery::CINEMETA, item.kind);
        if let Ok(body) = get(item.providers.client.clone(), url, true).await {
            let mut cine = Metadata::default();
            cine.update(&body["meta"]);
            result = fill(result, cine.fallback(&values(&body["meta"], "cast", "Cast")));
        }
    }
    result
}

/// The people behind the open title and its trailers. The catalog's own names
/// show at once, while the Hub's are on their way.
#[derive(Default)]
pub struct CreditPanel {
    key: Option<(String, String)>,
    pending: Job<Credits>,
    current: Option<Credits>,
}

impl CreditPanel {
    pub fn of(&mut self, ctx: &eframe::egui::Context, item: &Item, hub: &Hub) -> &Credits {
        if !self.key.as_ref().is_some_and(|(kind, id)| kind == &item.kind && id == &item.id) {
            self.key = Some((item.kind.clone(), item.id.clone()));
            self.current = None;
            self.pending = Job::new(ctx, load(item.clone(), hub.clone()));
        }
        if let Some(credits) = self.pending.take() {
            self.current = Some(credits);
        }
        let current = self.current.get_or_insert_with(|| item.credits.fallback(&item.cast));
        // Only well-formed ids become links.
        current.videos.retain(|v| youtube(&v.youtube).is_some());
        current
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn trusted_trailer_ids_only() {
        assert_eq!(youtube("FVI84Dfx2-I").unwrap(), "https://www.youtube.com/watch?v=FVI84Dfx2-I");
        for id in ["abc", "../?x=12345", "https://bad", "vKQi3bBA1y&"] {
            assert!(youtube(id).is_none());
        }
        assert!(imdb("tt0133093"));
        assert!(!imdb("tt0133093/other"));
    }
    #[test]
    fn credits_preserve_hub_roles_and_fill_individual_gaps() {
        let mut catalog = Metadata::default();
        catalog.update(&json!({"moviedb_id":"603","released":"1999-03-30T10:00:00Z","director":["Example"],"links":[{"category":"Writers","name":"Writer"}],"trailers":[{"source":"FVI84Dfx2-I"}],"trailerStreams":[{"ytId":"FVI84Dfx2-I"}]}));
        assert_eq!(catalog.tmdb, Some(603));
        assert_eq!(catalog.released.as_deref(), Some("1999-03-30"));
        assert_eq!(catalog.videos.len(), 1);
        let mut hub: Credits = serde_json::from_str(include_str!("../../../../core/contract/credits.json")).unwrap();
        hub.writers.clear();
        let result = fill(hub, catalog.fallback(&["Catalog cast".into()]));
        assert_eq!(result.cast[0].character.as_deref(), Some("Neo"));
        assert_eq!(result.writers, ["Writer"]);
        assert_eq!(result.videos[0].youtube, "vKQi3bBA1y8");
    }
}
