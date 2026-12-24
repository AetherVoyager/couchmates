//! The settings pages, after the Flutter app's section_screens.dart and
//! voice_section.dart.
use super::{Preferences, Subtitles};
use crate::{
    cards, fonts, form, icons, palette,
    voice::{choices::VOLUMES as LOUDNESS, talk_key},
};
use eframe::egui::{
    Align2, Color32, CursorIcon, Frame, Margin, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};

const VOLUMES: [(u8, &str); 4] = [(25, "25%"), (50, "50%"), (75, "75%"), (100, "100%")];
const SIZES: [(u16, &str); 6] =
    [(70, "Smallest"), (85, "Small"), (100, "Normal"), (120, "Large"), (140, "Larger"), (170, "Largest")];

impl Preferences {
    /// Draw one settings page. True when a choice changed.
    pub fn show(&mut self, ui: &mut Ui, page: &str) -> bool {
        let before = self.clone();
        match page {
            "Appearance" => self.appearance(ui),
            "Video playback" => self.playback(ui),
            "Player controls" => self.controls(ui),
            "Voice chat" => self.voice(ui),
            "Friends" => self.friends(ui),
            "Updates" => self.updates(ui),
            _ => {}
        }
        *self != before
    }

    fn appearance(&mut self, ui: &mut Ui) {
        let themes = [(false, "Dark"), (true, "Black (for OLED screens)")];
        form::pick(ui, icons::CONTRAST, ("Theme", ""), &mut self.black, &themes);
        form::section(ui, "Accent color");
        ui.add_space(4.);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12., 12.);
            ui.add_space(4.);
            for (name, value) in palette::ACCENTS {
                let on = self.accent == value;
                let (r, hit) = ui.allocate_exact_size(vec2(40., 40.), Sense::click());
                hit.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
                let [_, red, green, blue] = value.to_be_bytes();
                let p = ui.painter();
                p.circle_filled(r.center(), 20., Color32::from_rgb(red, green, blue));
                if hit.hovered() || hit.has_focus() {
                    p.circle_stroke(r.center(), 23., Stroke::new(2., Color32::from_white_alpha(120)));
                }
                if on {
                    icons::paint(p, r.center(), 24., icons::CHECK, Color32::WHITE);
                }
                if hit.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(name).clicked() {
                    self.accent = value;
                }
            }
        });
        ui.add_space(12.);
        let sizes = [(120, "Small"), (150, "Medium"), (190, "Large")];
        form::pick(ui, icons::PHOTO_SIZE_SELECT_LARGE, ("Poster size", ""), &mut self.poster_width, &sizes);
        form::switch(ui, "Featured titles on Home", "Large artwork at the top of the home page", &mut self.backdrops);
    }

    fn playback(&mut self, ui: &mut Ui) {
        form::section(ui, "Languages");
        form::languages(ui, "Audio language", "The file's default", &mut self.audio);
        form::languages(ui, "Subtitle language", "Same as the audio languages", &mut self.subtitles);
        let when = [
            (Subtitles::Auto, "When the audio isn't in your languages"),
            (Subtitles::Always, "Always"),
            (Subtitles::Off, "Never (turn on by hand)"),
        ];
        form::pick(ui, None, ("Show subtitles", ""), &mut self.show_subtitles, &when);
        form::pick(ui, None, ("Subtitle size", ""), &mut self.scale, &SIZES);
        sample(ui, self.scale);
        form::section(ui, "Playback");
        form::switch(
            ui,
            "Resume where you left off",
            "Starts movies and episodes from where you stopped",
            &mut self.resume,
        );
        form::switch(
            ui,
            "Play the next episode",
            "When an episode ends, starts the next one. Only when you watch alone.",
            &mut self.autoplay,
        );
        form::switch(
            ui,
            "Remember the volume",
            "Starts at the volume you last left the player at",
            &mut self.remember_volume,
        );
        if !self.remember_volume {
            form::pick(ui, None, ("Starting volume", ""), &mut self.volume, &VOLUMES);
        }
        form::switch(
            ui,
            "Hardware decoding",
            "Uses the graphics card. Turn off if video stutters or shows green frames.",
            &mut self.hardware,
        );
        form::switch(
            ui,
            "Smooth motion",
            "Matches video to your screen's refresh rate so pans don't judder. Uses more of the graphics card. \
             Applies to the next video you open.",
            &mut self.smooth_motion,
        );
    }

    fn controls(&mut self, ui: &mut Ui) {
        let back = [(5, "5 seconds"), (10, "10 seconds"), (15, "15 seconds"), (30, "30 seconds")];
        form::pick(ui, None, ("Skip back", ""), &mut self.skip_back, &back);
        let forward =
            [(10, "10 seconds"), (15, "15 seconds"), (30, "30 seconds"), (60, "1 minute"), (90, "90 seconds")];
        form::pick(ui, None, ("Skip forward", ""), &mut self.skip_forward, &forward);
        let hide = [(2, "2 seconds"), (3, "3 seconds"), (5, "5 seconds"), (8, "8 seconds")];
        form::pick(ui, None, ("Hide the controls after", ""), &mut self.hide_after, &hide);
        form::switch(ui, "Double-click for full screen", "", &mut self.double_click);
        form::section(ui, "Keyboard");
        let (back, forward) = (self.skip_back, self.skip_forward);
        for (keys, what) in [
            ("Space or K", "Play or pause"),
            ("← or J", &*format!("Back {back} seconds")),
            ("→ or L", &*format!("Forward {forward} seconds")),
            ("↑ / ↓", "Volume up / down"),
            ("M", "Mute"),
            ("C", "Subtitles on or off"),
            ("F", "Full screen"),
            ("N", "Next episode"),
            ("I", "Video details"),
            ("Esc", "Leave full screen, or close the player"),
        ] {
            let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
            hit.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{keys}: {what}")));
            let p = ui.painter();
            let at = r.left_center() + vec2(16., 0.);
            p.text(at, Align2::LEFT_CENTER, keys, fonts::semibold(14.), Color32::WHITE);
            p.text(at + vec2(106., 0.), Align2::LEFT_CENTER, what, fonts::body(14.), Color32::WHITE);
        }
    }

    /// Below the microphone, which `Voice::microphone` draws.
    fn voice(&mut self, ui: &mut Ui) {
        let name = ("Everyone's voice volume", "Each person can also be set in the watch party");
        form::pick(ui, icons::RECORD_VOICE_OVER, name, &mut self.voice.volume, &LOUDNESS);
        let steps = [
            (0, "Never"),
            (25, "A little (25%)"),
            (40, "Some (40%)"),
            (60, "A lot (60%)"),
            (80, "Almost silent (80%)"),
        ];
        let name = ("Lower the movie while people talk", "");
        form::pick(ui, icons::VOLUME_DOWN, name, &mut self.duck, &steps);
        form::switch(
            ui,
            "Join voice chat muted",
            "Your microphone stays closed until you unmute",
            &mut self.voice.join_muted,
        );
        form::switch(
            ui,
            "Push-to-talk",
            "Talk only while holding a key or the mic button, so the movie from your speakers doesn't reach the others",
            &mut self.voice.push_to_talk,
        );
        if self.voice.push_to_talk {
            talk_key(ui, &mut self.voice);
        }
        ui.add_space(16.);
        let around = Margin::symmetric(16, 0);
        Frame::NONE.outer_margin(around).inner_margin(16).fill(palette::CARD).corner_radius(palette::RADIUS).show(
            ui,
            |ui| {
                ui.set_width(ui.available_width());
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
                let p = ui.painter();
                icons::paint(p, r.left_center() + vec2(12., 0.), 24., icons::BLUETOOTH_AUDIO, palette::MUTED);
                let at = r.left_center() + vec2(32., 0.);
                p.text(at, Align2::LEFT_CENTER, "Bluetooth headsets", fonts::semibold(14.), Color32::WHITE);
                ui.add_space(8.);
                let text = "Most Bluetooth headsets can't play stereo and use their microphone at the same time. When \
                            an app opens the headset's mic, Windows switches it to 'hands-free' mode, and everything, \
                            the movie included, sounds like a phone call until the mic closes.\n\nFor the best movie \
                            sound, keep the headset for listening and pick another microphone above (the laptop's or \
                            a webcam's). Or stay muted when not talking: Couchmates doesn't open the mic while you're \
                            muted. With push-to-talk it stays open, but silent, after you first talk. Newer LE Audio headsets on Windows 11 don't have this problem.";
                cards::paragraph(ui, text, fonts::body(14.), Color32::WHITE, 0, 1.43);
            },
        );
    }

    fn friends(&mut self, ui: &mut Ui) {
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
            "Others on your Hub see the title and can ask to join you. Your room code stays private. Your Hub's admin \
             can always see what's playing.",
            &mut self.share_activity,
        );
    }

    fn updates(&mut self, ui: &mut Ui) {
        #[cfg(any(windows, test))]
        super::flutter::show(ui, self);
        let note = "Your account and My list stay as they are.";
        form::Tile::new("Restore default settings").note(note).with(ui, 100., |ui| {
            if form::confirm(ui, "Restore", "Every setting on this PC goes back to its default.") {
                *self = Self { recent_emoji: std::mem::take(&mut self.recent_emoji), ..Self::default() };
            }
        });
        form::note(ui, "Your name, devices, password and sign-out are in Profile (your picture, top right).");
    }
}

