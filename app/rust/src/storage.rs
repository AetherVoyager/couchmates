//! Per-account desktop data. Never persist session tokens, provider configuration,
//! signed artwork URLs or stream URLs. A damaged file is not opened for writing.
use crate::{
    catalog::{Item, Providers, SavedItem},
    history::History,
    hub::hub_address,
    preferences::Preferences,
};
use couchmates_core::api::AppConfig;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

const MAX_FILE: usize = 8 * 1024 * 1024;
const DAMAGED: &str = "Could not read this account’s local library. Your file has been preserved.";
const WRITE_ERROR: &str = "Could not save this account’s local library. Check free space and permissions.";

pub struct Store {
    pub preferences: Preferences,
    path: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct Library {
    #[serde(default)]
    preferences: Preferences,
    version: u8,
    saved: Vec<SavedItem>,
    history: History<SavedItem>,
}

fn directory() -> Result<PathBuf, String> {
    #[cfg(windows)]
    let base = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    base.filter(|p| p.is_absolute())
        .map(|p| p.join("Couchmates/library"))
        .ok_or_else(|| "Could not locate the account data folder.".into())
}

/// Where a downloaded update waits. Shared by every account on this PC.
pub(crate) fn updates_directory() -> Result<PathBuf, String> {
    Ok(directory()?.with_file_name("updates"))
}

type Opened = (Store, Vec<Item>, History<Item>);
impl Store {
    pub fn alerts_path(&self) -> PathBuf {
        self.path.with_extension("requests.json")
    }
    pub fn open(address: &str, config: &AppConfig) -> Result<Opened, String> {
        Self::open_in(&directory()?, address, config)
    }

    fn open_in(dir: &Path, address: &str, config: &AppConfig) -> Result<Opened, String> {
        let base = hub_address(address)?;
        if config.user.id.is_empty() {
            return Err("Missing Hub user ID.".into());
        }
        let mut key = Sha256::new();
        key.update(base.as_str().as_bytes());
        key.update([0]);
        key.update(config.user.id.as_bytes());
        let filename: String = key.finalize().iter().map(|b| format!("{b:02x}")).collect();
        let path = dir.join(format!("{filename}.json"));
        let mut store = Self { path, preferences: Preferences::default() };
        let reader = match fs::File::open(&store.path) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok((store, Vec::new(), History::default())),
            Err(_) => return Err(DAMAGED.into()),
        };
        let mut data = Vec::new();
        reader.take(MAX_FILE as u64 + 1).read_to_end(&mut data).map_err(|_| DAMAGED)?;
        if data.len() > MAX_FILE {
            return Err(DAMAGED.into());
        }
        let library: Library = serde_json::from_slice(&data).map_err(|_| DAMAGED)?;
        if library.version != 1 {
            return Err(DAMAGED.into());
        }
        store.preferences = library.preferences;
        store.preferences.normalize();
        let providers = Providers::configured(config)?;
        let saved = library.saved.into_iter().map(|item| item.restore(&providers)).collect::<Result<_, _>>()?;
        let history = library.history.try_map(|item| item.clone().restore(&providers))?;
        Ok((store, saved, history))
    }

    pub fn save(&self, saved: &[Item], history: &History<Item>) -> Result<(), String> {
        let mut preferences = self.preferences.clone();
        preferences.normalize();
        let library = Library {
            preferences,
            version: 1,
            saved: saved.iter().map(Item::snapshot).collect(),
            history: history.try_map(|item| Ok(item.snapshot()))?,
        };
        let data = serde_json::to_vec(&library).map_err(|_| WRITE_ERROR)?;
        if data.len() > MAX_FILE {
            return Err("This local library is too large to save.".into());
        }
        self.replace(&data).map_err(|_| WRITE_ERROR.to_owned())
    }

    fn replace(&self, data: &[u8]) -> std::io::Result<()> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let mut dir = fs::DirBuilder::new();
        dir.recursive(true);
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
            dir.mode(0o700);
            options.mode(0o600);
        }
        dir.create(self.path.parent().expect("account file has a directory"))?;
        let tmp =
            self.path.with_extension(format!("{}.{}.tmp", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
        let mut file = options.open(&tmp)?;
        let result = (|| {
            file.write_all(data)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, &self.path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        time::{SystemTime, UNIX_EPOCH},
    };

    #[tokio::test]
    async fn isolated_atomic_history_and_provider_refresh() {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = env::temp_dir().join(format!("couchmates-storage-{}-{nonce}", std::process::id()));
        let mut config: AppConfig =
            serde_json::from_str(include_str!("../../../core/contract/config_response.json")).unwrap();
        let mut provider = config.addon.take().unwrap();
        config.addons.clear();
        let (mut store, mut saved, mut history) = Store::open_in(&dir, "example.org/hub", &config).unwrap();
        let mut movie = Item::lookup(&config, "movie", "tt42", "Original").await.unwrap();
        movie.poster = Some("https://example.org/poster?token=secret".into());
        history.save("tt42", "tt42", movie.clone(), 120., 1000.);
        history.label("tt42", "The pilot");
        saved.push(movie.clone());
        store.preferences.volume = 45;
        store.save(&saved, &history).unwrap();
        history.save("tt42", "tt42", movie, 180., 1000.);
        store.save(&saved, &history).unwrap();
        let raw = fs::read_to_string(&store.path).unwrap();
        assert!(!raw.contains("secret"));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let (_, other, progress) = Store::open_in(&dir, "example.org/another-hub", &config).unwrap();
        assert!(other.is_empty() && progress.resume("tt42").is_none());
        let mut different = config.clone();
        different.user.id = "../../other".into();
        let (other_store, other, progress) = Store::open_in(&dir, "example.org/hub", &different).unwrap();
        assert_eq!(other_store.path.parent(), Some(dir.as_path()));
        assert!(other.is_empty() && progress.resume("tt42").is_none());

        // A saved title picks up the new session's provider, including rotated URLs.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        provider.base_url = format!("http://{}/rotated", listener.local_addr().unwrap());
        config.addon = Some(provider);
        let server = std::thread::spawn(move || {
            for (path, body) in [
                ("manifest.json", "{}"),
                ("meta/movie/tt42.json", r#"{"meta":{"name":"Current","year":2025,"cast":["Actor"]}}"#),
            ] {
                let (mut socket, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(&socket).lines().map_while(Result::ok);
                assert_eq!(lines.next().unwrap(), format!("GET /rotated/{path} HTTP/1.1"));
                assert!(lines.any(|line| line.is_empty()));
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
            }
        });
        let (reopened, saved, history) = Store::open_in(&dir, "https://EXAMPLE.org/hub/", &config).unwrap();
        assert_eq!(reopened.preferences.volume, 45);
        assert_eq!(history.resume("tt42"), Some(180.));
        assert_eq!(history.continuing().next().unwrap().item.name, "Original");
        assert_eq!(history.continuing().next().unwrap().label, "The pilot");
        assert!(saved[0].poster.is_none());
        let (item, videos) = saved[0].full_details().await.unwrap();
        assert_eq!(item.name, "Current");
        assert_eq!(item.subtitle, "2025");
        assert_eq!(item.cast, ["Actor"]);
        assert_eq!(videos[0].id, "tt42");
        server.join().unwrap();
        fs::write(&store.path, b"damaged").unwrap();
        assert!(Store::open_in(&dir, "example.org/hub", &config).is_err());
        assert_eq!(fs::read(&store.path).unwrap(), b"damaged");
        fs::remove_file(&store.path).unwrap();
        fs::remove_dir(&dir).unwrap();
    }
}
