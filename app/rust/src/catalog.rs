//! Stremio catalog and stream discovery. No Hub token is sent to any provider.
mod discovery;
pub(crate) use discovery::announced;
mod credits;
mod facts;
mod lookup;
use couchmates_core::api::AppConfig;
pub use credits::{CreditPanel, youtube};
pub use facts::Facts;
pub use lookup::{Arrived, Lookup, Wanted, arrived, requestable};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashSet, sync::Arc, time::Duration};
use tokio::task::JoinSet;
use url::Url;

#[derive(Clone)]
pub struct Row {
    /// The kind and the name, because servers give their film and show
    /// catalogs the same names.
    pub title: String,
    pub name: String,
    /// What it lists: Movies, Shows or another kind of title.
    pub group: String,
    /// The add-on it comes from, or None for the library's own.
    pub addon: Option<String>,
    /// The library's newest titles.
    pub newest: bool,
    pub items: Vec<Item>,
    pub genres: Vec<String>,
    pub genre: Option<String>,
    pub has_more: bool,
    catalog: Option<Catalog>,
}

#[derive(Clone)]
struct Catalog {
    providers: Arc<Providers>,
    endpoint: String,
    kind: String,
    skip: usize,
    pageable: bool,
    primary: bool,
}

#[derive(Clone)]
pub struct Item {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub description: String,
    pub subtitle: String,
    pub cast: Vec<String>,
    pub year: Option<String>,
    /// The years as the catalog writes them, such as "2021–".
    pub release: Option<String>,
    pub runtime: Option<String>,
    pub rating: Option<f64>,
    pub genres: Vec<String>,
    /// The title's lettering as a transparent picture.
    pub logo: Option<String>,
    pub in_library: bool,
    credits: Box<credits::Metadata>,
    pub poster: Option<String>,
    pub background: Option<String>,
    providers: Arc<Providers>,
}

#[derive(Clone)]
pub struct Video {
    pub id: String,
    pub kind: String,
    /// The number and name together, such as "S01 E02   Pilot".
    pub title: String,
    /// The title without its season and episode number.
    pub name: String,
    pub thumbnail: Option<String>,
    pub season: Option<u64>,
    pub episode: Option<u64>,
    pub released: Option<String>,
    pub overview: String,
    providers: Arc<Providers>,
}

#[derive(Clone)]
pub struct Stream {
    pub title: String,
    /// The version's short name, such as "1080p".
    pub label: String,
    pub facts: Facts,
    pub url: String,
    pub(crate) headers: StreamHeaders,
}

// mpv may reuse these for redirected media, segments and external tracks.
// Only accept public playback hints, never authorization or cookies.
#[derive(Clone, Default)]
pub(crate) struct StreamHeaders {
    pub agent: Option<String>,
    pub referer: Option<String>,
    pub origin: Option<String>,
}
impl StreamHeaders {
    fn parse(input: &Value) -> Option<Self> {
        let mut out = Self::default();
        if input.is_null() {
            return Some(out);
        }
        for (key, value) in input.as_object()? {
            let value = value.as_str()?;
            if value.is_empty() || value.len() > 1024 || !value.bytes().all(|b| (32..=126).contains(&b)) {
                return None;
            }
            let slot = match key.to_ascii_lowercase().as_str() {
                "user-agent" => &mut out.agent,
                "referer" | "referrer" | "origin" if http_url(value) => {
                    let url = Url::parse(value).ok()?;
                    if url.query().is_some() || url.fragment().is_some() {
                        return None;
                    }
                    if key.eq_ignore_ascii_case("origin") {
                        if value != url.origin().ascii_serialization() {
                            return None;
                        }
                        &mut out.origin
                    } else {
                        &mut out.referer
                    }
                }
                _ => return None,
            };
            if slot.replace(value.to_owned()).is_some() {
                return None;
            }
        }
        Some(out)
    }
}

#[derive(Clone)]
pub(crate) struct Providers {
    ready: bool,
    client: Client,
    sources: Vec<Source>,
}

#[derive(Clone)]
struct Source {
    base: String,
    // Only Telegram-Stremio requires file markers to distinguish streams from notices.
    extra_name: Option<String>,
    manifest: Value,
}

