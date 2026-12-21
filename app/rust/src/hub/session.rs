//! One opt-in session per Windows profile. Keep origin and bearer together in
//! Credential Manager so a change to the local library can't redirect a token.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Saved {
    address: String,
    token: String,
}
const INVALID: &str = "Could not restore the saved session. Sign in again.";
const INSECURE: &str = "Staying signed in requires an HTTPS Hub.";
impl Saved {
    fn capture(hub: &Hub) -> Result<Self, String> {
        if hub.base.scheme() != "https" {
            return Err(INSECURE.into());
        }
        let auth = hub.authorization.lock().expect("session lock");
        let token =
            auth.as_ref().and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).ok_or(SIGNED_OUT)?;
        Ok(Self { address: hub.base.to_string(), token: token.to_owned() })
    }
    fn restore(data: &[u8]) -> Result<Hub, String> {
        let saved: Self = serde_json::from_slice(data).map_err(|_| INVALID)?;
        let base = hub_address(&saved.address)?;
        if base.scheme() != "https" || base.as_str() != saved.address {
            return Err(INVALID.into());
        }
        Hub::authorized(Hub::session_client()?, base, &saved.token)
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use keyring_core::{CredentialStore, Entry, Error};
    use std::{collections::HashMap, sync::Arc};

    fn entry() -> keyring_core::Result<Entry> {
        let store: Arc<CredentialStore> = windows_native_keyring_store::Store::new()?;
        Entry::new_in_store_with_modifiers(
            &store,
            "Couchmates.Rust",
            "session-v1",
            &HashMap::from([("persistence", "local")]),
        )
    }

    impl Hub {
        pub fn remember(&self) -> Result<(), String> {
            let data = serde_json::to_vec(&Saved::capture(self)?).map_err(|_| INVALID)?;
            entry()
                .and_then(|e| e.set_secret(&data))
                .map_err(|_| "Could not save the session in Windows Credential Manager.".into())
        }
        pub fn forget() -> Result<(), String> {
            match entry().and_then(|e| e.delete_credential()) {
                Ok(()) | Err(Error::NoEntry) => Ok(()),
                Err(_) => {
                    Err("Could not clear the saved session. Remove Couchmates.Rust from Windows Credential Manager."
                        .into())
                }
            }
        }
        pub fn remembered() -> Result<Option<(String, Self)>, String> {
            match entry().and_then(|e| e.get_secret()) {
                Err(Error::NoEntry) => Ok(None),
                Err(_) => Err(INVALID.into()),
                Ok(data) => {
                    let hub = Saved::restore(&data)?;
                    Ok(Some((hub.base.to_string(), hub)))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn session_binds_sensitive_header_to_https_hub() {
        let hub = Hub::authorized(Hub::session_client().unwrap(), hub_address("example.org/proxy").unwrap(), "fixture")
            .unwrap();
        let data = serde_json::to_vec(&Saved::capture(&hub).unwrap()).unwrap();
        let restored = Saved::restore(&data).unwrap();
        let req = restored.request(Method::GET, paths::CONFIG, &[]).unwrap().build().unwrap();
        assert_eq!(req.url().as_str(), "https://example.org/proxy/api/app/config");
        assert!(req.headers()[AUTHORIZATION].is_sensitive());
        assert_eq!(req.headers()[AUTHORIZATION], "Bearer fixture");
        hub.authorization.lock().unwrap().take();
        assert!(Saved::capture(&hub).is_err());
    }
    #[tokio::test]
    async fn rejects_invalid_or_insecure_saved_sessions() {
        for address in ["http://example.org/", "https://user@example.org/", "example.org", "https://x/?query"] {
            let saved = Saved { address: address.into(), token: "fixture".into() };
            assert!(Saved::restore(&serde_json::to_vec(&saved).unwrap()).is_err());
        }
        let hub = Hub::authorized(Hub::session_client().unwrap(), hub_address("http://localhost").unwrap(), "fixture")
            .unwrap();
        assert!(Saved::capture(&hub).is_err());
        assert!(Saved::restore(b"invalid").is_err());
    }
}
