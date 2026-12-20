//! Stremio catalog and stream discovery. No Hub token is sent to any provider.
use couchmates_core::api::AppConfig;
use reqwest::Client;
use serde_json::Value;
use std::{collections::HashSet, sync::Arc, time::Duration};
use tokio::task::JoinSet;
use url::Url;

#[derive(Clone)]
pub struct Row {
    pub title: String,
    pub items: Vec<Item>,
}

#[derive(Clone)]
pub struct Item {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub description: String,
    pub poster: Option<String>,
    pub background: Option<String>,
    providers: Arc<Providers>,
}

#[derive(Clone)]
pub struct Video {
    pub id: String,
    pub kind: String,
    pub title: String,
    providers: Arc<Providers>,
}

#[derive(Clone)]
pub struct Stream {
    pub title: String,
    pub url: String,
}

struct Providers {
    client: Client,
    sources: Vec<Source>,
}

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

fn http_url(value: &str) -> bool {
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

async fn get(client: Client, url: String, allow_missing: bool) -> Result<Value, String> {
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

async fn browse(config: &AppConfig, query: Option<&str>) -> Result<Vec<Row>, String> {
    let client = Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| "Could not initialize catalog networking.")?;
    let mut sources: Vec<_> = config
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
    if sources.is_empty() {
        return Err("No catalog connected. Ask your host to configure an add-on.".into());
    }
    let manifests =
        fetch_all(&client, sources.iter().map(|s| format!("{}/manifest.json", s.base)).collect(), false).await;
    let mut failure = None;
    let mut titles = Vec::new();
    let mut names = HashSet::new();
    let mut urls = Vec::new();
    for (source, result) in sources.iter_mut().zip(manifests) {
        match result {
            Ok(m) => source.manifest = m,
            Err(e) => {
                failure.get_or_insert(e);
                continue;
            }
        }
        for c in list(&source.manifest["catalogs"]) {
            let (Some(kind), Some(id)) = (field(c, "type"), field(c, "id")) else { continue };
            if matches!(kind, "." | "..") || matches!(id, "." | "..") || !accepts(c, query.is_some()) {
                continue;
            }
            let label = match kind {
                "movie" => "Movies",
                "series" => "Shows",
                other => other,
            };
            let mut title = format!("{label} · {}", field(c, "name").unwrap_or(id));
            if !names.insert(title.clone())
                && let Some(n) = &source.extra_name
            {
                title.push_str(&format!(" ({n})"));
            }
            titles.push((title, kind.to_owned()));
            urls.push(source.endpoint("catalog", kind, id, query));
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
    let providers = Arc::new(Providers { client, sources });
    let pages = fetch_all(&providers.client, urls, false).await;
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for ((title, kind), result) in titles.into_iter().zip(pages) {
        let page = match result {
            Ok(p) => p,
            Err(e) => {
                failure.get_or_insert(e);
                continue;
            }
        };
        let items: Vec<_> = list(&page["metas"])
            .iter()
            .filter_map(|m| {
                let id = field(m, "id")?;
                let kind = field(m, "type").unwrap_or(&kind);
                if matches!(kind, "." | "..") || query.is_some() && !seen.insert((kind.to_owned(), id.to_owned())) {
                    return None;
                }
                let art = |key| field(m, key).filter(|s| http_url(s)).map(str::to_owned);
                Some(Item {
                    id: id.into(),
                    kind: kind.into(),
                    name: field(m, "name").unwrap_or(id).into(),
                    description: field(m, "description").unwrap_or_default().into(),
                    poster: art("poster"),
                    background: art("background"),
                    providers: providers.clone(),
                })
            })
            .collect();
        if !items.is_empty() {
            rows.push(Row { title, items });
        }
    }
    if rows.is_empty()
        && let Some(err) = failure
    {
        return Err(err);
    }
    Ok(rows)
}

fn episodes(meta: &Value) -> Vec<(String, String)> {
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
            Some(((season == Some(0), season, episode), (id.to_owned(), title)))
        })
        .collect();
    videos.sort_by_key(|(key, _)| *key);
    videos.into_iter().map(|(_, video)| video).collect()
}

impl Item {
    pub async fn details(&self) -> Result<Vec<Video>, String> {
        let video = |id, title| Video { id, title, kind: self.kind.clone(), providers: self.providers.clone() };
        if self.kind != "series" {
            return Ok(vec![video(self.id.clone(), self.name.clone())]);
        }
        let mut failure = None;
        for source in &self.providers.sources {
            if !source.supports("meta", &self.kind, &self.id) {
                continue;
            }
            let url = source.endpoint("meta", &self.kind, &self.id, None);
            match get(self.providers.client.clone(), url, true).await {
                Ok(body) => {
                    let entries = episodes(&body["meta"]);
                    if !entries.is_empty() {
                        return Ok(entries.into_iter().map(|(id, title)| video(id, title)).collect());
                    }
                }
                Err(e) => {
                    failure.get_or_insert(e);
                }
            }
        }
        Err(failure.unwrap_or_else(|| "No episodes available.".into()))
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
    // The player adapter has no transport for custom request headers yet.
    if hints["proxyHeaders"]["request"].as_object().is_some_and(|h| !h.is_empty()) {
        return None;
    }
    let name = field(entry, "name").unwrap_or("Play");
    let detail = field(entry, "title").or_else(|| field(entry, "description")).or_else(|| field(hints, "filename"));
    let title = [source, Some(name), detail].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    Some(Stream { title, url: url.into() })
}

impl Video {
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
    async fn catalog_to_episode_to_file() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut config: AppConfig =
            serde_json::from_str(include_str!("../../../core/contract/config_response.json")).unwrap();
        config.addons.clear();
        config.addon.as_mut().unwrap().base_url = format!("http://{}/private/", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for (path, body) in [
                ("manifest.json", json!({"catalogs":[{"id":"new","name":"Fresh","type":"series"}]})),
                (
                    "catalog/series/new.json",
                    json!({"metas":[{},{"id":"tt42","name":"Example","poster":"file:///tmp/image"}]}),
                ),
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