fn field<'a>(obj: &'a Value, key: &str) -> Option<&'a str> {
    obj.get(key)?.as_str().filter(|s| !s.trim().is_empty())
}

fn list(obj: &Value) -> &[Value] {
    obj.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}

pub(crate) fn http_url(value: &str) -> bool {
    !value.contains(char::is_control)
        && Url::parse(value).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https") && u.has_host() && u.username().is_empty() && u.password().is_none()
        })
}

impl Source {
    fn supports(&self, resource: &str, kind: &str, id: &str) -> bool {
        if self.extra_name.is_none() {
            return true;
        }
        let m = &self.manifest;
        list(&m["resources"]).iter().any(|r| {
            if r.as_str().or_else(|| field(r, "name")) != Some(resource) {
                return false;
            }
            let types = r["types"].as_array().or_else(|| m["types"].as_array().filter(|t| !t.is_empty()));
            let prefixes = r["idPrefixes"].as_array().or_else(|| m["idPrefixes"].as_array());
            types.is_none_or(|t| t.iter().any(|x| x == kind))
                && prefixes.is_none_or(|p| p.iter().filter_map(Value::as_str).any(|s| id.starts_with(s)))
        })
    }

    fn endpoint(&self, resource: &str, kind: &str, id: &str, query: Option<&str>) -> String {
        let mut url = format!("{}/{}/{}/{}", self.base, resource, segment(kind), segment(id));
        if let Some(q) = query {
            url.push_str("/search=");
            url.extend(url::form_urlencoded::byte_serialize(q.as_bytes()));
        }
        url.push_str(".json");
        url
    }
}

// Stremio episode IDs contain literal colons. Path separators and pre-encoded bytes
// from a provider must never be able to change the route.
fn segment(input: &str) -> String {
    url::form_urlencoded::byte_serialize(input.as_bytes()).collect::<String>().replace('+', "%20").replace("%3A", ":")
}

pub(crate) async fn get(client: Client, url: String, allow_missing: bool) -> Result<Value, String> {
    let mut response = client
        .get(url)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|_| "Could not reach the catalog server.")?;
    match response.status().as_u16() {
        200..=299 => {}
        404 if allow_missing => return Ok(Value::Null),
        401 | 403 => return Err("Catalog access denied. Ask your host to check your account.".into()),
        code => return Err(format!("The catalog server returned HTTP {code}.")),
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "Catalog download interrupted.")? {
        if bytes.len() + chunk.len() > 16 * 1024 * 1024 {
            return Err("Catalog response is too large.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice::<Value>(&bytes)
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| "Unreadable catalog response.".into())
}

// Dropping JoinSet cancels in-flight requests. Preserve manifest order even
// when an extra provider finishes before the primary.
async fn fetch_all(client: &Client, urls: Vec<String>, allow_missing: bool) -> Vec<Result<Value, String>> {
    let mut answers = vec![Err("Catalog request interrupted.".into()); urls.len()];
    let mut queue = urls.into_iter().enumerate();
    let mut tasks = JoinSet::new();
    loop {
        while tasks.len() < 6 {
            let Some((index, url)) = queue.next() else { break };
            let request = get(client.clone(), url, allow_missing);
            tasks.spawn(async move { (index, request.await) });
        }
        match tasks.join_next().await {
            None => break,
            Some(Ok((index, result))) => answers[index] = result,
            Some(Err(_)) => {}
        }
    }
    answers
}

fn accepts(catalog: &Value, search: bool) -> bool {
    let mut supports = false;
    if let Some(extras) = catalog["extra"].as_array() {
        for e in extras {
            if e["name"] == "search" {
                supports = true;
            }
            if e["isRequired"] == true && (!search || e["name"] != "search") {
                return false;
            }
        }
    } else {
        supports = list(&catalog["extraSupported"]).iter().any(|n| n == "search");
        if list(&catalog["extraRequired"]).iter().any(|n| !search || n != "search") {
            return false;
        }
    }
    !search || supports
}

pub async fn home(config: &AppConfig) -> Result<Vec<Row>, String> {
    browse(config, None).await
}

pub async fn search(config: &AppConfig, query: &str) -> Result<Vec<Row>, String> {
    if query.trim().is_empty() {
        return home(config).await;
    }
    browse(config, Some(query.trim())).await
}

impl Providers {
    pub(crate) fn configured(config: &AppConfig) -> Result<Arc<Self>, String> {
        let client = Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|_| "Could not initialize catalog networking.")?;
        let sources: Vec<_> = config
            .addon
            .iter()
            .map(|a| (&a.base_url, None))
            .chain(config.addons.iter().map(|a| (&a.base_url, Some(a.name.clone()))))
            .filter(|(base, _)| http_url(base))
            .map(|(base, extra_name)| Source {
                base: base.trim_end_matches('/').to_owned(),
                extra_name,
                manifest: Value::Null,
            })
            .collect();

        Ok(Arc::new(Self { ready: false, client, sources }))
    }

    async fn load(mut self) -> (Arc<Self>, Option<String>) {
        let manifests =
            fetch_all(&self.client, self.sources.iter().map(|s| format!("{}/manifest.json", s.base)).collect(), false)
                .await;
        let mut failure = None;
        for (source, result) in self.sources.iter_mut().zip(manifests) {
            match result {
                Ok(m) => source.manifest = m,
                Err(e) => {
                    failure.get_or_insert(e);
                }
            }
        }
        self.ready = true;
        (Arc::new(self), failure)
    }
}

