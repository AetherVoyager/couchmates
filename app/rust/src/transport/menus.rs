//! The player's menus. The first page of each holds only the everyday choices,
//! one plain row each. Everything rarer sits one step further in.
use super::*;
use crate::{languages, player::Entry};

const ROW: f32 = 40.;
const WIDTH: f32 = 340.;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Menu {
    Subtitles,
    FindSubtitles,
    SubtitleLook,
    Audio,
    AudioTiming,
    Settings,
    Speed,
    Picture,
    Sleep,
    Chapters,
    Output,
    Advanced,
}

impl Menu {
    fn title(self) -> &'static str {
        match self {
            Self::Subtitles => "Subtitles",
            Self::FindSubtitles => "Find subtitles",
            Self::SubtitleLook => "Subtitle timing and size",
            Self::Audio => "Audio",
            Self::AudioTiming => "Audio timing",
            Self::Settings => "Settings",
            Self::Speed => "Speed",
            Self::Picture => "Picture",
            Self::Sleep => "Sleep timer",
            Self::Chapters => "Chapters",
            Self::Output => "Play sound on",
            Self::Advanced => "Advanced",
        }
    }

    /// The page its back arrow returns to.
    fn parent(self) -> Option<Self> {
        match self {
            Self::Subtitles | Self::Audio | Self::Settings => None,
            Self::FindSubtitles | Self::SubtitleLook => Some(Self::Subtitles),
            Self::AudioTiming => Some(Self::Audio),
            _ => Some(Self::Settings),
        }
    }

    /// The button on the control bar that this page belongs to.
    pub(super) fn root(self) -> Self {
        self.parent().unwrap_or(self)
    }
}

pub(crate) enum Mark<'a> {
    /// One of several choices, ticked when it is the current one.
    Choice(bool),
    /// Opens another page, showing the current value.
    Page(&'a str),
    Switch(bool),
    /// Does something, with a short note on the right.
    Act(&'a str),
}

/// One full-width line of a menu.
pub(crate) fn row(ui: &mut Ui, label: &str, mark: Mark) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    response.widget_info(|| match mark {
        Mark::Choice(on) => egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), on, label),
        Mark::Switch(on) => egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), on, label),
        Mark::Page(value) | Mark::Act(value) => {
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), format!("{label} {value}"))
        }
    });
    let p = ui.painter().clone();
    if response.hovered() || response.has_focus() {
        p.rect_filled(r, palette::RADIUS, palette::RAISED);
    }
    let y = r.center().y;
    let line = |a: egui::Pos2, b: egui::Pos2, color| p.line_segment([a, b], (2., color));
    let (mut left, mut right, mut color) = (r.left() + 12., r.right() - 12., WHITE);
    let mut note = "";
    match mark {
        Mark::Choice(on) => {
            if on {
                color = GOLD;
                line(pos2(left, y), pos2(left + 4., y + 5.), GOLD);
                line(pos2(left + 4., y + 5.), pos2(left + 13., y - 5.), GOLD);
            }
            left += 26.;
        }
        Mark::Page(value) => {
            line(pos2(right - 6., y - 5.), pos2(right - 1., y), palette::MUTED);
            line(pos2(right - 1., y), pos2(right - 6., y + 5.), palette::MUTED);
            right -= 16.;
            note = value;
        }
        Mark::Switch(on) => {
            let track = Rect::from_min_max(pos2(right - 36., y - 10.), pos2(right, y + 10.));
            p.rect_filled(track, 10, if on { GOLD } else { palette::FAINT });
            p.circle_filled(pos2(if on { right - 10. } else { right - 26. }, y), 7., WHITE);
            right -= 46.;
        }
        Mark::Act(value) => note = value,
    }
    let text = |text: &str, size, color, width: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.into(), FontId::proportional(size), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.));
        p.layout_job(job)
    };
    if !note.is_empty() {
        let galley = text(note, 14., palette::MUTED, (right - left) * 0.55);
        right -= galley.size().x;
        p.galley(pos2(right, y - galley.size().y / 2.), galley, WHITE);
        right -= 10.;
    }
    let galley = text(label, 15., color, right - left);
    let cut = galley.elided;
    p.galley(pos2(left, y - galley.size().y / 2.), galley, WHITE);
    let clicked = response.clicked();
    if cut {
        response.on_hover_text(label);
    }
    clicked
}

