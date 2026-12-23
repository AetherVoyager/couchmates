//! Keeps the installed Windows app up to date: finds the newest Rust release,
//! downloads its installer in the background, checks it, and starts it as the
//! app closes. Logic only. `updates.rs` in the app draws what [`Updater`] says.
//!
//! Rust releases are tagged `rust-vX.Y.Z` and marked as pre-releases, so the
//! Flutter app (and the Hub, which reads GitHub's "latest release") never sees
//! them, and this updater never offers the Flutter installer.
use crate::storage;
use reqwest::{Client, Response, redirect::Policy};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use tokio::{sync::watch, task::AbortHandle};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const ASSET: &str = "couchmates-rust-windows-setup.exe";
const TAG: &str = "rust-v";
const MAX_LIST: usize = 8 * 1024 * 1024;
const MAX_INSTALLER: u64 = 1024 * 1024 * 1024;
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const RETRY_AFTER: Duration = Duration::from_secs(30 * 60);

const CHECK_FAILED: &str = "Couldn’t check for updates. Try again later.";
const DOWNLOAD_FAILED: &str = "Couldn’t download the update. Try again later.";
const DAMAGED: &str = "The downloaded update was damaged, so it wasn’t installed. Try again.";
const SAVE_FAILED: &str = "Couldn’t save the update. Check free space and permissions.";
const START_FAILED: &str = "Couldn’t start the update’s installer.";

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    /// This is the newest version.
    Current,
    /// A newer version exists, but this copy can't replace itself (the portable
    /// build). `page` is the release's web page.
    Available {
        version: Version,
        page: String,
    },
    Downloading {
        version: Version,
        percent: u8,
    },
    /// Downloaded and checked. [`Updater::install`] starts it.
    Ready {
        version: Version,
    },
    Failed(&'static str),
}

/// Where releases come from. Tests point it at a local server.
#[derive(Clone)]
struct Source {
    api: String,
    pages: String,
    https_only: bool,
}
impl Default for Source {
    fn default() -> Self {
        Self {
            api: "https://api.github.com/repos/AetherVoyager/couchmates/releases?per_page=100".into(),
            pages: "https://github.com/AetherVoyager/couchmates/releases".into(),
            https_only: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Release {
    version: Version,
    url: String,
    page: String,
    size: u64,
    sha256: String,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    state: String,
    size: u64,
    browser_download_url: String,
    digest: Option<String>,
}
#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    draft: bool,
    assets: Vec<ApiAsset>,
}

/// The newest complete Rust release above `current`, if any.
fn newest(data: &[u8], current: &Version, pages: &str) -> Result<Option<Release>, &'static str> {
    let releases: Vec<ApiRelease> = serde_json::from_slice(data).map_err(|_| CHECK_FAILED)?;
    let usable = |release: ApiRelease| {
        let tag = release.tag_name;
        let version = Version::parse(tag.strip_prefix(TAG)?).ok()?;
        if release.draft || !version.pre.is_empty() || !version.build.is_empty() || version <= *current {
            return None;
        }
        let url = format!("{pages}/download/{tag}/{ASSET}");
        let asset = release.assets.into_iter().find(|a| {
            a.name == ASSET
                && a.state == "uploaded"
                && (1..=MAX_INSTALLER).contains(&a.size)
                && a.browser_download_url == url
        })?;
        let sha256 = asset.digest?.strip_prefix("sha256:")?.to_ascii_lowercase();
        (sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit())).then(|| Release {
            version,
            url,
            page: format!("{pages}/tag/{tag}"),
            size: asset.size,
            sha256,
        })
    };
    Ok(releases.into_iter().filter_map(usable).max_by(|a, b| a.version.cmp(&b.version)))
}