async fn browse(config: &AppConfig, query: Option<&str>) -> Result<Vec<Row>, String> {
    let mut configured = Providers::configured(config)?;
    if query.is_some() {
        Arc::make_mut(&mut configured).add_discovery();
    }
    if configured.sources.is_empty() {
        return Err("No catalog connected. Ask your host to configure an add-on.".into());
    }
    let (providers, mut failure) = (*configured).clone().load().await;
    let mut titles = Vec::new();
    let mut names = HashSet::new();
    let mut urls = Vec::new();
    for source in &providers.sources {
        for c in list(&source.manifest["catalogs"]) {
            let (Some(kind), Some(id)) = (field(c, "type"), field(c, "id")) else { continue };
            if matches!(kind, "." | "..") || matches!(id, "." | "..") || !accepts(c, query.is_some()) {
                continue;
            }
            let label = match kind {
                "movie" => "Movies".to_owned(),
                "series" => "Shows".to_owned(),
                other => {
                    let mut letters = other.chars();
                    letters.next().map_or_else(String::new, |c| c.to_uppercase().chain(letters).collect())
                }
            };
            let mut name = field(c, "name").unwrap_or(id).to_owned();
            let newest = source.extra_name.is_none() && name.trim().eq_ignore_ascii_case("recently added");
            if newest {
                name = "In library".into();
            }
            let mut title = format!("{label} · {name}");
            if !names.insert(title.clone())
                && let Some(n) = &source.extra_name
            {
                title.push_str(&format!(" ({n})"));
            }
            let endpoint = source.endpoint("catalog", kind, id, query);
            let mut row = Row {
                name,
                group: label.clone(),
                addon: source.extra_name.clone(),
                newest,
                ..Row::local(&title, vec![])
            };
            if query.is_none() {
                row.genres = list(&c["extra"])
                    .iter()
                    .filter(|e| e["name"] == "genre")
                    .flat_map(|e| list(&e["options"]))
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                let pageable = list(&c["extra"]).iter().any(|e| e["name"] == "skip")
                    || list(&c["extraSupported"]).iter().any(|x| x == "skip");
                row.catalog = Some(Catalog {
                    providers: providers.clone(),
                    endpoint: endpoint.clone(),
                    kind: kind.into(),
                    skip: 0,
                    pageable,
                    primary: source.extra_name.is_none(),
                });
            }
            if query.is_some() {
                let group = source.extra_name.as_deref().unwrap_or("In library");
                row.title = format!("{group}   ·   {label}");
            }
            titles.push((row, kind.to_owned(), source.extra_name.is_none()));
            urls.push(endpoint);
        }
    }
    if urls.is_empty() {
        return Err(failure.unwrap_or_else(|| {
            if query.is_some() {
                "No catalogs support search.".into()
            } else {
                "No browsable catalogs. Ask your host to check Hide Catalog.".into()
            }
        }));
    }
    let pages = fetch_all(&providers.client, urls, false).await;
    let mut seen = discovery::Matches::default();
    let mut rows: Vec<Row> = Vec::new();
    for ((mut row, kind, primary), result) in titles.into_iter().zip(pages) {
        let page = match result {
            Ok(p) => p,
            Err(e) => {
                failure.get_or_insert(e);
                continue;
            }
        };
        let entries = list(&page["metas"]);
        row.items = entries
            .iter()
            .filter_map(|m| Item::parse(&providers, &kind, m))
            .map(|mut item| {
                item.in_library = primary;
                item
            })
            .filter(|item| query.is_none() || seen.include(item))
            .collect();
        if let Some(c) = &mut row.catalog {
            c.skip = entries.len();
            row.has_more = c.pageable && !row.items.is_empty();
        }
        if !row.items.is_empty() {
            if query.is_some()
                && let Some(previous) = rows.iter_mut().find(|r| r.title == row.title)
            {
                previous.items.extend(row.items);
                continue;
            }
            rows.push(row);
        }
    }
    if rows.is_empty()
        && let Some(err) = failure
    {
        return Err(err);
    }
    Ok(rows)
}