/// The lower part of a picture with a subtitle at its real proportion.
fn sample(ui: &mut Ui, scale: u16) {
    let width = ui.available_width().min(560.);
    let (r, _) = ui.allocate_exact_size(vec2(width, 124.), Sense::hover());
    let r = r.shrink2(vec2(16., 8.));
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    p.rect(r, palette::RADIUS, Color32::from_rgb(58, 66, 92), Stroke::NONE, StrokeKind::Inside);
    // mpv draws subtitles 38 units tall on a picture 720 units tall.
    let size = r.width() * 9. / 16. * 38. / 720. * f32::from(scale) / 100.;
    let lay = |color| {
        let text = "Save me a seat, it's starting.".to_owned();
        let mut job = eframe::egui::text::LayoutJob::simple(text, fonts::body(size), color, r.width() - 40.);
        job.halign = eframe::egui::Align::Center;
        p.layout_job(job)
    };
    let (ink, edge) = (lay(Color32::WHITE), lay(Color32::BLACK));
    let at = pos2(r.center().x, r.bottom() - 16. - ink.size().y);
    let w = (size / 18.).max(1.);
    for (x, y) in [(-w, 0.), (w, 0.), (0., -w), (0., w), (-w, -w), (w, w), (-w, w), (w, -w)] {
        p.galley(at + vec2(x, y), edge.clone(), Color32::BLACK);
    }
    p.galley(at, ink, Color32::WHITE);
}
