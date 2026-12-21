//! Read-only import from the bundled shared_preferences_windows plugin. Its
//! JSON includes credentials and watch history. Deserialize only known fields,
//! never show parser errors or copy the raw file, and leave its .tmp file alone.
use super::{Preferences, Ui};
use serde::Deserialize;
use std::{env, fs::File, io::Read, path::Path};

const MAX_BYTES: u64 = 8 * 1024 * 1024;
const MISSING: &str = "Could not open the Windows Couchmates settings for this user.";
const INVALID: &str = "Could not verify the Flutter settings. No settings were changed.";

// See app/core/lib/src/settings/app_settings.dart. Flutter removes keys when
// reset to defaults. Preserve existing Rust choices for all absent fields.
#[derive(Default, Deserialize, PartialEq)]
#[serde(default)]
struct Flutter {
    #[serde(rename = "flutter.s.appearance.poster_size")]
    poster: Option<String>,
    #[serde(rename = "flutter.s.playback.smooth_motion")]
    smooth: Option<bool>,
    #[serde(rename = "flutter.s.playback.resume")]
    resume: Option<bool>,
    #[serde(rename = "flutter.s.playback.autoplay_next")]
    autoplay: Option<bool>,
    #[serde(rename = "flutter.s.playback.remember_volume")]
    remember_volume: Option<bool>,
    #[serde(rename = "flutter.s.playback.volume")]
    volume: Option<u8>,
    #[serde(rename = "flutter.s.playback.last_volume")]
    last: Option<i16>,
    #[serde(rename = "flutter.s.playback.audio_languages")]
    audio: Option<String>,
    #[serde(rename = "flutter.s.playback.subtitle_languages")]
    subtitles: Option<String>,
    #[serde(rename = "flutter.s.playback.subtitle_size")]
    scale: Option<u16>,
    #[serde(rename = "flutter.s.voice.duck")]
    duck: Option<u8>,
}

fn languages(value: &str) -> Result<String, &'static str> {
    let codes =
        value.split(|c: char| c == ',' || c.is_whitespace()).filter(|s| !s.is_empty()).take(9).collect::<Vec<_>>();
    if codes.len() > 8
        || codes.iter().any(|code| {
            !(2..=12).contains(&code.len())
                || code
                    .split('-')
                    .any(|part| !(2..=3).contains(&part.len()) || !part.bytes().all(|c| c.is_ascii_alphabetic()))
        })
    {
        return Err(INVALID);
    }
    Ok(codes.join(",").to_ascii_lowercase())
}

fn read(path: &Path, current: &Preferences) -> Result<Preferences, &'static str> {
    let file = File::open(path).map_err(|_| MISSING)?;
    let meta = file.metadata().map_err(|_| MISSING)?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(INVALID);
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|_| MISSING)?;
    if bytes.len() as u64 > MAX_BYTES || !matches!(bytes.iter().find(|c| !c.is_ascii_whitespace()), Some(b'{')) {
        return Err(INVALID);
    }
    let f: Flutter = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    if f == Flutter::default() {
        return Err("No compatible settings found. Flutter omits values left at their defaults.");
    }
    if !matches!(f.duck, None | Some(0 | 25 | 40 | 60 | 80))
        || !matches!(f.scale, None | Some(70 | 85 | 100 | 120 | 140 | 170))
        || !matches!(f.volume, None | Some(25 | 50 | 75 | 100))
        || !matches!(f.last, None | Some(-1..=100))
    {
        return Err(INVALID);
    }
    let mut next = current.clone();
    next.poster_width = match f.poster.as_deref() {
        Some("small") => 112,
        Some("medium") => 142,
        Some("large") => 178,
        None => current.poster_width,
        _ => return Err(INVALID),
    };
    next.smooth_motion = f.smooth.unwrap_or(current.smooth_motion);
    next.autoplay = f.autoplay.unwrap_or(current.autoplay);
    next.resume = f.resume.unwrap_or(current.resume);
    next.duck = f.duck.unwrap_or(current.duck);
    next.scale = f.scale.unwrap_or(current.scale);
    next.remember_volume = f.remember_volume.unwrap_or(current.remember_volume);
    let remembered = f.last.filter(|v| next.remember_volume && *v >= 0).map(|v| v as u8);
    next.volume = remembered.or(f.volume).unwrap_or(current.volume);
    if let Some(audio) = f.audio {
        next.audio = languages(&audio)?;
    }
    if let Some(subtitles) = f.subtitles {
        next.subtitles = languages(&subtitles)?;
    }
    Ok(next)
}

