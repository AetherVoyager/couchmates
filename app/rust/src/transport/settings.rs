use super::*;

#[derive(Default, Clone, Copy, PartialEq, Hash, Debug)]
pub(super) enum Tab {
    #[default]
    Video,
    Audio,
    Subtitles,
    More,
}

pub(super) fn tabs(ui: &mut Ui, state: &mut Overlay) {
    ui.horizontal(|ui| {
        for (label, tab) in
            [("Video", Tab::Video), ("Audio", Tab::Audio), ("Subtitles", Tab::Subtitles), ("More", Tab::More)]
        {
            let selected = state.tab == tab;
            let text = RichText::new(label).color(if selected { GOLD } else { WHITE }).size(15.);
            let response = ui.add(Button::new(text).frame_when_inactive(false).min_size(vec2(77., 34.)));
            state.focused |= response.has_focus();
            if selected {
                ui.painter().line_segment([response.rect.left_bottom(), response.rect.right_bottom()], (2., GOLD));
            }
            if response.clicked() {
                state.tab = tab;
            }
        }
    });
}

fn heading(ui: &mut Ui, label: &str, value: String) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).strong().color(WHITE));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(value).monospace().color(GOLD));
        });
    });
}

fn adjust(ui: &mut Ui, mut value: f64, range: std::ops::RangeInclusive<f64>, step: f64, reset: f64) -> Option<f64> {
    ui.horizontal(|ui| {
        ui.spacing_mut().slider_width = ui.available_width() - 136.;
        let mut result = None;
        if ui.button("−").clicked() {
            result = Some(value - step);
        }
        if ui.add(Slider::new(&mut value, range.clone()).step_by(step).show_value(false).trailing_fill(true)).changed()
        {
            result = Some(value);
        }
        if ui.button("+").clicked() {
            result = Some(value + step);
        }
        if ui.button("Reset").clicked() {
            result = Some(reset);
        }
        result.map(|v| (v.clamp(*range.start(), *range.end()) * 1000.).round() / 1000.)
    })
    .inner
}

pub(super) fn sync(ui: &mut Ui, p: &mut Player, sub: bool) {
    let delay = if sub { p.controls.sub_delay } else { p.controls.audio_delay };
    heading(ui, if sub { "Subtitle sync" } else { "Audio sync" }, format!("{:+.0} ms", delay * 1000.));
    if let Some(v) = adjust(ui, delay, -5.0..=5.0, 0.05, 0.) {
        p.set(if sub { c"sub-delay" } else { c"audio-delay" }, v);
    }
    ui.weak("Negative plays earlier, positive plays later.");
    if sub {
        ui.separator();
        let scale = p.controls.sub_scale;
        heading(ui, "Text size", format!("{:.0}%", scale * 100.));
        if let Some(v) = adjust(ui, scale, 0.5..=2.5, 0.05, 1.) {
            p.set(c"sub-scale", v);
        }
        let pos = p.controls.sub_position;
        heading(ui, "Vertical position", format!("{pos:.0}%"));
        if let Some(v) = adjust(ui, pos, 0.0..=100., 1., 100.) {
            p.set(c"sub-pos", v);
        }
        let speed = p.controls.sub_speed;
        heading(ui, "Subtitle speed", format!("{speed:.3}×"));
        if let Some(v) = adjust(ui, speed, 0.9..=1.1, 0.001, 1.) {
            p.set(c"sub-speed", v);
        }
        ui.weak("Adjust speed if subtitles gradually drift out of sync.");
    }
}

