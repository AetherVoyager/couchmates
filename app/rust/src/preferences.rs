//! Account-scoped defaults. Never save media or Hub credentials with these.
use eframe::egui::{self, Ui};
use serde::{Deserialize, Serialize};
#[cfg(any(windows, test))]
mod flutter;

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
    pub poster_width: u16,
    pub backdrops: bool,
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
            poster_width: 142,
            backdrops: true,
        }
    }
}
impl Preferences {
    pub fn normalize(&mut self) {
        self.volume = self.volume.min(100);
        self.duck = self.duck.min(100);
        self.scale = self.scale.clamp(50, 250);
        self.poster_width = self.poster_width.clamp(108, 190);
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
    pub fn show(&mut self, ui: &mut Ui) -> bool {
        let before = self.clone();
        ui.heading("Settings");
        ui.weak("Saved on this device for your Hub account.");
        for (section, heading) in
            ["Library", "Playback", "Languages and subtitles", "Voice chat"].into_iter().enumerate()
        {
            ui.add_space(12.);
            ui.separator();
            ui.label(egui::RichText::new(heading).size(20.).strong());
            match section {
                0 => {
                    ui.checkbox(&mut self.backdrops, "Show featured artwork");
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Poster size");
                        for (w, label) in [(112, "Small"), (142, "Medium"), (178, "Large")] {
                            ui.selectable_value(&mut self.poster_width, w, label);
                        }
                    });
                }
                1 => {
                    ui.checkbox(&mut self.smooth_motion, "Smooth motion for new videos on OpenGL");
                    ui.checkbox(&mut self.resume, "Resume unfinished titles");
                    ui.checkbox(&mut self.autoplay, "Play the next episode automatically when watching alone");
                    ui.checkbox(&mut self.remember_volume, "Remember the last playback volume");
                    ui.add(egui::Slider::new(&mut self.volume, 0..=100).text("Starting volume").suffix("%"));
                }
                2 => {
                    ui.weak(
                        "Enter preferred language codes in order, such as en,ml. Leave blank to use the file defaults.",
                    );
                    for (label, field) in [("Audio", &mut self.audio), ("Subtitles", &mut self.subtitles)] {
                        ui.horizontal_wrapped(|ui| {
                            let id = ui.label(label).id;
                            ui.add(egui::TextEdit::singleline(field).char_limit(80)).labelled_by(id);
                        });
                    }
                    ui.add(egui::Slider::new(&mut self.scale, 50..=250).text("Subtitle size").suffix("%"));
                }
                _ => {
                    ui.add(
                        egui::Slider::new(&mut self.duck, 0..=100)
                            .text("Lower movie audio while others speak")
                            .suffix("%"),
                    );
                }
            }
        }
        ui.add_space(12.);
        #[cfg(any(windows, test))]
        flutter::show(ui, self);
        if ui.button("Restore defaults").clicked() {
            *self = Self::default();
        }
        *self != before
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
