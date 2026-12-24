//! Account-scoped defaults. Never save media or Hub credentials with these.
use crate::{palette, voice::choices::Choices};
use serde::{Deserialize, Serialize};
#[cfg(any(windows, test))]
mod flutter;
mod pages;

/// When subtitles come on by themselves.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Subtitles {
    /// When the audio isn't in the viewer's languages.
    #[default]
    Auto,
    Always,
    Off,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct Preferences {
    /// Download new versions and install them when the app closes.
    pub auto_update: bool,
    pub smooth_motion: bool,
    pub autoplay: bool,
    pub resume: bool,
    pub volume: u8,
    pub remember_volume: bool,
    pub audio: String,
    pub subtitles: String,
    pub scale: u16,
    pub duck: u8,
    pub voice: Choices,
    pub poster_width: u16,
    pub backdrops: bool,
    pub show_bubble: bool,
    pub bubble_in_player: bool,
    /// Friends see what plays here.
    pub share_activity: bool,
    /// The last emoji picked, newest first.
    pub recent_emoji: Vec<String>,
    /// The accent colour, as 0xRRGGBB.
    pub accent: u32,
    /// Black pages, for OLED screens.
    pub black: bool,
    pub show_subtitles: Subtitles,
    /// Decode video on the graphics card.
    pub hardware: bool,
    /// Seconds the skip buttons and arrow keys jump.
    pub skip_back: u8,
    pub skip_forward: u8,
    /// Seconds until the player's controls hide.
    pub hide_after: u8,
    pub double_click: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            auto_update: true,
            smooth_motion: false,
            autoplay: true,
            resume: true,
            volume: 100,
            remember_volume: true,
            audio: String::new(),
            subtitles: String::new(),
            scale: 100,
            duck: 40,
            voice: Choices::default(),
            poster_width: 150,
            backdrops: true,
            show_bubble: true,
            bubble_in_player: true,
            share_activity: true,
            recent_emoji: Vec::new(),
            accent: palette::ACCENTS[0].1,
            black: false,
            show_subtitles: Subtitles::Auto,
            hardware: true,
            skip_back: 10,
            skip_forward: 30,
            hide_after: 3,
            double_click: true,
        }
    }
}
impl Preferences {
    pub fn normalize(&mut self) {
        self.volume = self.volume.min(100);
        self.duck = self.duck.min(100);
        self.voice.normalize();
        self.scale = self.scale.clamp(50, 250);
        self.skip_back = self.skip_back.clamp(5, 90);
        self.skip_forward = self.skip_forward.clamp(5, 90);
        self.hide_after = self.hide_after.clamp(2, 30);
        // The nearest size on offer; earlier versions had their own three.
        self.poster_width = [120, 150, 190].into_iter().min_by_key(|w| self.poster_width.abs_diff(*w)).unwrap();
        if !palette::ACCENTS.iter().any(|(_, value)| *value == self.accent) {
            self.accent = palette::ACCENTS[0].1;
        }
        for value in [&mut self.audio, &mut self.subtitles] {
            *value = value
                .split(',')
                .map(str::trim)
                .filter(|s| (2..=12).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-'))
                .take(8)
                .collect::<Vec<_>>()
                .join(",");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_and_out_of_range_values() {
        let mut p: Preferences =
            serde_json::from_str(r#"{"volume":203,"scale":2,"audio":" fr ,en,invalid!!,ja"}"#).unwrap();
        p.normalize();
        assert!(p.autoplay && p.resume);
        assert_eq!((p.volume, p.scale, p.audio.as_str()), (100, 50, "fr,en,ja"));
    }
}