fn client(source: &Source) -> Result<Client, &'static str> {
    Client::builder()
        .connect_timeout(Duration::from_secs(12))
        .read_timeout(Duration::from_secs(30))
        // Installer links redirect to GitHub's file storage.
        .redirect(Policy::limited(5))
        .https_only(source.https_only)
        .user_agent(concat!("Couchmates/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| CHECK_FAILED)
}

async fn get(client: &Client, url: &str, error: &'static str) -> Result<Response, &'static str> {
    client.get(url).send().await.and_then(Response::error_for_status).map_err(|_| error)
}

async fn find(client: &Client, source: &Source, current: &Version) -> Result<Option<Release>, &'static str> {
    let mut response = get(client, &source.api, CHECK_FAILED).await?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| CHECK_FAILED)? {
        if chunk.len() > MAX_LIST - bytes.len() {
            return Err(CHECK_FAILED);
        }
        bytes.extend_from_slice(&chunk);
    }
    newest(&bytes, current, &source.pages)
}

fn hex(hash: Sha256) -> String {
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn matches(path: &Path, release: &Release) -> bool {
    let check = || -> std::io::Result<bool> {
        let mut file = File::open(path)?;
        if file.metadata()?.len() != release.size {
            return Ok(false);
        }
        let mut hash = Sha256::new();
        let mut buffer = vec![0; 256 * 1024];
        loop {
            match file.read(&mut buffer)? {
                0 => break,
                n => hash.update(&buffer[..n]),
            }
        }
        Ok(hex(hash) == release.sha256)
    };
    check().unwrap_or(false)
}

/// Forgets installers from earlier updates, keeping `keep`.
fn clean(dir: &Path, keep: Option<&Path>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if Some(path.as_path()) != keep && path.extension().is_some_and(|e| e == "exe" || e == "part") {
            let _ = fs::remove_file(path);
        }
    }
}

/// Downloads `release` into `dir` unless a good copy is already there.
async fn download(
    client: &Client,
    release: &Release,
    dir: &Path,
    progress: impl Fn(u8),
) -> Result<PathBuf, &'static str> {
    fs::create_dir_all(dir).map_err(|_| SAVE_FAILED)?;
    let path = dir.join(format!("couchmates-{}-setup.exe", release.version));
    clean(dir, Some(&path));
    if matches(&path, release) {
        return Ok(path);
    }
    let part = path.with_extension("part");
    let result = async {
        let mut response = get(client, &release.url, DOWNLOAD_FAILED).await?;
        let mut file = File::create(&part).map_err(|_| SAVE_FAILED)?;
        let mut hash = Sha256::new();
        let (mut received, mut shown) = (0u64, 0);
        while let Some(chunk) = response.chunk().await.map_err(|_| DOWNLOAD_FAILED)? {
            received += chunk.len() as u64;
            if received > release.size {
                return Err(DAMAGED);
            }
            hash.update(&chunk);
            file.write_all(&chunk).map_err(|_| SAVE_FAILED)?;
            let percent = (received * 100 / release.size) as u8;
            if percent != shown {
                shown = percent;
                progress(percent);
            }
        }
        if received != release.size || hex(hash) != release.sha256 {
            return Err(DAMAGED);
        }
        file.sync_all().map_err(|_| SAVE_FAILED)
    }
    .await;
    if let Err(error) = result {
        let _ = fs::remove_file(&part);
        return Err(error);
    }
    // Replaces a damaged file left at `path`, too.
    fs::rename(&part, &path).map_err(|_| SAVE_FAILED)?;
    Ok(path)
}

/// Whether this copy was put in place by the installer, which leaves its
/// uninstaller beside the app. Portable and development copies can't update.
fn installed() -> bool {
    cfg!(all(windows, target_arch = "x86_64"))
        && std::env::current_exe().is_ok_and(|exe| exe.with_file_name("unins000.exe").is_file())
}

struct Task(AbortHandle);
impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

type Downloaded = Option<(PathBuf, Release)>;

/// Dropping it stops a check or download. Must be used inside a Tokio runtime.
pub struct Updater {
    source: Source,
    current: Version,
    dir: Option<PathBuf>,
    installable: bool,
    status: watch::Sender<Status>,
    ready: watch::Sender<Downloaded>,
    task: Option<Task>,
}