impl Row {
    pub fn local(title: &str, items: Vec<Item>) -> Self {
        Self {
            title: title.into(),
            name: title.into(),
            group: String::new(),
            addon: None,
            newest: false,
            items,
            genres: Vec::new(),
            genre: None,
            has_more: false,
            catalog: None,
        }
    }

    pub async fn more(&self) -> Result<Self, String> {
        if !self.has_more {
            return Ok(self.clone());
        }
        self.page(self.genre.as_deref(), true).await
    }

    pub async fn filter(&self, genre: Option<&str>) -> Result<Self, String> {
        if genre.is_some_and(|g| !self.genres.iter().any(|n| n == g)) {
            return Err("Unknown genre.".into());
        }
        self.page(genre, false).await
    }

    async fn page(&self, genre: Option<&str>, append: bool) -> Result<Self, String> {
        let mut row = self.clone();
        let c = row.catalog.as_mut().ok_or("This list has no catalog.")?;
        let params = {
            let mut extras = url::form_urlencoded::Serializer::new(String::new());
            if let Some(genre) = genre {
                extras.append_pair("genre", genre);
            }
            if append {
                extras.append_pair("skip", &c.skip.to_string());
            } else {
                row.items.clear();
                c.skip = 0;
            }
            extras.finish()
        };
        let url = if params.is_empty() {
            c.endpoint.clone()
        } else {
            format!("{}/{}.json", c.endpoint.strip_suffix(".json").unwrap_or(&c.endpoint), params)
        };
        let page = get(c.providers.client.clone(), url, false).await?;
        let entries = list(&page["metas"]);
        c.skip += entries.len();
        let before = row.items.len();
        let mut seen: HashSet<_> = row.items.iter().map(|i| (i.kind.clone(), i.id.clone())).collect();
        row.items.extend(
            entries
                .iter()
                .filter_map(|m| Item::parse(&c.providers, &c.kind, m))
                .map(|mut item| {
                    item.in_library = c.primary;
                    item
                })
                .filter(|i| seen.insert((i.kind.clone(), i.id.clone()))),
        );
        row.genre = genre.map(str::to_owned);
        row.has_more = c.pageable && row.items.len() > before;
        Ok(row)
    }
}

// Persist identifiers and a display label only. Artwork and provider URLs
// may embed access tokens. Resolve them against the current login on demand.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct SavedItem {
    id: String,
    kind: String,
    name: String,
}
impl SavedItem {
    pub(crate) fn restore(self, providers: &Arc<Providers>) -> Result<Item, String> {
        if self.id.trim().is_empty() || matches!(self.kind.trim(), "" | "." | "..") {
            return Err("Invalid title identifier.".into());
        }
        Ok(Item {
            id: self.id,
            kind: self.kind,
            name: self.name,
            description: String::new(),
            subtitle: String::new(),
            cast: Vec::new(),
            year: None,
            release: None,
            runtime: None,
            rating: None,
            genres: Vec::new(),
            logo: None,
            in_library: false,
            credits: Default::default(),
            poster: None,
            background: None,
            providers: providers.clone(),
        })
    }
}