pub(super) fn panel(ui: &mut Ui, p: &mut Player, state: &mut Overlay, autoplay: &mut bool) {
    match state.tab {
        Tab::Video => {
            heading(ui, "Playback speed", format!("{:.2}×", p.speed()));
            if let Some(v) = adjust(ui, p.speed(), 0.25..=3., 0.05, 1.) {
                p.set_speed(v);
            }
            ui.horizontal_wrapped(|ui| {
                for speed in [0.5, 0.75, 1., 1.25, 1.5, 1.75, 2.] {
                    if action(ui, &format!("{speed}×"), (p.speed() - speed).abs() < 0.001, &mut state.focused) {
                        p.set_speed(speed);
                    }
                }
            });
            ui.separator();
            heading(ui, "Picture", if p.controls.fill > 0. { "Fill" } else { "Fit" }.into());
            ui.horizontal(|ui| {
                for (name, fill) in [("Fit to window", false), ("Fill and crop", true)] {
                    if action(ui, name, (p.controls.fill > 0.) == fill, &mut state.focused) {
                        p.set(c"panscan", u8::from(fill));
                        p.set(c"video-zoom", 0);
                    }
                }
            });
            let zoom = 100. * p.controls.zoom.exp2();
            heading(ui, "Zoom", format!("{zoom:.0}%"));
            if let Some(v) = adjust(ui, zoom, 50.0..=200., 5., 100.) {
                p.set(c"video-zoom", (v / 100.).log2());
            }
            let mut smooth = p.controls.interpolation;
            if ui
                .add_enabled(p.uses_opengl(), egui::Checkbox::new(&mut smooth, "Smooth motion"))
                .on_disabled_hover_text("Requires OpenGL video output")
                .on_hover_text("Ask mpv to interpolate frames at the display refresh rate.")
                .changed()
            {
                p.smooth_motion(smooth);
            }
        }
        Tab::Audio => {
            sync(ui, p, false);
            ui.separator();
            let mut pitch = p.controls.pitch;
            if ui.checkbox(&mut pitch, "Keep pitch when changing speed").changed() {
                p.set(c"audio-pitch-correction", if pitch { "yes" } else { "no" });
            }
            let mut normalize = p.controls.normalize;
            if ui.checkbox(&mut normalize, "Normalize surround downmix").changed() {
                p.set(c"audio-normalize-downmix", if normalize { "yes" } else { "no" });
            }
            ui.weak("Reduces clipping when mpv mixes surround audio to stereo.");
            ui.separator();
            ui.label(RichText::new("Audio output").strong().color(WHITE));
            let mut output = None;
            for device in &p.controls.audio_devices {
                if device.device.is_empty() {
                    continue;
                }
                let title = if device.device == "auto" {
                    "System default"
                } else if device.title.is_empty() {
                    &device.device
                } else {
                    &device.title
                };
                if ui
                    .push_id(&device.device, |ui| {
                        action(ui, title, p.controls.audio_device == device.device, &mut state.focused)
                    })
                    .inner
                {
                    output = Some(device.device.clone());
                }
            }
            if p.controls.audio_devices.is_empty() {
                ui.weak("Waiting for audio devices…");
            }
            if let Some(device) = output {
                p.set(c"audio-device", device);
            }
        }
        Tab::Subtitles => sync(ui, p, true),
        Tab::More => {
            let remaining =
                state.timer.map(|t| clock(t.saturating_duration_since(Instant::now()).as_secs_f64().ceil()));
            heading(ui, "Sleep timer", remaining.unwrap_or("Off".into()));
            ui.horizontal_wrapped(|ui| {
                for minutes in [0, 15, 30, 45, 60, 90] {
                    let label = if minutes == 0 { "Off".into() } else { format!("{minutes}m") };
                    if action(ui, &label, minutes == 0 && state.timer.is_none(), &mut state.focused) {
                        state.timer = (minutes > 0).then(|| Instant::now() + Duration::from_secs(minutes * 60));
                    }
                }
            });
            ui.weak("Stops playback at the timer or the end of this video, whichever comes first.");
            ui.separator();
            ui.checkbox(autoplay, "Autoplay next episode in solo playback");
            ui.checkbox(&mut state.stats, "Show playback stats");
            ui.separator();
            ui.weak(&p.controls.version);
        }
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
