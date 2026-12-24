//! What an opened title really is: whether the library has a file for it, its
//! episodes, and the ones the library lacks. As the Flutter app's TitleSearch.
//!
//! The library's server answers for titles it doesn't have too, so its
//! details alone don't mean a title is there. Only a stream does.
use super::*;
use couchmates_core::api::MediaRequest;
use futures_util::StreamExt;

/// An opened title.
pub struct Lookup {
    /// With `in_library` set only when the library itself has it.
    pub item: Item,
    /// For a title that isn't in the library: the add-on that can play it.
    pub addon: Option<String>,
    /// What the page lists: the library's episodes, or every known episode of
    /// a show that isn't there. A movie has one.
    pub videos: Vec<Video>,
    /// Episodes of a show in the library that are out but not there yet.
    pub missing: Vec<Video>,
}

/// The same movie or show by kind, name and year, for libraries without IMDb
/// ids. None when the name or the year is unknown, which would match remakes.
fn same_title(a: &Item, b: &Item) -> bool {
    let name =
        |i: &Item| i.name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    a.kind == b.kind && a.year.is_some() && a.year == b.year && !name(a).is_empty() && name(a) == name(b)
}

/// What a source answers when asked for a video.
#[derive(Clone, Copy, PartialEq)]
enum Files {
    None,
    /// Only messages such as "Limit reached" or a donation link. The library
    /// sends those for titles it doesn't have too.
    Notice,
    Playable,
}

/// An episode that has come out, so it can be asked for: numbered, not a
/// special, and released. One without a date counts as out.
pub fn requestable(video: &Video) -> bool {
    let numbered = video.season.is_some_and(|s| s > 0) && video.episode.is_some();
    numbered
        && video
            .released
            .as_deref()
            .and_then(crate::requests::release_date)
            .is_none_or(|at| at.timestamp() <= std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_secs() as i64)
}

/// The episodes in `full` that are out and that `own` doesn't have.
fn missing(own: &[Video], full: &[Video]) -> Vec<Video> {
    let mut have: HashSet<_> = own.iter().map(|v| (v.season, v.episode)).collect();
    full.iter().filter(|v| requestable(v) && have.insert((v.season, v.episode))).cloned().collect()
}

/// A requested title to look for in the library.
pub struct Wanted {
    pub request: MediaRequest,
    /// The season and episode numbers asked for, or None for a movie or a
    /// whole show.
    pub episodes: Option<Vec<(u64, u64)>>,
}

/// A requested title the library now plays.
pub struct Arrived {
    /// The id it was requested by, which the library's may differ from.
    pub asked: String,
    pub item: Item,
    pub videos: Vec<Video>,
    /// The requested episodes the library has a file for, in order.
    pub episodes: Vec<Video>,
}

/// Which requested titles the library really has a file for, in the order
/// asked. One whose lookup fails is left out.
pub async fn arrived(config: AppConfig, wanted: Vec<Wanted>) -> Result<Vec<Arrived>, String> {
    let providers = Providers::configured(&config)?;
    if wanted.is_empty() || config.addon.is_none() {
        return Ok(Vec::new());
    }
    let providers = (*providers).clone().load().await.0;
    let checks = wanted.into_iter().map(|wanted| {
        let item = Item::requested(&config, &wanted.request).map(|item| Item { providers: providers.clone(), ..item });
        async move { item.ok()?.arrival(wanted).await }
    });
    Ok(futures_util::stream::iter(checks).buffered(6).filter_map(std::future::ready).collect().await)
}

impl Item {
    async fn arrival(self, wanted: Wanted) -> Option<Arrived> {
        let library = self.providers.sources.iter().find(|s| Self::is_library(s))?;
        let (mut item, videos) = self.own(library).await.ok()??;
        item.in_library = true;
        let mut episodes = Vec::new();
        if let Some(numbers) = wanted.episodes {
            for video in &videos {
                if let (Some(s), Some(e)) = (video.season, video.episode)
                    && numbers.contains(&(s, e))
                    && item.has_file(video).await
                {
                    episodes.push(video.clone());
                }
            }
            if episodes.is_empty() {
                return None;
            }
        }
        Some(Arrived { asked: wanted.request.title_id, item, videos, episodes })
    }

