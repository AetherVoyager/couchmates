//! What a file's video, audio and subtitle tracks are called, and which ones
//! the player starts with. After the Flutter app's media_tracks.dart.
use crate::languages;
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

/// The audio and subtitle tracks that play unless others are picked. The
/// languages are the user's, in order, such as "en,ml". 0 is no subtitles.
pub fn expected(tracks: &[FileTrack], audio: &str, subtitles: &str) -> (Option<u32>, u32) {
    let of = |kind: &'static str| tracks.iter().filter(move |t| t.kind == kind);
    let spoken = |t: &FileTrack, code: &str| {
        t.language.as_deref().is_some_and(|l| !l.is_empty() && languages::short(l) == languages::short(code))
    };
    let wanted = |kind, codes: &str| {
        codes.split(',').filter(|c| !c.trim().is_empty()).find_map(|code| of(kind).find(|t| spoken(t, code)))
    };
    let sound = wanted("audio", audio).or_else(|| of("audio").find(|t| t.default)).or_else(|| of("audio").next());
    let text = wanted("subtitle", subtitles).or_else(|| of("subtitle").find(|t| t.default && !t.forced));
    (sound.map(|t| t.index), text.map_or(0, |t| t.index))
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
        assert_eq!(expected(&list, "ml,en", "en"), (Some(2), 2));
        assert_eq!(expected(&list, "", ""), (Some(1), 0));
    }
}
