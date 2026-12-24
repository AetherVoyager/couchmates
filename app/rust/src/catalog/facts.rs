//! What a version of a title is, read from its stream's description the way
//! Telegram-Stremio writes it: one fact per emoji marker, such as "💾 1.5 GB".
//! Follows app/core/lib/src/stremio/stream_details.dart.
use super::*;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Facts {
    pub file: Option<String>,
    pub size: Option<String>,
    pub video: Option<String>,
    pub audio: Option<String>,
    pub language: Option<String>,
    pub bytes: Option<u64>,
}

fn size(bytes: u64) -> String {
    const MB: f64 = 1048576.;
    let mb = bytes as f64 / MB;
    if mb >= 1024. { format!("{:.1} GB", mb / 1024.) } else { format!("{mb:.0} MB") }
}

impl Facts {
    pub(super) fn parse(entry: &Value) -> Self {
        let mut facts = Self::default();
        let mut other = None;
        let hints = &entry["behaviorHints"];
        let text = field(entry, "title").or_else(|| field(entry, "description")).unwrap_or_default();
        for line in text.lines() {
            let mut marker = ' ';
            let mut words = String::new();
            for c in line.chars().chain(['\n']) {
                let known = "📁💾📦🎥🎞📺🔊🎧🌐🗣📡".contains(c);
                if !known && c != '\n' {
                    if c != '\u{fe0f}' {
                        words.push(c);
                    }
                    continue;
                }
                let value = std::mem::take(&mut words).trim().to_owned();
                let slot = match std::mem::replace(&mut marker, c) {
                    '📁' => &mut facts.file,
                    '💾' | '📦' => &mut facts.size,
                    '🎥' | '🎞' | '📺' => &mut facts.video,
                    '🔊' | '🎧' => &mut facts.audio,
                    '🌐' | '🗣' => &mut facts.language,
                    _ => &mut other,
                };
                if !value.is_empty() {
                    slot.get_or_insert(value);
                }
            }
        }
        facts.bytes = number(&entry["size_bytes"]).or_else(|| number(&hints["videoSize"])).filter(|n| *n > 0);
        if let Some(name) = field(hints, "filename") {
            facts.file.get_or_insert(name.into());
        }
        if let Some(bytes) = facts.bytes {
            facts.size.get_or_insert(size(bytes));
        }
        facts
    }

    /// What the Hub files this version's track list under.
    pub fn key(&self) -> Option<String> {
        Some(format!("f:{}:{}", self.bytes?, self.file.as_deref()?.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn telegram_descriptions_split_at_every_marker() {
        let facts = Facts::parse(&json!({
            "title": "📁 Dune.mkv\n💾 2.4 GB\n🎥 x265 🔊 AAC 5.1\n🌐 Malayalam",
            "behaviorHints": {"videoSize": 2576980378_u64, "filename": "Dune.2021.mkv"}
        }));
        assert_eq!(facts.video.as_deref(), Some("x265"));
        assert_eq!(facts.audio.as_deref(), Some("AAC 5.1"));
        assert_eq!(facts.language.as_deref(), Some("Malayalam"));
        assert_eq!(facts.size.as_deref(), Some("2.4 GB"));
        assert_eq!(facts.key().as_deref(), Some("f:2576980378:Dune.mkv"));
        let plain = Facts::parse(&json!({"title": "A file", "size_bytes": 734003200}));
        assert_eq!((plain.size.as_deref(), plain.file.as_deref()), (Some("700 MB"), None));
        assert!(plain.key().is_none());
    }
}
