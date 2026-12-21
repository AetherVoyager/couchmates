//! The existing Hub "windows" feed points at Flutter. Only offer official
//! stable releases with the Rust installer, using a separate anonymous client.
use eframe::egui;
use semver::Version;
use serde::Deserialize;
use std::time::Duration;
use tokio::sync::oneshot;

const ASSET: &str = "couchmates-rust-windows-setup.exe";
const API: &str = "https://api.github.com/repos/AetherVoyager/couchmates/releases/latest";
const RELEASES: &str = "https://github.com/AetherVoyager/couchmates/releases";
const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    browser_download_url: String,
}
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

fn newer(data: &[u8], current: &str) -> Result<Option<String>, ()> {
    let release: Release = serde_json::from_slice(data).map_err(|_| ())?;
    let tag = release.tag_name;
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(&tag)).map_err(|_| ())?;
    if release.draft
        || release.prerelease
        || !version.pre.is_empty()
        || !version.build.is_empty()
        || version <= Version::parse(current).map_err(|_| ())?
    {
        return Ok(None);
    }
    let url = format!("{RELEASES}/download/{tag}/{ASSET}");
    Ok(release
        .assets
        .iter()
        .any(|a| a.name == ASSET && a.state == "uploaded" && a.size > 0 && a.browser_download_url == url)
        .then_some(tag))
}

async fn check() -> Result<Option<String>, ()> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("Couchmates/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| ())?;
    let mut response = client.get(API).send().await.map_err(|_| ())?;
    if !response.status().is_success() {
        return Err(());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ())? {
        if chunk.len() > 1024 * 1024 - bytes.len() {
            return Err(());
        }
        bytes.extend_from_slice(&chunk);
    }
    newer(&bytes, CURRENT)
}

#[derive(Default)]
pub struct Updates {
    pending: Option<oneshot::Receiver<Result<Option<String>, ()>>>,
    result: Option<Result<Option<String>, ()>>,
    dismissed: bool,
}
impl Updates {
    pub fn start(&mut self, ctx: &egui::Context) {
        let (tx, rx) = oneshot::channel();
        self.pending = Some(rx);
        self.result = None;
        self.dismissed = false;
        let ctx = ctx.clone();
        tokio::spawn(async move {
            if tx.send(check().await).is_ok() {
                ctx.request_repaint();
            }
        });
    }
    pub fn banner(&mut self, ui: &mut egui::Ui, settings: bool) {
        if let Some(rx) = &mut self.pending {
            self.result = Some(match rx.try_recv() {
                Err(oneshot::error::TryRecvError::Empty) => return,
                Err(_) => Err(()),
                Ok(r) => r,
            });
            self.pending = None;
        }
        if let Some(Ok(Some(tag))) = &self.result
            && !self.dismissed
            && !settings
        {
            ui.horizontal_wrapped(|ui| {
                ui.hyperlink_to(format!("Couchmates {tag} for Windows is available"), format!("{RELEASES}/tag/{tag}"));
                if ui.button("Later").clicked() {
                    self.dismissed = true;
                }
            });
        }
    }
    pub fn settings(&mut self, ui: &mut egui::Ui, automatic: &mut bool) -> bool {
        ui.separator();
        ui.heading("Updates");
        ui.weak(format!("Rust preview {CURRENT} · Windows x64"));
        let changed = ui.checkbox(automatic, "Check GitHub for updates at sign-in").changed();
        if ui.add_enabled(self.pending.is_none(), egui::Button::new("Check now")).clicked() || (changed && *automatic) {
            self.start(ui.ctx());
        }
        if self.pending.is_some() {
            ui.spinner();
        }
        match &self.result {
            Some(Ok(Some(tag))) => {
                ui.hyperlink_to(format!("Download {tag} for Windows"), format!("{RELEASES}/download/{tag}/{ASSET}"));
            }
            Some(Ok(None)) => {
                ui.weak("No newer stable Rust installer in the latest release.");
            }
            Some(Err(())) => {
                ui.weak("Couldn’t check GitHub releases. Try again later.");
            }
            None => {}
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_official_newer_stable_rust_installers() {
        let mut release = serde_json::json!({"draft":false,"prerelease":false,"tag_name":"v1.0.0",
        "assets":[{"name":ASSET,"state":"uploaded","size":400,"browser_download_url":format!("{RELEASES}/download/v1.0.0/{ASSET}")}]});
        let read = |r: &serde_json::Value, v: &str| newer(r.to_string().as_bytes(), v).unwrap();
        assert_eq!(read(&release, "0.8.4-dev"), Some("v1.0.0".into()));
        assert_eq!(read(&release, "1.0.0"), None);
        for key in ["draft", "prerelease"] {
            release[key] = true.into();
            assert_eq!(read(&release, "0.8.4"), None);
            release[key] = false.into();
        }
        release["assets"][0]["browser_download_url"] = "https://example.org/setup.exe".into();
        assert_eq!(read(&release, "0.8.4"), None);
        release["assets"][0]["name"] = "couchmates-windows-setup.exe".into();
        assert_eq!(read(&release, "0.8.4"), None);
        assert!(newer(b"invalid", "0.8.4").is_err());
    }
}