    /// The title a request is for, to open it. Its details aren't loaded.
    pub fn requested(config: &AppConfig, request: &MediaRequest) -> Result<Self, String> {
        let mut item =
            SavedItem { id: request.title_id.clone(), kind: request.kind.clone(), name: request.name.clone() }
                .restore(&Providers::configured(config)?)?;
        item.year = request.year.clone();
        item.subtitle = request.year.clone().unwrap_or_default();
        item.poster = request.poster.clone().filter(|url| http_url(url));
        Ok(item)
    }

    fn is_library(source: &Source) -> bool {
        source.extra_name.is_none()
    }

    async fn meta(&self, source: &Source) -> Result<Option<(Self, Vec<Video>)>, String> {
        if !source.supports("meta", &self.kind, &self.id) {
            return Ok(None);
        }
        let mut body =
            get(self.providers.client.clone(), source.endpoint("meta", &self.kind, &self.id, None), true).await?;
        let meta = body["meta"].take();
        if field(&meta, "id").is_none() {
            return Ok(None);
        }
        let mut item = self.clone();
        item.update(&meta);
        let videos = if item.kind == "series" { item.episodes(&meta) } else { vec![item.movie()] };
        Ok(Some((item, videos)))
    }

    /// The same title in `source`'s search results.
    async fn matching(&self, source: &Source) -> Option<Self> {
        for c in list(&source.manifest["catalogs"]) {
            let (Some(kind), Some(id)) = (field(c, "type"), field(c, "id")) else { continue };
            if kind != self.kind || !accepts(c, true) {
                continue;
            }
            let url = source.endpoint("catalog", kind, id, Some(&self.name));
            let Ok(page) = get(self.providers.client.clone(), url, true).await else { continue };
            let hit = list(&page["metas"])
                .iter()
                .filter_map(|m| Item::parse(&self.providers, kind, m))
                .find(|found| found.id == self.id || same_title(self, found));
            if hit.is_some() {
                return hit;
            }
        }
        None
    }

    /// Whether the library has a file for `video`, an episode of a title it is
    /// known to have. A notice counts, and so does an answer that fails, so
    /// Play can explain what is wrong.
    pub(crate) async fn has_file(&self, video: &Video) -> bool {
        match self.providers.sources.iter().find(|s| Self::is_library(s)) {
            Some(library) => self.files(library, video).await != Ok(Files::None),
            None => false,
        }
    }

    async fn files(&self, source: &Source, video: &Video) -> Result<Files, String> {
        if !source.supports("stream", &video.kind, &video.id) {
            return Ok(Files::None);
        }
        let url = source.endpoint("stream", &video.kind, &video.id, None);
        let body = get(self.providers.client.clone(), url, true).await?;
        let streams = list(&body["streams"]);
        // Torrents and web links, which the player can't open, don't count.
        Ok(if streams.iter().any(|s| parse_stream(s, source.extra_name.as_deref()).is_some()) {
            Files::Playable
        } else if streams.is_empty() {
            Files::None
        } else {
            Files::Notice
        })
    }

    /// The library's details of this title, when it has it. A notice or a
    /// failure instead of a file doesn't tell, so then its search decides.
    async fn own(&self, library: &Source) -> Result<Option<(Self, Vec<Video>)>, String> {
        let mut failure = None;
        if let Some((item, videos)) = self.meta(library).await?
            && let Some(first) = videos.first()
        {
            match item.files(library, first).await {
                Ok(Files::Playable) => return Ok(Some((item, videos))),
                Ok(_) => {}
                Err(e) => failure = Some(e),
            }
        }
        let Some(hit) = self.matching(library).await else { return failure.map_or(Ok(None), Err) };
        Ok(hit.meta(library).await?.filter(|(_, videos)| !videos.is_empty()))
    }

    /// Whether the library has this title, as `look_up` would find but with
    /// fewer questions. None when that can't be told.
    pub async fn owned(mut self) -> Option<bool> {
        if !self.providers.ready {
            self.providers = (*self.providers).clone().load().await.0;
        }
        let providers = self.providers.clone();
        let library = providers.sources.iter().find(|s| Self::is_library(s))?;
        if self.matching(library).await.is_some() {
            return Some(true);
        }
        // Its search can miss a title it lists under another name.
        let first = if self.kind == "series" {
            match self.meta(library).await.ok()? {
                Some((_, videos)) => videos.into_iter().next(),
                None => None,
            }
        } else {
            Some(self.movie())
        };
        let Some(first) = first else { return Some(false) };
        Some(self.files(library, &first).await.ok()? == Files::Playable)
    }