fn values(meta: &Value, key: &str, category: &str) -> Vec<String> {
    let mut result: Vec<String> = list(&meta[key]).iter().filter_map(Value::as_str).map(str::to_owned).collect();
    if result.is_empty() {
        result.extend(
            list(&meta["links"])
                .iter()
                .filter(|v| v["category"] == category)
                .filter_map(|v| field(v, "name"))
                .map(str::to_owned),
        );
    }
    result
}

impl Item {
    pub(crate) fn snapshot(&self) -> SavedItem {
        SavedItem { id: self.id.clone(), kind: self.kind.clone(), name: self.name.clone() }
    }
    pub async fn lookup(config: &AppConfig, kind: &str, id: &str, name: &str) -> Result<Self, String> {
        let mut item = SavedItem { id: id.into(), kind: kind.into(), name: name.into() }
            .restore(&Providers::configured(config)?)?;
        item.providers = (*item.providers).clone().load().await.0;
        Ok(item)
    }

    /// Another title of the same add-ons, whose manifests need no second download.
    pub fn sibling(&self, kind: &str, id: &str, name: &str) -> Option<Self> {
        let saved = SavedItem { id: id.into(), kind: kind.into(), name: name.into() };
        self.providers.ready.then(|| saved.restore(&self.providers).ok()).flatten()
    }

    /// The video with this id and the version of it that a watch party plays:
    /// the file of the same size, or the first one when there is none.
    pub async fn shared(self, id: &str, size: Option<u64>) -> Result<(Self, Video, Stream), String> {
        let wanted = Video { id: id.into(), ..self.movie() };
        let (details, streams) = tokio::join!(self.full_details(), wanted.streams());
        let (item, videos) = details?;
        let video = videos.into_iter().find(|v| v.id == id).ok_or("The shared episode is unavailable.")?;
        let mut streams = streams?;
        let same = streams.iter().position(|s| size.is_some() && s.facts.bytes == size).unwrap_or(0);
        Ok((item, video, streams.swap_remove(same)))
    }

    fn parse(providers: &Arc<Providers>, kind: &str, m: &Value) -> Option<Self> {
        let id = field(m, "id")?;
        let mut item = SavedItem {
            id: id.into(),
            kind: field(m, "type").unwrap_or(kind).into(),
            name: field(m, "name").unwrap_or(id).into(),
        }
        .restore(providers)
        .ok()?;
        item.update(m);
        Some(item)
    }