fn import(current: &mut Preferences) -> Result<&'static str, &'static str> {
    // path_provider_windows uses RoamingAppData / CompanyName / ProductName.
    // Both names are "Couchmates" in app/ui/windows/runner/Runner.rc.
    let root = env::var_os("APPDATA").filter(|p| Path::new(p).is_absolute()).ok_or(MISSING)?;
    let path = Path::new(&root).join("Couchmates/Couchmates/shared_preferences.json");
    let next = read(&path, current)?;
    if next == *current {
        return Ok("Your compatible settings already match.");
    }
    *current = next;
    Ok("Applied the available Flutter settings to this account.")
}

pub(super) fn show(ui: &mut Ui, current: &mut Preferences) {
    ui.collapsing("Import from Couchmates for Windows", |ui| {
        ui.label("Copy saved Flutter settings for this Windows user into your current Hub account. This replaces matching poster size, playback, volume, language, subtitle size and audio ducking choices.");
        ui.weak("Sign-in details, history and My list stay separate. The original file stays unchanged.");
        let id = ui.make_persistent_id("flutter-import-status");
        if ui.button("Copy settings to this account").clicked() {
            let status = import(current).unwrap_or_else(|message| message);
            ui.ctx().data_mut(|d| d.insert_temp(id, status));
        }
        if let Some(status) = ui.ctx().data(|d| d.get_temp::<&'static str>(id)) {
            ui.label(status);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn copies_only_matching_choices_and_leaves_source_intact() {
        let path = env::temp_dir().join(format!("couchmates-import-{}.json", std::process::id()));
        let fixture = br#"{"flutter.s.appearance.poster_size":"large","flutter.s.playback.resume":false,
          "flutter.s.playback.volume":75,"flutter.s.playback.last_volume":0,"flutter.s.playback.autoplay_next":false,
          "flutter.s.playback.audio_languages":"EN, ml","flutter.s.playback.subtitle_languages":"FR ja",
          "flutter.s.voice.duck":25,"flutter.token":"SECRET","flutter.s.progress":"SECRET",
          "flutter.s.playback.subtitle_size":120,"flutter.s.voice.join_muted":false}"#;
        let current = Preferences { backdrops: false, ..Default::default() };
        let mut file = File::create_new(&path).unwrap();
        file.write_all(fixture).unwrap();
        let next = read(&path, &current).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), fixture);
        assert!(!serde_json::to_string(&next).unwrap().contains("SECRET"));
        assert!(!next.backdrops && !next.resume && !next.autoplay);
        assert_eq!((next.poster_width, next.volume, next.scale, next.duck), (178, 0, 120, 25));
        assert_eq!((&*next.audio, &*next.subtitles), ("en,ml", "fr,ja"));
        std::fs::write(&path,br#"{"flutter.s.playback.volume":25,"flutter.s.playback.remember_volume":false,"flutter.s.playback.last_volume":95}"#).unwrap();
        let updated = read(&path, &next).unwrap();
        assert_eq!(updated.volume, 25);
        assert!(!updated.remember_volume);
        assert_eq!(updated.audio, next.audio);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn rejects_corrupt_oversize_and_unrelated_settings_without_leaking_contents() {
        let path = env::temp_dir().join(format!("couchmates-bad-import-{}.json", std::process::id()));
        File::create_new(&path).unwrap().set_len(MAX_BYTES + 1).unwrap();
        let current = Preferences::default();
        assert_eq!(read(&path, &current), Err(INVALID));
        for text in [
            "[]",
            "{",
            r#"{"flutter.token":"SECRET"}"#,
            r#"{"flutter.s.playback.resume":false,"flutter.s.voice.duck":99}"#,
            r#"{"flutter.s.playback.audio_languages":"https://SECRET"}"#,
            r#"{"flutter.s.playback.volume":"SECRET"}"#,
        ] {
            std::fs::write(&path, text).unwrap();
            assert!(!read(&path, &current).unwrap_err().contains("SECRET"));
        }
        std::fs::remove_file(path).unwrap();
    }
}