    /// Fuller details from the catalogs other than the library, by id and
    /// then by name and year.
    async fn elsewhere(&self, others: &[&Source], by_name: bool) -> Option<(Self, Vec<Video>)> {
        let enough = |found: &(Self, Vec<Video>)| self.kind != "series" || !by_name || !found.1.is_empty();
        for source in others {
            if let Ok(Some(found)) = self.meta(source).await
                && enough(&found)
            {
                return Some(found);
            }
        }
        if by_name {
            for source in others {
                if let Some(hit) = self.matching(source).await
                    && let Ok(Some(found)) = hit.meta(source).await
                    && enough(&found)
                {
                    return Some(found);
                }
            }
        }
        None
    }

    /// Opens a title: the library's details when it has a file, otherwise
    /// another catalog's, so it can be requested. Fails when the library can't
    /// be reached, so that isn't taken for a title it doesn't have.
    pub async fn look_up(&self) -> Result<Lookup, String> {
        let mut asked = self.clone();
        if !asked.providers.ready {
            asked.providers = (*asked.providers).clone().load().await.0;
        }
        if asked.providers.sources.iter().all(|s| s.base != discovery::CINEMETA) {
            // Kept once it has arrived, so opening a title doesn't wait for it again.
            static CINEMETA: tokio::sync::OnceCell<Value> = tokio::sync::OnceCell::const_new();
            let url = format!("{}/manifest.json", discovery::CINEMETA);
            let client = asked.providers.client.clone();
            if let Ok(manifest) = CINEMETA.get_or_try_init(|| get(client, url, false)).await {
                let providers = Arc::make_mut(&mut asked.providers);
                providers.add_discovery();
                providers.sources.last_mut().unwrap().manifest = manifest.clone();
            }
        }
        asked.resolve().await
    }