impl Default for Updater {
    fn default() -> Self {
        Self {
            source: Source::default(),
            current: Version::parse(VERSION).expect("package version"),
            dir: storage::updates_directory().ok(),
            installable: installed(),
            status: watch::Sender::default(),
            ready: watch::Sender::default(),
            task: None,
        }
    }
}

impl Updater {
    pub fn status(&self) -> Status {
        self.status.borrow().clone()
    }

    /// Checks once and downloads what it finds. `wake` runs after each change
    /// of [`status`](Self::status), from a worker thread.
    pub fn check(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        self.run(false, wake);
    }

    /// Checks now and every few hours until an update is ready.
    pub fn keep_current(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        self.run(true, wake);
    }

    fn run(&mut self, repeat: bool, wake: impl Fn() + Send + Sync + 'static) {
        // An update that is already waiting stays usable; a newer one is found
        // after the restart.
        if matches!(self.status(), Status::Ready { .. }) {
            return;
        }
        let (source, current, ready) = (self.source.clone(), self.current.clone(), self.ready.clone());
        let dir = self.dir.clone().filter(|_| self.installable);
        let status = self.status.clone();
        let show = move |next| {
            status.send_replace(next);
            wake();
        };
        // Stop the previous task before this one reports anything.
        self.task = None;
        show(Status::Checking);
        let job = async move {
            loop {
                let result = async {
                    let client = client(&source)?;
                    let Some(release) = find(&client, &source, &current).await? else {
                        // Whatever is left there has been installed.
                        if let Some(dir) = &dir {
                            clean(dir, None);
                        }
                        return Ok(Status::Current);
                    };
                    let version = release.version.clone();
                    let Some(dir) = &dir else {
                        return Ok(Status::Available { version, page: release.page });
                    };
                    let progress = |percent| show(Status::Downloading { version: version.clone(), percent });
                    progress(0);
                    let path = download(&client, &release, dir, progress).await?;
                    ready.send_replace(Some((path, release)));
                    Ok(Status::Ready { version })
                }
                .await;
                let next = result.unwrap_or_else(Status::Failed);
                let wait = if matches!(next, Status::Failed(_)) { RETRY_AFTER } else { CHECK_EVERY };
                let done = !repeat || matches!(next, Status::Ready { .. });
                show(next);
                if done {
                    break;
                }
                tokio::time::sleep(wait).await;
            }
        };
        self.task = Some(Task(tokio::spawn(job).abort_handle()));
    }

    /// Starts the downloaded installer. Call it as the app closes: the
    /// installer waits for the app to go before it replaces anything, then
    /// opens the new version if `reopen`. Does nothing without an update.
    pub fn install(&mut self, reopen: bool) -> Result<(), &'static str> {
        let Some((path, release)) = self.ready.send_replace(None) else { return Ok(()) };
        self.status.send_replace(Status::Idle);
        // The file may have waited on disk for hours. Check it once more.
        if !matches(&path, &release) {
            let _ = fs::remove_file(&path);
            self.status.send_replace(Status::Failed(DAMAGED));
            return Err(DAMAGED);
        }
        let mut setup = Command::new(&path);
        setup.args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/NOCANCEL"]);
        if reopen {
            setup.arg("/REOPEN=1");
        }
        setup.spawn().map(drop).map_err(|_| {
            self.status.send_replace(Status::Failed(START_FAILED));
            START_FAILED
        })
    }
}

