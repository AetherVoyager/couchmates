//! Account-scoped defaults. Never save media or Hub credentials with these.
use crate::{form, languages, palette};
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
            poster_width: 150,
            backdrops: true,
            show_bubble: true,
            bubble_in_player: true,
            share_activity: true,
            recent_emoji: Vec::new(),
            accent: palette::ACCENTS[0].1,
            black: false,
        }
    }
}
impl Preferences {
    pub fn normalize(&mut self) {
        self.volume = self.volume.min(100);
        self.duck = self.duck.min(100);
        self.scale = self.scale.clamp(50, 250);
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
    /// Draw one settings page. True when a choice changed.
    pub fn show(&mut self, ui: &mut Ui, page: &str) -> bool {
        let before = self.clone();
        match page {
            "Appearance" => {
                form::switch(
                    ui,
                    "Featured titles on Home",
                    "Large artwork at the top of the home page.",
                    &mut self.backdrops,
                );
                form::row(ui, "Poster size", "", |ui| {
                    form::choices(ui, &mut self.poster_width, &[(120, "Small"), (150, "Medium"), (190, "Large")]);
                });
            }
            "Playback" => {
                form::switch(ui, "Resume where you left off", "", &mut self.resume);
                form::switch(ui, "Play the next episode", "Only when you watch alone.", &mut self.autoplay);
                form::switch(
                    ui,
                    "Smooth motion",
                    "Makes camera pans less jerky. Uses more graphics power and applies to the next video you open.",
                    &mut self.smooth_motion,
                );
                form::switch(
                    ui,
                    "Remember volume",
                    "Start each video at the volume you last used.",
                    &mut self.remember_volume,
                );
                if !self.remember_volume {
                    form::row(ui, "Starting volume", "", |ui| {
                        form::percent(ui, &mut self.volume, 0..=100, "Starting volume");
                    });
                }
            }
            "Subtitles and audio" => {
                languages_row(ui, "Subtitle languages", &mut self.subtitles);
                languages_row(ui, "Audio languages", &mut self.audio);
                form::row(ui, "Subtitle size", "", |ui| {
                    form::percent(ui, &mut self.scale, 50..=250, "Subtitle size");
                });
                ui.add_space(16.);
                sample(ui, self.scale);
            }
            "Voice chat" => {
                form::row(ui, "Lower the movie when friends talk", "At 0% the movie keeps its volume.", |ui| {
                    form::percent(ui, &mut self.duck, 0..=100, "Lower the movie when friends talk");
                });
            }
            "Friends" => {
                form::switch(
                    ui,
                    "Show the who's-watching bubble",
                    "In the bottom-right corner. When it is hidden, requests to join still pop up.",
                    &mut self.show_bubble,
                );
                form::switch(
                    ui,
                    "Show it in the player too",
                    "Only while the player controls are showing.",
                    &mut self.bubble_in_player,
                );
                form::switch(
                    ui,
                    "Share what I'm watching",
                    "Others on your Hub see the title and can ask to join you. Your room code stays private. \
                     Your Hub's admin can always see what's playing.",
                    &mut self.share_activity,
                );
            }
            "About" => {
                #[cfg(any(windows, test))]
                flutter::show(ui, self);
                form::row(ui, "Restore default settings", "Your account and My list stay as they are.", |ui| {
                    if form::confirm(ui, "Restore", "Every setting on this PC goes back to its default.") {
                        *self = Self::default();
                    }
                });
            }
            _ => {}
        }
        *self != before
    }
}

/// Preferred languages in order, by name. Saved as codes such as "en,ml".
fn languages_row(ui: &mut Ui, label: &str, codes: &mut String) {
    let mut list: Vec<String> = codes.split(',').filter(|c| !c.is_empty()).map(str::to_owned).collect();
    let note = if list.is_empty() { "Uses each video's own choice." } else { "The first one a video has is used." };
    ui.push_id(label, |ui| {
        ui.add_space(14.);
        ui.label(egui::RichText::new(label).size(16.).color(egui::Color32::WHITE));
        ui.add_space(3.);
        form::hint(ui, note);
        ui.add_space(10.);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8., 8.);
            let mut gone = None;
            for (i, code) in list.iter().enumerate() {
                let name = languages::name(code);
                let name = if name.is_empty() { code.to_uppercase() } else { name };
                let chip = egui::Button::new(format!("{name}  ×")).min_size(egui::vec2(0., 36.));
                if ui.add(chip).on_hover_text(format!("Remove {name}")).clicked() {
                    gone = Some(i);
                }
            }
            if let Some(i) = gone {
                list.remove(i);
            }
            if list.len() < 8 {
                let add = ui.add(
                    egui::Button::new(egui::RichText::new("+ Add language").color(palette::ACCENT))
                        .frame(false)
                        .min_size(egui::vec2(0., 36.)),
                );
                egui::Popup::menu(&add).show(|ui| {
                    ui.set_width(210.);
                    egui::ScrollArea::vertical().max_height(300.).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        for (code, name) in languages::all() {
                            if !list.iter().any(|c| languages::short(c) == code) && form::entry(ui, name, false, 200.) {
                                list.push(code.into());
                                ui.close();
                            }
                        }
                    });
                });
            }
        });
        ui.add_space(14.);
        let (end, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.), egui::Sense::hover());
        ui.painter().hline(end.x_range(), end.center().y, (1., palette::OUTLINE));
    });
    let next = list.join(",");
    if next != *codes {
        *codes = next;
    }
}

/// The lower part of a picture with a subtitle at its real proportion.
fn sample(ui: &mut Ui, scale: u16) {
    let width = ui.available_width();
    let (r, _) = ui.allocate_exact_size(egui::vec2(width, 170.), egui::Sense::hover());
    let p = ui.painter().with_clip_rect(r);
    p.rect_filled(r, palette::RADIUS, egui::Color32::from_rgb(58, 66, 92));
    // mpv draws subtitles 38 units tall on a picture 720 units tall.
    let size = width * 9. / 16. * 38. / 720. * f32::from(scale) / 100.;
    let lay = |color| {
        let mut job = egui::text::LayoutJob::simple(
            "Save me a seat, it's starting.".into(),
            egui::FontId::proportional(size),
            color,
            width - 40.,
        );
        job.halign = egui::Align::Center;
        p.layout_job(job)
    };
    let (ink, edge) = (lay(egui::Color32::WHITE), lay(egui::Color32::BLACK));
    let at = egui::pos2(r.center().x, r.bottom() - 16. - ink.size().y);
    let w = (size / 18.).max(1.);
    for (x, y) in [(-w, 0.), (w, 0.), (0., -w), (0., w), (-w, -w), (w, w), (-w, w), (w, -w)] {
        p.galley(at + egui::vec2(x, y), edge.clone(), egui::Color32::BLACK);
    }
    p.galley(at, ink, egui::Color32::WHITE);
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