    fn update(&mut self, m: &Value) {
        for (key, target) in
            [("poster", &mut self.poster), ("background", &mut self.background), ("logo", &mut self.logo)]
        {
            if let Some(url) = field(m, key).filter(|s| http_url(s)) {
                *target = Some(url.to_owned());
            }
        }
        if let Some(name) = field(m, "name") {
            self.name = name.into();
        }
        if let Some(desc) = field(m, "description") {
            self.description = desc.into();
        }
        let scalar =
            |key: &str| field(m, key).map(str::to_owned).or_else(|| m[key].as_number().map(ToString::to_string));
        let genres = values(m, "genres", "Genres");
        let subtitle = [
            scalar("releaseInfo").or_else(|| scalar("year")),
            scalar("runtime"),
            scalar("imdbRating").map(|r| format!("IMDb {r}")),
            (!genres.is_empty()).then(|| genres.join(", ")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        if !subtitle.is_empty() {
            self.subtitle = subtitle;
        }
        self.release = scalar("releaseInfo").or_else(|| scalar("year")).or_else(|| self.release.take());
        self.runtime = scalar("runtime").or_else(|| self.runtime.take());
        self.rating = scalar("imdbRating").and_then(|r| r.parse().ok()).filter(|r| *r > 0.).or(self.rating);
        if !genres.is_empty() {
            self.genres = genres;
        }
        self.year = discovery::year(m).or_else(|| self.year.take());
        self.credits.update(m);
        let cast = values(m, "cast", "Cast");
        if !cast.is_empty() {
            self.cast = cast;
        }
    }

    fn episodes(&self, meta: &Value) -> Vec<Video> {
        let mut videos: Vec<_> = list(&meta["videos"])
            .iter()
            .filter_map(|v| {
                let id = field(v, "id")?;
                let name = field(v, "title").or_else(|| field(v, "name")).unwrap_or_default();
                let season = number(&v["season"]);
                let episode = number(&v["episode"]).or_else(|| number(&v["number"]));
                let title = match (season, episode) {
                    (Some(s), Some(e)) => format!("S{s:02} E{e:02}   {name}").trim_end().to_owned(),
                    _ if name.is_empty() => id.to_owned(),
                    _ => name.to_owned(),
                };
                let overview = field(v, "overview").or_else(|| field(v, "description")).unwrap_or_default().to_owned();
                Some((
                    (season == Some(0), season, episode),
                    Video {
                        id: id.into(),
                        title,
                        name: name.trim().to_owned(),
                        thumbnail: field(v, "thumbnail").filter(|s| http_url(s)).map(str::to_owned),
                        season,
                        episode,
                        released: field(v, "released").map(str::to_owned),
                        overview,
                        kind: self.kind.clone(),
                        providers: self.providers.clone(),
                    },
                ))
            })
            .collect();
        videos.sort_by_key(|(key, _)| *key);
        videos.into_iter().map(|(_, video)| video).collect()
    }

    pub async fn details(&self) -> Result<Vec<Video>, String> {
        Ok(self.full_details().await?.1)
    }

    pub async fn full_details(&self) -> Result<(Self, Vec<Video>), String> {
        let mut item = self.clone();
        if !item.providers.ready {
            item.providers = (*item.providers).clone().load().await.0;
        }
        let providers = item.providers.clone();
        let mut failure = None;
        for source in &providers.sources {
            if !source.supports("meta", &self.kind, &self.id) {
                continue;
            }
            let url = source.endpoint("meta", &self.kind, &self.id, None);
            match get(providers.client.clone(), url, true).await {
                Ok(body) if body["meta"].is_object() => {
                    item.update(&body["meta"]);
                    if item.kind != "series" {
                        break;
                    }
                    let videos = item.episodes(&body["meta"]);
                    if !videos.is_empty() {
                        return Ok((item, videos));
                    }
                }
                Ok(_) => (),
                Err(e) => {
                    failure.get_or_insert(e);
                }
            }
        }
        if item.kind == "series" {
            return Err(failure.unwrap_or_else(|| "No episodes available.".into()));
        }
        let movie = item.movie();
        Ok((item, vec![movie]))
    }

    /// The one video of a movie.
    fn movie(&self) -> Video {
        Video {
            id: self.id.clone(),
            title: self.name.clone(),
            name: self.name.clone(),
            thumbnail: None,
            kind: self.kind.clone(),
            season: None,
            episode: None,
            released: None,
            overview: String::new(),
            providers: self.providers.clone(),
        }
    }
}

fn parse_stream(entry: &Value, source: Option<&str>) -> Option<Stream> {
    let url = field(entry, "url").filter(|s| http_url(s))?;
    let hints = &entry["behaviorHints"];
    if source.is_none()
        && number(&entry["size_bytes"]).or_else(|| number(&hints["videoSize"])).is_none()
        && field(hints, "bingeGroup").is_none()
    {
        return None;
    }
    let headers = StreamHeaders::parse(&hints["proxyHeaders"]["request"])?;
    let name = field(entry, "name").unwrap_or("Play");
    let detail = field(entry, "title").or_else(|| field(entry, "description")).or_else(|| field(hints, "filename"));
    let title = [source, Some(name), detail].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let facts = Facts::parse(entry);
    Some(Stream { title, label: name.into(), facts, url: url.into(), headers })
}

impl Video {
    /// The name to show, which is the number when it has none.
    pub fn label(&self) -> String {
        match self.episode {
            Some(number) if self.name.is_empty() => format!("Episode {number}"),
            _ => self.name.clone(),
        }
    }
    pub async fn streams(&self) -> Result<Vec<Stream>, String> {
        let sources: Vec<_> =
            self.providers.sources.iter().filter(|s| s.supports("stream", &self.kind, &self.id)).collect();
        let urls = sources.iter().map(|s| s.endpoint("stream", &self.kind, &self.id, None)).collect();
        let responses = fetch_all(&self.providers.client, urls, true).await;
        let mut streams = Vec::new();
        let mut failure = None;
        for (source, response) in sources.into_iter().zip(responses) {
            match response {
                Ok(body) => streams.extend(
                    list(&body["streams"]).iter().filter_map(|v| parse_stream(v, source.extra_name.as_deref())),
                ),
                Err(e) => {
                    failure.get_or_insert(e);
                }
            }
        }
        if streams.is_empty() {
            return Err(failure.unwrap_or_else(|| "No playable versions found.".into()));
        }
        Ok(streams)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    #[test]
    fn scope_and_paths() {
        let source = Source {
            base: "https://example.org/addon".into(),
            extra_name: Some("Extra".into()),
            manifest: json!({"types":["movie"],"resources":["meta",{"name":"stream","types":["series"],"idPrefixes":["tt"]}]}),
        };
        assert!(source.supports("meta", "movie", "abc"));
        assert!(!source.supports("meta", "series", "tt42"));
        assert!(source.supports("stream", "series", "tt42:1:2"));
        assert!(!source.supports("stream", "series", "other"));
        assert_eq!(
            source.endpoint("stream", "series", "tt42:1:2", None),
            "https://example.org/addon/stream/series/tt42:1:2.json"
        );
        assert_eq!(
            source.endpoint("catalog", "movie", "a/b %", Some("x & y")),
            "https://example.org/addon/catalog/movie/a%2Fb%20%25/search=x+%26+y.json"
        );
    }

    #[test]
    fn filtering_required_extras() {
        for catalog in [
            json!({"extra":[{"name":"search","isRequired":true}]}),
            json!({"extraSupported":["search"],"extraRequired":["search"]}),
        ] {
            assert!(!accepts(&catalog, false));
            assert!(accepts(&catalog, true));
        }
        let by_genre = json!({"extra":[{"name":"genre","isRequired":true},{"name":"search"}]});
        assert!(!accepts(&by_genre, true));
        assert!(!accepts(&by_genre, false));
    }

    #[test]
    fn notices_and_non_http_streams_are_not_playable() {
        let direct = json!({"url":"https://example.org/file","name":"1080p"});
        assert!(parse_stream(&direct, None).is_none());
        assert_eq!(parse_stream(&direct, Some("Extra")).unwrap().title, "Extra · 1080p");
        for unsupported in [
            json!({"url":"file:///tmp/movie","size_bytes":123}),
            json!({"infoHash":"abc"}),
            json!({"externalUrl":"https://example.org"}),
            json!({"url":"https://example.org/video","size_bytes":456,"behaviorHints":{"proxyHeaders":{"request":{"X":"Y"}}}}),
        ] {
            assert!(parse_stream(&unsupported, Some("Extra")).is_none());
            assert!(parse_stream(&unsupported, None).is_none());
        }
    }

    #[tokio::test]
    async fn a_watch_party_opens_the_same_version_as_its_host() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let source = Source {
            base: format!("http://{}", listener.local_addr().unwrap()),
            extra_name: None,
            manifest: Value::Null,
        };
        std::thread::spawn(move || {
            // The details and the versions are asked for at the same time.
            let sockets: Vec<_> = (0..6).map(|_| listener.accept().unwrap().0).collect();
            for mut socket in sockets {
                let line = BufReader::new(&socket).lines().next().unwrap().unwrap();
                let body = if line.contains("/meta/") {
                    json!({"meta":{"name":"Example"}})
                } else {
                    json!({"streams":[
                        {"url":"https://example.org/long","size_bytes":200},
                        {"url":"https://example.org/short","size_bytes":100},
                    ]})
                }
                .to_string();
                write!(socket, "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len())
                    .unwrap();
            }
        });
        let providers = Arc::new(Providers { ready: true, client: Client::new(), sources: vec![source] });
        let any =
            SavedItem { id: "tt1".into(), kind: "movie".into(), name: String::new() }.restore(&providers).unwrap();
        let open = |size| any.sibling("movie", "tt42", "Example").unwrap().shared("tt42", size);
        let (same, other, unknown) = tokio::join!(open(Some(100)), open(Some(7)), open(None));
        assert_eq!(same.unwrap().2.url, "https://example.org/short");
        assert_eq!(other.unwrap().2.url, "https://example.org/long");
        assert_eq!(unknown.unwrap().2.url, "https://example.org/long");
    }

    #[tokio::test]
    async fn catalog_to_episode_to_file() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut config: AppConfig =
            serde_json::from_str(include_str!("../../../core/contract/config_response.json")).unwrap();
        config.addons.clear();
        config.addon.as_mut().unwrap().base_url = format!("http://{}/private/", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for (path, body) in [
                (
                    "manifest.json",
                    json!({"catalogs":[{"id":"new","name":"Fresh","type":"series","extra":[{"name":"genre","options":["Sci Fi"]},{"name":"skip"}]}]}),
                ),
                (
                    "catalog/series/new.json",
                    json!({"metas":[{},{"id":"tt42","name":"Example","poster":"file:///tmp/image"}]}),
                ),
                ("catalog/series/new/genre=Sci+Fi.json", json!({"metas":[{"id":"tt41"}]})),
                ("catalog/series/new/genre=Sci+Fi&skip=1.json", json!({"metas":[{"id":"tt41"},{"id":"tt42"}]})),
                ("catalog/series/new/genre=Sci+Fi&skip=3.json", json!({"metas":[{"id":"tt42"}]})),
                (
                    "meta/series/tt42.json",
                    json!({"meta":{"videos":[
                        {"season":0,"episode":1,"id":"tt42:0:1"},
                        {"season":1,"episode":2,"id":"tt42:1:2"},
                        {"season":"1","number":"1","id":"tt42:1:1","name":"Pilot"}
                    ]}}),
                ),
                (
                    "stream/series/tt42:1:1.json",
                    json!({"streams":[{"name":"Limit reached"},{"url":"https://example.org/video","behaviorHints":{"videoSize":"123"}}]}),
                ),
            ] {
                let (mut socket, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(&socket).lines().map_while(Result::ok);
                assert_eq!(lines.next().unwrap(), format!("GET /private/{path} HTTP/1.1"));
                assert!(lines.take_while(|s| !s.is_empty()).all(|s| !s.to_lowercase().starts_with("authorization:")));
                let body = body.to_string();
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
            }
        });
        let rows = home(&config).await.unwrap();
        assert_eq!(rows[0].title, "Shows · Fresh");
        assert_eq!(rows[0].items.len(), 1);
        assert!(rows[0].has_more);
        assert_eq!(rows[0].genres, ["Sci Fi"]);
        assert!(rows[0].filter(Some("Unknown")).await.is_err());
        let filtered = rows[0].filter(Some("Sci Fi")).await.unwrap();
        assert_eq!(filtered.items[0].id, "tt41");
        let next = filtered.more().await.unwrap();
        assert_eq!(next.items.len(), 2);
        assert!(next.has_more);
        let end = next.more().await.unwrap();
        assert!(!end.has_more);
        assert_eq!(end.items.len(), 2);
        let item = &rows[0].items[0];
        assert!(item.poster.is_none());
        let videos = item.details().await.unwrap();
        assert_eq!(videos[0].title, "S01 E01   Pilot");
        assert_eq!(videos[2].id, "tt42:0:1");
        let streams = videos[0].streams().await.unwrap();
        assert_eq!(streams.len(), 1);
        assert_eq!(streams[0].url, "https://example.org/video");
        server.join().unwrap();
    }
}

#[cfg(test)]
mod header_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn restricts_stream_headers_to_public_playback_hints() {
        let hints = StreamHeaders::parse(
            &json!({"User-Agent":"Test/1","Referer":"https://example.org/","origin":"https://example.org"}),
        )
        .unwrap();
        assert_eq!(hints.agent.as_deref(), Some("Test/1"));
        for bad in [
            json!({"Authorization":"Bearer abc"}),
            json!({"Cookie":"sid=123"}),
            json!({"ORIGIN":"https://example.org/path"}),
            json!({"referer":"https://x.test/?token=123"}),
            json!({"User-Agent":"ok\r\nX: bad"}),
            json!({"user-agent":"A","User-Agent":"B"}),
        ] {
            assert!(StreamHeaders::parse(&bad).is_none());
        }
    }
}
