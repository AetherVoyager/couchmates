//! Public directory, Open Watch Party SDK §3. Self-hosted rooms bypass this module.
use super::{ALPHABET, clean};
use serde_json::Value;
use std::{
    collections::HashSet,
    sync::RwLock,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;
use url::Url;

type Directory = Vec<(String, String)>;
static CACHE: RwLock<Option<(Instant, Directory)>> = RwLock::new(None);
static REFRESH: Mutex<()> = Mutex::const_new(());

fn validate(json: &Value) -> Option<Directory> {
    let entries = json["relays"].as_array()?;
    if entries.is_empty() {
        return None;
    }
    let mut ids = HashSet::new();
    let mut prefixes = HashSet::new();
    let mut valid = Vec::new();
    for entry in entries {
        let id = entry["id"].as_str()?;
        let name = entry["name"].as_str()?;
        let symbols = entry["prefixes"].as_str()?;
        let raw = entry["url"].as_str()?;
        let url = Url::parse(raw).ok()?;
        if !(1..=32).contains(&id.len())
            || id.starts_with('-')
            || !ids.insert(id)
            || !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            || name.is_empty()
            || clean(name, 64) != name
            || symbols.is_empty()
            || !symbols.chars().all(|c| ALPHABET.contains(c) && prefixes.insert(c))
            || !raw.starts_with("wss://")
            || !raw.ends_with("/v1/ws")
            || !raw.bytes().all(|c| c.is_ascii_graphic())
            || raw.contains(['?', '#', '\\'])
            || !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
            || raw[6..].starts_with('/')
        {
            return None;
        }
        valid.push((symbols.to_owned(), raw.to_owned()));
    }
    Some(valid)
}

async fn fetch() -> Option<Directory> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .ok()?;
    let mut response = client.get("https://openwatch.party/relays.json").send().await.ok()?;
    if response.status() != reqwest::StatusCode::OK {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > 65536 - body.len() {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    validate(&serde_json::from_slice(&body).ok()?)
}

pub(super) fn route(code: Option<&str>) -> Vec<String> {
    let cache = CACHE.read().unwrap();
    let matches = |prefix: &str| code.is_none_or(|c| c.starts_with(|ch| prefix.contains(ch)));
    if let Some((_, list)) = cache.as_ref() {
        list.iter().filter(|(p, _)| matches(p)).map(|(_, u)| u.clone()).collect()
    } else {
        super::transport::RELAYS.iter().filter(|(p, _)| matches(p)).map(|(_, u)| u.to_string()).collect()
    }
}

pub(super) async fn refresh(force: bool) {
    let _guard = REFRESH.lock().await;
    if !force && CACHE.read().unwrap().as_ref().is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(86400)) {
        return;
    }
    if let Some(list) = fetch().await {
        *CACHE.write().unwrap() = Some((Instant::now(), list));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn validate_directory_as_one_unit() {
        let mut value = json!({"relays":[{"id":"one","name":"One","prefixes":"ABC","url":"wss://relay.test/v1/ws"},{"id":"two","name":"Two","prefixes":"XY","url":"wss://relay2.test/v1/ws"}]});
        assert_eq!(validate(&value).unwrap().len(), 2);
        for invalid in [
            "ws://relay.test/v1/ws",
            "wss://user:password@relay.test/v1/ws",
            "wss://relay.test/?prefix=/v1/ws",
            "wss:///relay.test/v1/ws",
        ] {
            value["relays"][0]["url"] = invalid.into();
            assert!(validate(&value).is_none());
        }
        value["relays"][0]["url"] = "wss://relay.test/v1/ws".into();
        value["relays"][0]["prefixes"] = "XA".into();
        assert!(validate(&value).is_none());
    }
}
