//! What the user chose for voice chat. Kept with the account's preferences,
//! and named after the Flutter app's settings.
use eframe::egui::Key;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const VOLUMES: [(u16, &str); 7] =
    [(25, "25%"), (50, "50%"), (75, "75%"), (100, "100%"), (125, "125%"), (150, "150%"), (200, "200%")];
/// The loudest one person can be made, in percent.
pub const LOUDEST: u16 = 200;
/// Left of 1 on most keyboards, and used by nothing else.
const KEY: Key = Key::Backtick;

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct Choices {
    /// Device ids. Empty is the system's default.
    pub microphone: String,
    pub speakers: String,
    /// Everyone's voice, in percent.
    pub volume: u16,
    pub join_muted: bool,
    /// Talk only while a key or the mic button is held.
    pub push_to_talk: bool,
    /// The name of that key.
    pub key: String,
    /// Each person's own volume in percent, by their user id.
    pub people: BTreeMap<String, u16>,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            microphone: String::new(),
            speakers: String::new(),
            volume: 100,
            join_muted: true,
            push_to_talk: false,
            key: KEY.name().into(),
            people: BTreeMap::new(),
        }
    }
}

/// The person behind a voice identity, which is `<user id>:<device id>`.
fn person(identity: &str) -> &str {
    identity.split(':').next().unwrap_or_default()
}

impl Choices {
    pub fn normalize(&mut self) {
        self.volume = VOLUMES.iter().map(|v| v.0).min_by_key(|v| v.abs_diff(self.volume)).unwrap();
        self.key = self.talk_key().name().into();
        self.people.retain(|_, volume| *volume != 100);
        self.people.values_mut().for_each(|volume| *volume = (*volume).min(LOUDEST));
        for device in [&mut self.microphone, &mut self.speakers] {
            if device.len() > 512 {
                device.clear();
            }
        }
    }

    pub fn talk_key(&self) -> Key {
        Key::from_name(&self.key).filter(|key| !reserved(*key)).unwrap_or(KEY)
    }

    /// Someone's own volume in percent, before everyone's.
    pub fn volume_of(&self, identity: &str) -> u16 {
        self.people.get(person(identity)).copied().unwrap_or(100)
    }

    pub fn set_volume_of(&mut self, identity: &str, volume: u16) {
        if volume == 100 {
            self.people.remove(person(identity));
        } else {
            self.people.insert(person(identity).to_owned(), volume.min(LOUDEST));
        }
    }

    /// How loud to play someone. 1 is as sent.
    pub fn gain(&self, identity: &str) -> f64 {
        f64::from(self.volume_of(identity)) * f64::from(self.volume) / 10_000.
    }
}

/// Keys the player, the app or Windows already use.
pub fn reserved(key: Key) -> bool {
    use Key::*;
    matches!(
        key,
        Space | Escape | Enter | Tab | ArrowLeft | ArrowRight | ArrowUp | ArrowDown | K | J | L | M | I | N | F | C
    ) || matches!(key, F11 | SuperLeft | SuperRight | MediaPlayPause | MediaStop | MediaTrackNext | MediaTrackPrevious)
}

/// A key's name for people.
pub fn label(key: Key) -> &'static str {
    match key {
        Key::ShiftLeft => "Left Shift",
        Key::ShiftRight => "Right Shift",
        Key::ControlLeft => "Left Ctrl",
        Key::ControlRight => "Right Ctrl",
        Key::AltLeft => "Left Alt",
        Key::AltRight => "Right Alt",
        Key::SuperLeft | Key::SuperRight => "The Windows key",
        Key::CapsLock => "Caps Lock",
        Key::PageUp => "Page Up",
        Key::PageDown => "Page Down",
        Key::ArrowLeft => "Left arrow",
        Key::ArrowRight => "Right arrow",
        Key::ArrowUp => "Up arrow",
        Key::ArrowDown => "Down arrow",
        Key::IntlBackslash => "\\",
        key => key.symbol_or_name(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_person_has_a_volume_on_all_their_devices() {
        let mut choices = Choices { volume: 50, ..Default::default() };
        choices.set_volume_of("u1:laptop", 140);
        assert_eq!((choices.volume_of("u1:phone"), choices.volume_of("u2:d1")), (140, 100));
        assert!((choices.gain("u1:phone") - 0.7).abs() < 1e-9);
        assert!((choices.gain("u2:d1") - 0.5).abs() < 1e-9);
        choices.set_volume_of("u1:laptop", 0);
        assert_eq!(choices.gain("u1:phone"), 0.);
        choices.set_volume_of("u1:laptop", 100);
        assert!(choices.people.is_empty());
    }

    #[test]
    fn odd_values_fall_back() {
        let mut choices: Choices =
            serde_json::from_str(r#"{"volume":9000,"key":"Space","people":{"u1":900,"u2":100}}"#).unwrap();
        choices.normalize();
        assert_eq!((choices.volume, choices.key.as_str()), (200, "Backtick"));
        assert_eq!(choices.people, BTreeMap::from([("u1".into(), 200)]));
        assert!(choices.join_muted && !choices.push_to_talk);
    }
}