    async fn resolve(self) -> Result<Lookup, String> {
        let asked = self;
        let providers = asked.providers.clone();
        let others: Vec<_> = providers.sources.iter().filter(|s| !Self::is_library(s)).collect();
        if let Some(library) = providers.sources.iter().find(|s| Self::is_library(s))
            && let Some((mut item, videos)) = asked.own(library).await?
        {
            item.in_library = true;
            let full = if item.kind == "series" { item.elsewhere(&others, true).await } else { None };
            let missing = full.map(|(_, full)| missing(&videos, &full)).unwrap_or_default();
            return Ok(Lookup { item, addon: None, videos, missing });
        }
        let (mut item, videos) = asked.elsewhere(&others, false).await.unwrap_or_else(|| {
            let videos = if asked.kind == "series" { Vec::new() } else { vec![asked.movie()] };
            (asked.clone(), videos)
        });
        item.in_library = false;
        let mut addon = None;
        if let Some(first) = videos.first() {
            let mut checks = JoinSet::new();
            for source in providers.sources.iter().filter(|s| !Self::is_library(s)) {
                let (item, source, first) = (item.clone(), source.clone(), first.clone());
                checks.spawn(async move {
                    let answer = item.files(&source, &first);
                    let answer = tokio::time::timeout(Duration::from_secs(8), answer).await;
                    source.extra_name.filter(|_| matches!(answer, Ok(Ok(Files::Playable))))
                });
            }
            while let Some(found) = checks.join_next().await {
                if let Ok(Some(name)) = found {
                    addon = Some(name);
                    break;
                }
            }
        }
        Ok(Lookup { item, addon, videos, missing: Vec::new() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Answers any number of requests by path; anything else is not found.
    async fn serve(pages: Vec<(&'static str, Value)>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(socket.read_u8().await.unwrap());
                }
                let head = String::from_utf8(head).unwrap();
                let path = head.split(' ').nth(1).unwrap();
                let (code, body) = match pages.iter().find(|(p, _)| *p == path) {
                    Some((_, body)) if body.is_null() => ("500 Down", String::new()),
                    Some((_, body)) => ("200 OK", body.to_string()),
                    None => ("404 Not Found", String::new()),
                };
                let reply =
                    format!("HTTP/1.1 {code}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len());
                let _ = socket.write_all(reply.as_bytes()).await;
            }
        });
        base
    }

    fn item(library: &str, other: &str, kind: &str, id: &str) -> Item {
        let config = serde_json::from_str(include_str!("../../../../core/contract/config_response.json")).unwrap();
        let mut providers = (*Providers::configured(&config).unwrap()).clone();
        let catalogs = json!([{"type":kind,"id":"all","extra":[{"name":"search"}]}]);
        providers.ready = true;
        providers.sources = vec![
            Source { base: library.into(), extra_name: None, manifest: json!({"catalogs":catalogs}) },
            Source {
                base: other.into(),
                extra_name: Some("Other".into()),
                manifest: json!({"catalogs":catalogs,"resources":["meta","stream"],"types":[kind]}),
            },
        ];
        Item::parse(&Arc::new(providers), kind, &json!({"id":id,"name":"Example","releaseInfo":"2020"})).unwrap()
    }

    #[tokio::test]
    async fn library_details_without_a_file_are_not_the_library() {
        let meta = json!({"meta":{"id":"tt1","name":"Example","releaseInfo":"2020","description":"D"}});
        let other = serve(vec![("/meta/movie/tt1.json", meta.clone())]).await;
        let empty =
            serve(vec![("/meta/movie/tt1.json", meta.clone()), ("/stream/movie/tt1.json", json!({"streams":[]}))])
                .await;
        let found = item(&empty, &other, "movie", "tt1").resolve().await.unwrap();
        assert!(!found.item.in_library);
        assert_eq!((found.item.description.as_str(), found.videos.len()), ("D", 1));

        // A notice comes for titles the library doesn't have too, so it only
        // counts when the library lists the title.
        let notice = ("/stream/movie/tt1.json", json!({"streams":[{"name":"Limit reached"}]}));
        let limited = serve(vec![("/meta/movie/tt1.json", meta.clone()), notice.clone()]).await;
        assert!(!item(&limited, &other, "movie", "tt1").resolve().await.unwrap().item.in_library);
        assert_eq!(item(&limited, &other, "movie", "tt1").owned().await, Some(false));
        let listed = ("/catalog/movie/all/search=Example.json", json!({"metas":[{"id":"tt1","name":"Other"}]}));
        let full = serve(vec![("/meta/movie/tt1.json", meta.clone()), notice, listed]).await;
        assert!(item(&full, &other, "movie", "tt1").resolve().await.unwrap().item.in_library);

        assert_eq!(item(&full, &other, "movie", "tt1").owned().await, Some(true));

        // An add-on with a stream can play it, but it isn't in the library.
        // Torrents and web links can't be played.
        for (stream, addon) in [
            (json!({"url":"https://example.org/v"}), Some("Other")),
            (json!({"infoHash":"abc"}), None),
            (json!({"externalUrl":"https://example.org"}), None),
        ] {
            let pages =
                vec![("/meta/movie/tt1.json", meta.clone()), ("/stream/movie/tt1.json", json!({"streams":[stream]}))];
            let found = item(&empty, &serve(pages).await, "movie", "tt1").resolve().await.unwrap();
            assert!(!found.item.in_library);
            assert_eq!(found.addon.as_deref(), addon);
        }
    }

    #[tokio::test]
    async fn library_without_imdb_ids_matches_by_name_and_lists_missing_episodes() {
        let library = serve(vec![
            (
                "/catalog/series/all/search=Example.json",
                json!({"metas":[
                    {"id":"old","name":"Example","releaseInfo":"1999"},
                    {"id":"local","name":"example!","releaseInfo":"2020-2024"}
                ]}),
            ),
            (
                "/meta/series/local.json",
                json!({"meta":{"id":"local","name":"Example","videos":[
                    {"id":"local:1:1","season":1,"episode":1}
                ]}}),
            ),
        ])
        .await;
        let other = serve(vec![
            ("/catalog/series/all/search=Example.json", json!({"metas":[{"id":"tt9","name":"Example","year":2020}]})),
            (
                "/meta/series/tt9.json",
                json!({"meta":{"id":"tt9","name":"Example","videos":[
                    {"id":"a","season":0,"episode":1},
                    {"id":"b","season":1,"episode":1},
                    {"id":"c","season":1,"episode":2,"name":"Two","released":"2020-01-02"},
                    {"id":"d","season":1,"episode":3,"released":"2999-01-02"}
                ]}}),
            ),
        ])
        .await;
        let found = item(&library, &other, "series", "tt0").resolve().await.unwrap();
        assert!(found.item.in_library);
        assert_eq!((found.item.id.as_str(), found.videos.len()), ("local", 1));
        assert_eq!(found.missing.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["Two"]);
    }

    #[tokio::test]
    async fn unreachable_library_is_an_error() {
        let library = serve(vec![("/meta/movie/tt1.json", Value::Null)]).await;
        assert!(item(&library, &library, "movie", "tt1").resolve().await.is_err());
    }
}