/// Tells the installer that the app is open, for as long as this process runs.
/// The name is shared with `windows/preview.iss`.
pub fn mark_running() {
    #[cfg(windows)]
    if installed() {
        use windows_sys::{Win32::System::Threading::CreateMutexW, core::w};
        // Windows closes the handle when the process ends.
        unsafe { CreateMutexW(std::ptr::null(), 0, w!("CouchmatesRustPreviewRunning")) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        sync::{Arc, Mutex},
    };

    const PAGES: &str = "https://github.com/AetherVoyager/couchmates/releases";

    fn release(tag: &str, pages: &str, body: &[u8]) -> serde_json::Value {
        let digest = hex(Sha256::new_with_prefix(body));
        serde_json::json!({"tag_name": tag, "draft": false, "prerelease": true, "assets": [
            {"name": "SHA256SUMS.txt", "state": "uploaded", "size": 9, "digest": null,
             "browser_download_url": format!("{pages}/download/{tag}/SHA256SUMS.txt")},
            {"name": ASSET, "state": "uploaded", "size": body.len(), "digest": format!("sha256:{digest}"),
             "browser_download_url": format!("{pages}/download/{tag}/{ASSET}")},
        ]})
    }

    fn pick(list: serde_json::Value, current: &str) -> Option<String> {
        newest(list.to_string().as_bytes(), &Version::parse(current).unwrap(), PAGES)
            .unwrap()
            .map(|r| r.version.to_string())
    }

    #[test]
    fn picks_the_newest_complete_rust_release() {
        let make = |tag: &str| release(tag, PAGES, b"setup");
        // Highest version wins, whatever GitHub's order. Flutter's tags never count.
        let list = serde_json::json!([make("rust-v0.9.2"), make("v2.0.0"), make("rust-v0.10.0"), make("build-deps-1")]);
        assert_eq!(pick(list.clone(), "0.9.0").as_deref(), Some("0.10.0"));
        assert_eq!(pick(list, "0.10.0"), None);
        assert_eq!(pick(serde_json::json!([make("rust-v0.9.0")]), "0.9.0-dev").as_deref(), Some("0.9.0"));
        assert_eq!(pick(serde_json::json!([make("rust-v0.9.0-beta.1")]), "0.8.0"), None);

        let broken = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut bad = make("rust-v0.9.9");
            change(&mut bad);
            pick(serde_json::json!([bad, make("rust-v0.9.1")]), "0.9.0")
        };
        for change in [
            &(|r: &mut serde_json::Value| r["draft"] = true.into()) as &dyn Fn(&mut serde_json::Value),
            &|r| r["assets"][1]["state"] = "starter".into(),
            &|r| r["assets"][1]["size"] = 0.into(),
            &|r| r["assets"][1]["digest"] = serde_json::Value::Null,
            &|r| r["assets"][1]["digest"] = "sha256:12".into(),
            &|r| r["assets"][1]["browser_download_url"] = "https://example.org/setup.exe".into(),
            &|r| r["assets"][1]["name"] = "couchmates-windows-setup.exe".into(),
        ] {
            assert_eq!(broken(change).as_deref(), Some("0.9.1"));
        }
        assert!(newest(b"invalid", &Version::new(0, 1, 0), PAGES).is_err());
    }

    /// Serves a release list, then `installer`, and records the paths asked for.
    fn serve(tag: &'static str, promised: Vec<u8>, installer: Vec<u8>) -> (Source, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let list = serde_json::json!([release(tag, &base, &promised)]).to_string();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let paths = asked.clone();
        std::thread::spawn(move || {
            for socket in listener.incoming() {
                let mut socket = socket.unwrap();
                let mut lines = BufReader::new(&socket).lines().map_while(Result::ok);
                let path = lines.next().unwrap().split(' ').nth(1).unwrap().to_owned();
                assert!(lines.any(|line| line.is_empty()));
                let body = if path == "/list" { list.as_bytes() } else { &installer };
                paths.lock().unwrap().push(path);
                let head = format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", body.len());
                let _ = socket.write_all(head.as_bytes()).and_then(|()| socket.write_all(body));
            }
        });
        (Source { api: format!("{base}/list"), pages: base, https_only: false }, asked)
    }

    fn updater(name: &str, source: Source) -> Updater {
        let dir = std::env::temp_dir().join(format!("couchmates-updater-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        Updater { source, current: Version::new(0, 9, 0), dir: Some(dir), installable: true, ..Default::default() }
    }

    async fn finish(updater: &mut Updater) -> Status {
        let mut status = updater.status.subscribe();
        updater.check(|| {});
        let done = |s: &Status| !matches!(s, Status::Checking | Status::Downloading { .. });
        let wait = status.wait_for(done);
        tokio::time::timeout(Duration::from_secs(60), wait).await.unwrap().unwrap().clone()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn downloads_checks_and_reuses_an_update() {
        let body = vec![7u8; 700_000];
        let (source, asked) = serve("rust-v0.9.1", body.clone(), body.clone());
        let mut first = updater("good", source.clone());
        let dir = first.dir.clone().unwrap();
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("couchmates-0.8.9-setup.exe"), b"old").unwrap();
        let ready = Status::Ready { version: Version::new(0, 9, 1) };
        assert_eq!(finish(&mut first).await, ready);
        let path = dir.join("couchmates-0.9.1-setup.exe");
        assert_eq!(fs::read(&path).unwrap(), body);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        // The next launch finds the same file and doesn't download it again.
        let mut second = Updater { dir: Some(dir.clone()), ..updater("unused", source.clone()) };
        assert_eq!(finish(&mut second).await, ready);
        let paths = asked.lock().unwrap().clone();
        assert_eq!(paths, ["/list", &format!("/download/rust-v0.9.1/{ASSET}"), "/list"]);

        // A file changed after the check never runs.
        fs::write(&path, vec![8u8; body.len()]).unwrap();
        assert_eq!(second.install(false), Err(DAMAGED));
        assert!(!path.exists());
        assert_eq!(second.install(false), Ok(()));

        // Once it's installed, the leftover installer goes.
        fs::write(&path, &body).unwrap();
        let mut updated = Updater { dir: Some(dir.clone()), ..updater("unused", source.clone()) };
        updated.current = Version::new(0, 9, 1);
        assert_eq!(finish(&mut updated).await, Status::Current);
        assert!(!path.exists());

        // The portable build is told where the release is instead.
        let mut portable = Updater { installable: false, ..updater("unused", source.clone()) };
        let page = format!("{}/tag/rust-v0.9.1", source.pages);
        assert_eq!(finish(&mut portable).await, Status::Available { version: Version::new(0, 9, 1), page });
        fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn rejects_a_download_that_does_not_match() {
        let good = vec![7u8; 5000];
        for (name, sent) in [("changed", vec![8u8; 5000]), ("short", vec![7; 4000]), ("long", vec![7; 6000])] {
            let (source, _) = serve("rust-v0.9.1", good.clone(), sent);
            let mut updater = updater(name, source);
            assert_eq!(finish(&mut updater).await, Status::Failed(DAMAGED), "{name}");
            let dir = updater.dir.clone().unwrap();
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
            assert_eq!(updater.install(true), Ok(()));
            fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// The release workflow runs this from an installed copy: the real installer,
    /// served locally, is found, downloaded, checked and started. The installer
    /// must then wait for this process, which holds the running mark.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs an installed Windows build and COUCHMATES_TEST_SETUP"]
    async fn installs_a_real_update() {
        assert!(installed());
        mark_running();
        let setup = fs::read(std::env::var_os("COUCHMATES_TEST_SETUP").unwrap()).unwrap();
        let (source, _) = serve("rust-v99.0.0", setup.clone(), setup);
        let mut updater = Updater { source, ..Default::default() };
        assert_eq!(finish(&mut updater).await, Status::Ready { version: Version::new(99, 0, 0) });
        updater.install(false).unwrap();
        tokio::time::sleep(Duration::from_secs(4)).await;
        let missing = std::env::current_exe().unwrap().with_file_name("LICENSE");
        assert!(!missing.exists(), "the installer didn't wait for the app to close");
    }
}