/// A value with a button on either side. Gives back -1, 1, or 0 to reset.
fn step(ui: &mut Ui, name: &str, value: &str, buttons: [&str; 2], changed: bool) -> Option<i32> {
    let mut result = None;
    ui.add_space(8.);
    ui.horizontal(|ui| {
        ui.add_space(12.);
        ui.label(RichText::new(name).color(WHITE));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(12.);
            ui.label(RichText::new(value).color(if changed { GOLD } else { palette::MUTED }));
        });
    });
    ui.add_space(4.);
    ui.horizontal(|ui| {
        ui.add_space(12.);
        for (label, way) in [(buttons[0], -1), (buttons[1], 1)] {
            if ui.add(Button::new(label).min_size(vec2(104., 34.))).clicked() {
                result = Some(way);
            }
        }
        if changed && ui.add(Button::new("Reset").frame(false).min_size(vec2(60., 34.))).clicked() {
            result = Some(0);
        }
    });
    ui.add_space(4.);
    result
}

fn stepped(value: f64, way: i32, by: f64, range: std::ops::RangeInclusive<f64>, reset: f64) -> f64 {
    let value = if way == 0 { reset } else { value + by * f64::from(way) };
    (value.clamp(*range.start(), *range.end()) * 1000.).round() / 1000.
}

fn hint(ui: &mut Ui, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.add_space(12.);
        ui.label(RichText::new(text).size(13.5).color(palette::MUTED));
    });
}

fn timing(delay: f64) -> String {
    if delay.abs() < 0.001 {
        "Normal".into()
    } else {
        format!("{:.1} s {}", delay.abs(), if delay < 0. { "earlier" } else { "later" })
    }
}

fn speed_name(speed: f64) -> String {
    if (speed - 1.).abs() < 0.001 {
        "Normal".into()
    } else {
        format!("{speed:.2}").trim_end_matches('0').trim_end_matches('.').to_owned() + "×"
    }
}

/// Plain names for the tracks of one kind, such as "English" or
/// "Hindi · 5.1", as (id, name, selected).
pub(super) fn tracks(all: &[Entry], kind: &str) -> Vec<(i64, String, bool)> {
    let mut found: Vec<(i64, String, bool)> = Vec::new();
    for track in all.iter().filter(|t| t.kind == kind) {
        let language = languages::name(&track.lang);
        let title = track.title.trim();
        let mut name = if language.is_empty() || title.to_lowercase().contains(&language.to_lowercase()) {
            title.to_owned()
        } else if title.is_empty() {
            language
        } else {
            format!("{language} · {title}")
        };
        if name.is_empty() {
            name = if kind == "sub" { "Subtitles" } else { "Audio" }.into();
        }
        if track.forced && !name.to_lowercase().contains("forced") {
            name += " · foreign parts only";
        }
        if let Some(sound) = match track.channels {
            1 => Some("Mono"),
            2 => Some("Stereo"),
            6 => Some("5.1"),
            8 => Some("7.1"),
            _ => None,
        } && !name.to_lowercase().contains(&sound.to_lowercase())
        {
            name = format!("{name} · {sound}");
        }
        let same = found.iter().filter(|(_, n, _)| *n == name || n.starts_with(&format!("{name} ("))).count();
        if same > 0 {
            name = format!("{name} ({})", same + 1);
        }
        found.push((track.id, name, track.selected));
    }
    found
}

pub(super) fn show(
    ui: &Ui,
    p: &mut Player,
    state: &mut Overlay,
    area: Rect,
    hub: &Hub,
    request: &SubtitleSearchRequest,
    autoplay: &mut bool,
) {
    let Some(which) = state.menu else { return };
    let height = (area.height() - 230.).max(150.);
    egui::Area::new(egui::Id::unique(("player-menu", which as u8)))
        .order(egui::Order::Foreground)
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(pos2(area.right() - 18., area.bottom() - 104.))
        .constrain_to(area)
        .show(ui.ctx(), |menu| {
            menu.set_style(ui.style().clone());
            // Buttons and fields must stand out from the menu's own card.
            menu.visuals_mut().widgets.inactive.weak_bg_fill = palette::RAISED;
            egui::Frame::NONE
                .fill(palette::CARD)
                .stroke((1., palette::OUTLINE))
                .corner_radius(palette::RADIUS + 4)
                .inner_margin(8)
                .show(menu, |ui| {
                    ui.set_width(WIDTH);
                    ui.spacing_mut().item_spacing = vec2(6., 0.);
                    let header = egui::Layout::left_to_right(egui::Align::Center);
                    ui.allocate_ui_with_layout(vec2(WIDTH, 42.), header, |ui| {
                        if let Some(parent) = which.parent() {
                            if Icon::Previous.button(ui, false, &mut state.focused) {
                                state.menu = Some(parent);
                            }
                        } else {
                            ui.add_space(12.);
                        }
                        ui.label(RichText::new(which.title()).size(18.).strong().color(WHITE));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if Icon::Close.button(ui, false, &mut state.focused) {
                                state.menu = None;
                            }
                        });
                    });
                    ui.add_space(4.);
                    egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height).show(ui, |ui| {
                        page(ui, which, p, state, hub, request, autoplay);
                    });
                });
        });
}

