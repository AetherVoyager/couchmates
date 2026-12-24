//! What a file's video, audio and subtitle tracks are called, and which ones
//! the player starts with. After the Flutter app's media_tracks.dart.
use crate::{
    languages,
    preferences::{Preferences, Subtitles},
};
use couchmates_core::api::FileTrack;

/// "Malayalam", or the track's own name or number when it has no language.
pub fn name(track: &FileTrack) -> String {
    let language = languages::name(track.language.as_deref().unwrap_or_default());
    if !language.is_empty() {
        return language;
    }
    track.name.clone().unwrap_or_else(|| {
        let kind = if track.kind == "audio" { "Track" } else { "Subtitles" };
        format!("{kind} {}", track.index)
    })
}

fn channels(track: &FileTrack) -> Option<&'static str> {
    Some(match track.channels? {
        1 => "Mono",
        2 => "Stereo",
        6 => "5.1",
        8 => "7.1",
        _ => return None,
    })
}

/// "5.1 · Forced", with the track's own name when it adds something.
pub fn detail(track: &FileTrack) -> String {
    let own = track.name.as_deref().unwrap_or_default();
    let mut parts = Vec::new();
    if !own.is_empty() && !own.eq_ignore_ascii_case(&name(track)) {
        parts.push(own);
    }
    if let Some(codec) = track.codec.as_deref().filter(|c| !own.to_uppercase().contains(&c.to_uppercase())) {
        parts.push(codec);
    }
    if track.kind == "audio" {
        parts.extend(channels(track).filter(|c| !own.contains(c)));
    }
    if track.forced {
        parts.push("Forced");
    }
    parts.join(" · ")
}

/// Both on one line, for a button that shows the choice.
pub fn describe(track: &FileTrack) -> String {
    let detail = detail(track);
    if detail.is_empty() { name(track) } else { format!("{} · {detail}", name(track)) }
}

/// "4K", "1080p" and so on.
pub fn resolution(video: &FileTrack) -> String {
    match (video.width, video.height) {
        (Some(w), Some(h)) if w >= 3800 || h >= 2100 => "4K".into(),
        (Some(w), Some(h)) if w >= 1900 || h >= 1060 => "1080p".into(),
        (Some(w), Some(h)) if w >= 1260 || h >= 700 => "720p".into(),
        (Some(_), Some(h)) => format!("{h}p"),
        _ => String::new(),
    }
}

/// What the settings say about tracks: languages in order, such as "en,ml",
/// and when subtitles come on.
#[derive(Clone, Default)]
pub struct Wishes {
    audio: Vec<String>,
    subtitles: Vec<String>,
    show: Subtitles,
}

/// A track reduced to what choosing needs. `number` counts from 1 in the file.
pub struct Known<'a> {
    pub number: i64,
    pub language: &'a str,
    pub forced: bool,
}

/// What to do about subtitles.
#[derive(Debug, PartialEq)]
pub enum Text {
    /// Leave the file's own choice.
    Own,
    None,
    Track(i64),
}

impl Wishes {
    pub fn new(preferences: &Preferences) -> Self {
        let split = |codes: &str| codes.split(',').filter(|c| !c.trim().is_empty()).map(languages::short).collect();
        Self {
            audio: split(&preferences.audio),
            subtitles: split(&preferences.subtitles),
            show: preferences.show_subtitles,
        }
    }

    /// The first audio track in the earliest preferred language.
    pub fn sound(&self, tracks: &[Known]) -> Option<i64> {
        let spoken = |code: &String| tracks.iter().find(|t| languages::short(t.language) == *code);
        self.audio.iter().find_map(spoken).map(|t| t.number)
    }

    /// The subtitles for the language that will be heard.
    pub fn text(&self, tracks: &[Known], heard: &str) -> Text {
        if self.show == Subtitles::Off {
            return Text::None;
        }
        if tracks.is_empty() {
            return Text::Own;
        }
        let wanted = if self.subtitles.is_empty() { &self.audio } else { &self.subtitles };
        // Full subtitles before the ones that only cover foreign speech.
        let of = |code: &String| {
            let mut found: Vec<_> = tracks.iter().filter(|t| languages::short(t.language) == *code).collect();
            found.sort_by_key(|t| t.forced);
            found.first().map(|t| t.number)
        };
        let best = wanted.iter().find_map(of).map_or(Text::Own, Text::Track);
        if self.show == Subtitles::Always {
            return best;
        }
        let heard = languages::short(heard);
        let any = !self.audio.is_empty() || !self.subtitles.is_empty();
        if any && !heard.is_empty() && !self.audio.contains(&heard) && !self.subtitles.contains(&heard) {
            return best;
        }
        // The audio is understood, so only what covers its foreign speech.
        let forced = tracks.iter().find(|t| t.forced && (heard.is_empty() || languages::short(t.language) == heard));
        forced.map_or(Text::None, |t| Text::Track(t.number))
    }
}

/// The audio and subtitle tracks that play unless others are picked, for the
/// title page. 0 is no subtitles.
pub fn expected<'a>(tracks: &'a [FileTrack], wishes: &Wishes) -> (Option<u32>, u32) {
    let of = |kind: &'static str| tracks.iter().filter(move |t| t.kind == kind);
    let known = |kind| {
        let language = |t: &'a FileTrack| t.language.as_deref().unwrap_or_default();
        of(kind)
            .map(|t| Known { number: i64::from(t.index), language: language(t), forced: t.forced })
            .collect::<Vec<_>>()
    };
    let sound = wishes
        .sound(&known("audio"))
        .and_then(|n| of("audio").find(|t| i64::from(t.index) == n))
        .or_else(|| of("audio").find(|t| t.default))
        .or_else(|| of("audio").next());
    let heard = sound.and_then(|t| t.language.as_deref()).unwrap_or_default();
    let text = match wishes.text(&known("subtitle"), heard) {
        Text::Track(n) => n as u32,
        Text::None => 0,
        Text::Own => of("subtitle").find(|t| t.default && !t.forced).map_or(0, |t| t.index),
    };
    (sound.map(|t| t.index), text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(kind: &str, index: u32, language: &str) -> FileTrack {
        serde_json::from_value(serde_json::json!({"kind": kind, "index": index, "language": language})).unwrap()
    }

    #[test]
    fn names_and_first_choice() {
        let mut list = vec![
            track("audio", 1, "eng"),
            track("audio", 2, "mal"),
            track("subtitle", 1, ""),
            track("subtitle", 2, "en"),
        ];
        list[1].codec = Some("E-AC3".into());
        list[1].channels = Some(6);
        assert_eq!(describe(&list[1]), "Malayalam · E-AC3 · 5.1");
        assert_eq!(name(&list[2]), "Subtitles 1");
        let wishes = |audio: &str, subtitles: &str, show_subtitles| {
            let own = Preferences { audio: audio.into(), subtitles: subtitles.into(), ..Default::default() };
            Wishes::new(&Preferences { show_subtitles, ..own })
        };
        use Subtitles::*;
        assert_eq!(expected(&list, &wishes("ml,en", "en", Auto)), (Some(2), 0));
        assert_eq!(expected(&list, &wishes("ml,en", "en", Always)), (Some(2), 2));
        assert_eq!(expected(&list, &wishes("", "", Auto)), (Some(1), 0));
        assert_eq!(expected(&list, &wishes("ta", "", Auto)), (Some(1), 0));
        list[0].language = Some("ja".into());
        assert_eq!(expected(&list, &wishes("en", "", Auto)), (Some(1), 2));
        assert_eq!(expected(&list, &wishes("en", "", Off)), (Some(1), 0));
    }
}
