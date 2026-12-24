//! Read-only import from the bundled shared_preferences_windows plugin. Its
//! JSON includes credentials and watch history. Deserialize only known fields,
//! never show parser errors or copy the raw file, and leave its .tmp file alone.
use super::{Preferences, Subtitles};
use crate::{buttons, form::Tile, palette};
use eframe::egui::{self, Key, Ui};
use serde::Deserialize;
use std::{collections::BTreeMap, env, fs::File, io::Read, path::Path};

const MAX_BYTES: u64 = 8 * 1024 * 1024;
const MISSING: &str = "The older Couchmates app has no settings on this PC.";
const INVALID: &str = "The older app's settings could not be read. Nothing was changed.";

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
    #[serde(rename = "flutter.s.voice.mic")]
    microphone: Option<String>,
    #[serde(rename = "flutter.s.voice.volume")]
    voices: Option<u16>,
    #[serde(rename = "flutter.s.voice.join_muted")]
    join_muted: Option<bool>,
    #[serde(rename = "flutter.s.voice.push_to_talk")]
    push_to_talk: Option<bool>,
    #[serde(rename = "flutter.s.voice.push_to_talk_key")]
    talk_key: Option<u64>,
    #[serde(rename = "flutter.s.voice.people")]
    people: Option<String>,
    #[serde(rename = "flutter.s.social.show_bubble")]
    show_bubble: Option<bool>,
    #[serde(rename = "flutter.s.social.bubble_in_player")]
    bubble_in_player: Option<bool>,
    #[serde(rename = "flutter.s.social.share_activity")]
    share_activity: Option<bool>,
    #[serde(rename = "flutter.s.appearance.accent")]
    accent: Option<u32>,
    #[serde(rename = "flutter.s.appearance.theme")]
    theme: Option<String>,
    #[serde(rename = "flutter.s.playback.subtitle_mode")]
    show_subtitles: Option<Subtitles>,
    #[serde(rename = "flutter.s.playback.hardware_decoding")]
    hardware: Option<bool>,
    #[serde(rename = "flutter.s.controls.seek_back")]
    skip_back: Option<u8>,
    #[serde(rename = "flutter.s.controls.seek_forward")]
    skip_forward: Option<u8>,
    #[serde(rename = "flutter.s.controls.hide_after")]
    hide_after: Option<u8>,
    #[serde(rename = "flutter.s.controls.double_click_fullscreen")]
    double_click: Option<bool>,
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

/// Flutter's id of a key: its character, or a number of its own for F1 to F24.
fn talk_key(id: u64) -> Option<Key> {
    const F1: u64 = 0x1_0000_0801;
    match id {
        0x21..0x7F => Key::from_name(&char::from(id as u8).to_ascii_uppercase().to_string()),
        F1..=0x1_0000_0818 => Key::from_name(&format!("F{}", id - F1 + 1)),
        _ => None,
    }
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
        return Err("The older app still has its default settings, so there is nothing to copy.");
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
        Some("small") => 120,
        Some("medium") => 150,
        Some("large") => 190,
        None => current.poster_width,
        _ => return Err(INVALID),
    };
    next.smooth_motion = f.smooth.unwrap_or(current.smooth_motion);
    next.autoplay = f.autoplay.unwrap_or(current.autoplay);
    next.resume = f.resume.unwrap_or(current.resume);
    next.duck = f.duck.unwrap_or(current.duck);
    let voice = &mut next.voice;
    voice.microphone = f.microphone.unwrap_or_else(|| voice.microphone.clone());
    voice.volume = f.voices.unwrap_or(voice.volume);
    voice.join_muted = f.join_muted.unwrap_or(voice.join_muted);
    voice.push_to_talk = f.push_to_talk.unwrap_or(voice.push_to_talk);
    if let Some(key) = f.talk_key.and_then(talk_key) {
        voice.key = key.name().into();
    }
    let people = f.people.and_then(|json| serde_json::from_str::<BTreeMap<String, f64>>(&json).ok());
    for (person, volume) in people.unwrap_or_default() {
        voice.set_volume_of(&person, (volume * 100.).round() as u16);
    }
    voice.normalize();
    next.show_bubble = f.show_bubble.unwrap_or(current.show_bubble);
    next.bubble_in_player = f.bubble_in_player.unwrap_or(current.bubble_in_player);
    next.share_activity = f.share_activity.unwrap_or(current.share_activity);
    // Flutter keeps the accent with its opacity in the highest byte.
    let accent = f.accent.map(|c| c & 0xFF_FFFF).filter(|c| palette::ACCENTS.iter().any(|a| a.1 == *c));
    next.accent = accent.unwrap_or(current.accent);
    next.black = f.theme.map_or(current.black, |t| t == "black");
    next.show_subtitles = f.show_subtitles.unwrap_or(current.show_subtitles);
    next.hardware = f.hardware.unwrap_or(current.hardware);
    next.skip_back = f.skip_back.unwrap_or(current.skip_back);
    next.skip_forward = f.skip_forward.unwrap_or(current.skip_forward);
    next.hide_after = f.hide_after.unwrap_or(current.hide_after);
    next.double_click = f.double_click.unwrap_or(current.double_click);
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
        return Ok("Your settings already match.");
    }
    *current = next;
    Ok("Settings copied.")
}

pub(super) fn show(ui: &mut Ui, current: &mut Preferences) {
    let id = egui::Id::unique("flutter-import-status");
    let status = ui.ctx().data(|d| d.get_temp::<&'static str>(id));
    let note = status.unwrap_or("Brings over your choices from the older Couchmates app on this PC.");
    Tile::new("Copy settings from the older app").note(note).with(ui, 90., |ui| {
        if buttons::outlined(ui, None, "Copy").clicked() {
            let status = import(current).unwrap_or_else(|message| message);
            ui.ctx().data_mut(|d| d.insert_temp(id, status));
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
          "flutter.s.playback.subtitle_size":120,"flutter.s.voice.join_muted":false,
          "flutter.s.voice.volume":150,"flutter.s.voice.push_to_talk":true,"flutter.s.voice.push_to_talk_key":118,
          "flutter.s.voice.mic":"{0.0.1}","flutter.s.voice.people":"{\"u7\":1.4,\"u8\":0}",
          "flutter.s.social.share_activity":false,
          "flutter.s.appearance.accent":4293200148,"flutter.s.playback.subtitle_mode":"always"}"#;
        let current = Preferences { backdrops: false, ..Default::default() };
        let mut file = File::create_new(&path).unwrap();
        file.write_all(fixture).unwrap();
        let next = read(&path, &current).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), fixture);
        assert!(!serde_json::to_string(&next).unwrap().contains("SECRET"));
        assert!(!next.backdrops && !next.resume && !next.autoplay);
        assert!(next.show_bubble && !next.share_activity);
        assert_eq!((next.accent, next.show_subtitles, next.skip_forward), (0xE50914, Subtitles::Always, 30));
        assert_eq!((next.poster_width, next.volume, next.scale, next.duck), (190, 0, 120, 25));
        let voice = &next.voice;
        assert_eq!((voice.volume, &*voice.key, &*voice.microphone), (150, "V", "{0.0.1}"));
        assert!(voice.push_to_talk && !voice.join_muted);
        assert_eq!((voice.volume_of("u7:d1"), voice.volume_of("u8"), voice.volume_of("u9")), (140, 0, 100));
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