fn page(
    ui: &mut Ui,
    which: Menu,
    p: &mut Player,
    state: &mut Overlay,
    hub: &Hub,
    request: &SubtitleSearchRequest,
    autoplay: &mut bool,
) {
    match which {
        Menu::Subtitles => {
            let choices = tracks(&p.controls.tracks, "sub");
            if row(ui, "Off", Mark::Choice(!choices.iter().any(|t| t.2))) {
                p.set(c"sid", "no");
                state.say("Subtitles off");
                state.menu = None;
            }
            for (id, name, on) in choices {
                if row(ui, &name, Mark::Choice(on)) {
                    p.set(c"sid", id);
                    state.say(format!("Subtitles: {name}"));
                    state.menu = None;
                }
            }
            ui.separator();
            if row(ui, "Find more online", Mark::Page("")) {
                state.menu = Some(Menu::FindSubtitles);
            }
            if row(ui, "Timing and size", Mark::Page("")) {
                state.menu = Some(Menu::SubtitleLook);
            }
        }
        Menu::FindSubtitles => p.subtitles.panel(ui, hub, request),
        Menu::SubtitleLook => {
            let delay = p.controls.sub_delay;
            if let Some(way) = step(ui, "Timing", &timing(delay), ["Earlier", "Later"], delay.abs() > 0.001) {
                p.set(c"sub-delay", stepped(delay, way, 0.1, -60.0..=60., 0.));
            }
            let scale = p.controls.sub_scale;
            let percent = format!("{:.0}%", scale * 100.);
            if let Some(way) = step(ui, "Size", &percent, ["Smaller", "Bigger"], (scale - 1.).abs() > 0.001) {
                p.set(c"sub-scale", stepped(scale, way, 0.1, 0.5..=2.5, 1.));
            }
            let pos = 100. - state.sub_raise;
            let place = if pos >= 100. { "Bottom".into() } else { format!("{:.0}% up", 100. - pos) };
            if let Some(way) = step(ui, "Position", &place, ["Lower", "Higher"], pos < 100.) {
                state.sub_raise = 100. - stepped(pos, -way, 5., 0.0..=100., 100.);
            }
        }
        Menu::Audio => {
            let choices = tracks(&p.controls.tracks, "audio");
            if choices.is_empty() {
                hint(ui, "This video has no sound.");
            }
            for (id, name, on) in choices {
                if row(ui, &name, Mark::Choice(on)) {
                    p.set(c"aid", id);
                    state.say(format!("Audio: {name}"));
                    state.menu = None;
                }
            }
            ui.separator();
            if row(ui, "Timing", Mark::Page(&timing(p.controls.audio_delay))) {
                state.menu = Some(Menu::AudioTiming);
            }
        }
        Menu::AudioTiming => {
            let delay = p.controls.audio_delay;
            if let Some(way) = step(ui, "Sound plays", &timing(delay), ["Earlier", "Later"], delay.abs() > 0.001) {
                p.set(c"audio-delay", stepped(delay, way, 0.1, -10.0..=10., 0.));
            }
        }
        Menu::Settings => {
            let left = state.timer.map(|t| clock(t.saturating_duration_since(Instant::now()).as_secs_f64().ceil()));
            let device = p.controls.audio_devices.iter().find(|d| d.device == p.controls.audio_device);
            let picture = if p.controls.fill > 0. { "Fill screen" } else { "Whole picture" };
            for (label, value, page) in [
                ("Speed", speed_name(p.speed()).as_str(), Menu::Speed),
                ("Picture", picture, Menu::Picture),
                ("Chapters", "", Menu::Chapters),
                ("Play sound on", device.map_or("Default", device_name), Menu::Output),
                ("Sleep timer", left.as_deref().unwrap_or("Off"), Menu::Sleep),
            ] {
                if page == Menu::Chapters && p.controls.chapters.is_empty() {
                    continue;
                }
                if row(ui, label, Mark::Page(value)) {
                    state.menu = Some(page);
                }
            }
            if state.next && row(ui, "Autoplay next episode", Mark::Switch(*autoplay)) {
                *autoplay = !*autoplay;
            }
            if row(ui, "Advanced", Mark::Page("")) {
                state.menu = Some(Menu::Advanced);
            }
        }
        Menu::Speed => {
            for speed in [0.5, 0.75, 1., 1.25, 1.5, 2.] {
                if row(ui, &speed_name(speed), Mark::Choice((p.speed() - speed).abs() < 0.001)) {
                    p.set_speed(speed);
                    state.menu = which.parent();
                }
            }
        }
        Menu::Picture => {
            for (label, fill) in [("Whole picture", false), ("Fill screen (cuts the edges)", true)] {
                if row(ui, label, Mark::Choice((p.controls.fill > 0.) == fill)) {
                    p.set(c"panscan", u8::from(fill));
                    p.set(c"video-zoom", 0);
                }
            }
            let zoom = 100. * p.controls.zoom.exp2();
            if let Some(way) =
                step(ui, "Zoom", &format!("{zoom:.0}%"), ["Zoom out", "Zoom in"], (zoom - 100.).abs() > 0.5)
            {
                p.set(c"video-zoom", (stepped(zoom, way, 5., 50.0..=200., 100.) / 100.).log2());
            }
        }
        Menu::Sleep => {
            if row(ui, "Off", Mark::Choice(state.timer.is_none())) {
                state.timer = None;
                state.menu = which.parent();
            }
            for minutes in [15, 30, 45, 60, 90] {
                if row(ui, &format!("{minutes} minutes"), Mark::Choice(false)) {
                    state.timer = Some(Instant::now() + Duration::from_secs(minutes * 60));
                    state.menu = which.parent();
                }
            }
        }
        Menu::Chapters => {
            let position = p.position().unwrap_or_default();
            let chapters = p.controls.chapters.clone();
            let current = chapters.iter().rposition(|c| c.time <= position + 0.5);
            for (i, chapter) in chapters.iter().enumerate() {
                let name = if chapter.title.is_empty() { format!("Chapter {}", i + 1) } else { chapter.title.clone() };
                let label = format!("{}   {name}", clock(chapter.time));
                if ui.push_id(i, |ui| row(ui, &label, Mark::Choice(current == Some(i)))).inner {
                    p.seek_to(chapter.time);
                    state.menu = None;
                }
            }
        }
        Menu::Output => {
            let mut chosen = None;
            for device in p.controls.audio_devices.iter().filter(|d| !d.device.is_empty()) {
                if row(ui, device_name(device), Mark::Choice(p.controls.audio_device == device.device)) {
                    chosen = Some(device.device.clone());
                }
            }
            if let Some(device) = chosen {
                p.set(c"audio-device", device);
                state.menu = which.parent();
            }
        }
        Menu::Advanced => {
            let yes = |on: bool| if on { "yes" } else { "no" };
            let smooth = p.controls.interpolation;
            if p.uses_opengl() && row(ui, "Smooth motion", Mark::Switch(smooth)) {
                p.smooth_motion(!smooth);
            }
            let pitch = p.controls.pitch;
            if row(ui, "Keep voices natural when sped up", Mark::Switch(pitch)) {
                p.set(c"audio-pitch-correction", yes(!pitch));
            }
            let normalize = p.controls.normalize;
            if row(ui, "Even out surround sound", Mark::Switch(normalize)) {
                p.set(c"audio-normalize-downmix", yes(!normalize));
            }
            if row(ui, "Show video details", Mark::Switch(state.stats)) {
                state.stats = !state.stats;
            }
            let speed = p.speed();
            let label = format!("{speed:.2}×");
            if let Some(way) = step(ui, "Exact speed", &label, ["Slower", "Faster"], (speed - 1.).abs() > 0.001) {
                p.set_speed(stepped(speed, way, 0.05, 0.25..=3., 1.));
            }
            let rate = p.controls.sub_speed;
            let label = format!("{rate:.3}×");
            if let Some(way) = step(ui, "Subtitle speed", &label, ["Slower", "Faster"], (rate - 1.).abs() > 0.0001) {
                p.set(c"sub-speed", stepped(rate, way, 0.001, 0.9..=1.1, 1.));
            }
            hint(ui, "For subtitles that drift further off over time.");
        }
    }
}

