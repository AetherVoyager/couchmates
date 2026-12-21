//! Combine configured catalogs with Cinemeta for explicit searches only.
//! A remote listing can be requested even when no local copy is available.
use super::*;

pub(super) const CINEMETA: &str = "https://v3-cinemeta.strem.io";

impl Providers {
    pub(super) fn add_discovery(&mut self) {
        if self.sources.iter().all(|s| s.base != CINEMETA) {
            self.sources.push(Source {
                base: CINEMETA.into(),
                extra_name: Some("Cinemeta".into()),
                manifest: Value::Null,
            });
        }
    }
}

#[derive(Default)]
pub(super) struct Matches {
    ids: HashSet<(String, String)>,
    library: HashSet<(String, String, String)>,
}

impl Matches {
    pub(super) fn include(&mut self, item: &Item) -> bool {
        if !self.ids.insert((item.kind.clone(), item.id.clone())) {
            return false;
        }
        // Preserve remakes, unrelated titles with unknown years, and non-Latin names.
        let Some(year) = &item.year else { return true };
        let name: String = item.name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
        if name.is_empty() {
            return true;
        }
        let key = (item.kind.clone(), name, year.clone());
        if item.in_library {
            self.library.insert(key);
            true
        } else {
            !self.library.contains(&key)
        }
    }
}

pub(super) fn year(m: &Value) -> Option<String> {
    ["year", "releaseInfo", "released"].iter().find_map(|key| {
        let value = &m[*key];
        let text = value.as_str().map(str::to_owned).or_else(|| value.as_number().map(ToString::to_string))?;
        text.split(|c: char| !c.is_ascii_digit()).find(|s| s.len() == 4).map(str::to_owned)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn library_first_with_remakes_shows_and_international_names() {
        let cfg: AppConfig =
            serde_json::from_str(include_str!("../../../../core/contract/config_response.json")).unwrap();
        let providers = Providers::configured(&cfg).unwrap();
        let mut results = Matches::default();
        let mut item =
            Item::parse(&providers, "movie", &json!({"id":"local42","name":"Dune!","releaseInfo":"2021–2022"}))
                .unwrap();
        item.in_library = true;
        assert!(results.include(&item));
        item.in_library = false;
        item.id = "tt1160419".into();
        item.name = "DUNE".into();
        assert!(!results.include(&item));
        item.id = "tt0087182".into();
        item.year = Some("1984".into());
        assert!(results.include(&item));
        assert!(!results.include(&item));
        item.kind = "series".into();
        assert!(results.include(&item));
        item.name = "砂丘".into();
        item.id = "123".into();
        item.in_library = true;
        assert!(results.include(&item));
        item.id = "456".into();
        item.name = "地球".into();
        item.in_library = false;
        assert!(results.include(&item));
    }

    #[test]
    fn discovery_provider_is_added_only_once() {
        let mut cfg: AppConfig =
            serde_json::from_str(include_str!("../../../../core/contract/config_response.json")).unwrap();
        cfg.addon = None;
        cfg.addons.clear();
        let mut providers = (*Providers::configured(&cfg).unwrap()).clone();
        assert!(providers.sources.is_empty());
        providers.add_discovery();
        providers.add_discovery();
        assert_eq!(providers.sources.len(), 1);
        assert_eq!(providers.sources[0].base, CINEMETA);
    }
}

pub(crate) async fn announced(config: &AppConfig, ids: &[String]) -> Result<Vec<(String, serde_json::Value)>, String> {
    let mut providers = Providers::configured(config)?;
    Arc::make_mut(&mut providers).sources.retain(|s| s.extra_name.is_some());
    let (providers, mut failure) = (*providers).clone().load().await;
    let mut keys = Vec::new();
    let mut urls = Vec::new();
    for source in &providers.sources {
        for id in ids.iter().take(24) {
            if source.supports("meta", "series", id) {
                urls.push(source.endpoint("meta", "series", id, None));
                keys.push(id.clone());
            }
        }
    }
    let mut out = Vec::new();
    for (id, result) in keys.into_iter().zip(fetch_all(&providers.client, urls, true).await) {
        match result {
            Ok(mut v) if v["meta"].is_object() => out.push((id, v["meta"].take())),
            Ok(_) => (),
            Err(e) => {
                failure.get_or_insert(e);
            }
        }
    }
    if out.is_empty()
        && let Some(err) = failure
    {
        return Err(err);
    }
    Ok(out)
}
