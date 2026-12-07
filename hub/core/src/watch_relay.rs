//! The admin's own watch party relay.
//!
//! Watch parties run on an Open Watch Party relay (`owp-relay`). By default
//! the app uses the public ones. The admin can run their own (its
//! `compose.yaml` gets a Let's Encrypt certificate by itself) and save its
//! address in Settings; the Hub then hands it to signed-in apps in
//! [`couchmates_core::api::AppConfig::watch_relay`], and every room goes
//! through it. The relay needs no login, so nothing here is secret.

use worker::{Fetch, Method, Request, RequestInit};

use crate::store::Store;

/// The relay's `https://` (or `http://`) base, without a trailing `/`.
pub const URL: &str = "watch_relay_url";

/// Turns what the admin typed into the base the SDK's `Relays.at` takes: a
/// lower-case `http://` or `https://`, a host, an optional port and path, no
/// query, fragment or trailing `/`. A bare host gets `https://`.
pub fn normalize(input: &str) -> Option<String> {
    let typed = input.trim();
    if typed.is_empty() || typed.chars().any(|c| c.is_whitespace() || !c.is_ascii_graphic()) {
        return None;
    }
    let with_scheme = if typed.contains("://") { typed.to_string() } else { format!("https://{typed}") };
    let url = worker::Url::parse(&with_scheme).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    let host = url.host_str().filter(|h| !h.is_empty())?;
    let mut base = format!("{}://{host}", url.scheme());
    if let Some(port) = url.port() {
        base.push_str(&format!(":{port}"));
    }
    base.push_str(url.path().trim_end_matches('/'));
    Some(base)
}

/// The saved relay, if any.
pub async fn load(store: &Store) -> worker::Result<Option<String>> {
    Ok(store.setting(URL).await?.filter(|s| !s.trim().is_empty()))
}

/// Asks the relay at [base] for `/v1/info`, which every `owp-relay` answers.
pub async fn test(base: &str) -> Result<(), String> {
    let mut init = RequestInit::new();
    init.with_method(Method::Get);
    let url = format!("{base}/v1/info");
    let req = Request::new_with_init(&url, &init).map_err(|e| e.to_string())?;
    let mut resp = Fetch::Request(req).send().await.map_err(|e| format!("couldn't reach it: {e}"))?;
    let status = resp.status_code();
    if status != 200 {
        return Err(format!("{base}/v1/info answered {status}"));
    }
    let body = resp.text().await.map_err(|e| e.to_string())?;
    if serde_json::from_str::<serde_json::Value>(&body).map(|v| v.is_object()).unwrap_or(false) {
        Ok(())
    } else {
        Err(format!("{base}/v1/info didn't answer like an Open Watch Party relay"))
    }
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn takes_what_admins_type() {
        assert_eq!(normalize("https://relay.example.com/").as_deref(), Some("https://relay.example.com"));
        assert_eq!(normalize("  relay.example.com ").as_deref(), Some("https://relay.example.com"));
        assert_eq!(normalize("HTTPS://Relay.Example.com").as_deref(), Some("https://relay.example.com"));
        assert_eq!(normalize("http://203.0.113.5:8080").as_deref(), Some("http://203.0.113.5:8080"));
        assert_eq!(normalize("https://example.com/owp/").as_deref(), Some("https://example.com/owp"));
    }

    #[test]
    fn refuses_what_the_sdk_would() {
        for bad in ["", "wss://relay.example.com", "https://relay.example.com/?x=1", "https://r.example.com/#a", "a b"]
        {
            assert_eq!(normalize(bad), None, "{bad}");
        }
    }
}