fn device_name(device: &Entry) -> &str {
    if device.device == "auto" {
        "Default"
    } else if device.title.is_empty() {
        &device.device
    } else {
        &device.title
    }
}

pub(super) fn stats(ui: &Ui, p: &Player, area: Rect) {
    let c = &p.controls;
    let text = format!(
        "{}\n{}  ·  {}\nVideo    {}   {}\nAudio    {}\n{:.0} × {:.0}   {:.2} fps\nBuffer   {:.1} s\nA/V      {:+.0} ms\nDropped  {:.0}",
        c.version,
        if p.uses_opengl() { "OpenGL" } else { "Software" },
        if c.hwdec.is_empty() || c.hwdec == "no" { "CPU decode" } else { &c.hwdec },
        c.video_codec,
        c.color_space,
        c.audio_codec,
        c.width,
        c.height,
        c.fps,
        c.buffered,
        c.avsync * 1000.,
        c.dropped
    );
    let painter = ui.painter();
    let galley = painter.layout(text, FontId::monospace(14.), WHITE, 230.);
    let start = area.min + vec2(24., 80.);
    painter.rect_filled(Rect::from_min_size(start, galley.size()).expand(9.), 0, Color32::from_black_alpha(195));
    painter.galley(start, galley, WHITE);
}
