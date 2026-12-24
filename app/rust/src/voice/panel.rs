//! Voice in the watch party sheet: the mic, who can be heard and how loud,
//! and the sound devices.
use super::{
    Button, Devices, Press, State,
    choices::{Choices, LOUDEST, label},
};
use crate::{buttons, cards, fonts, form, icons, palette};
use eframe::egui::{self, Align, Color32, Layout, RichText, Sense, Slider, Ui, vec2};
use std::time::Duration;

/// Someone's voice, as a colour.
const SPEAKING: Color32 = Color32::from_rgb(0x00, 0xE6, 0x76);

#[derive(Default)]
pub(super) struct Out {
    pub press: Press,
    pub leave: bool,
    pub refresh: bool,
    pub changed: bool,
}

/// The system's default and the devices, to pick from.
pub(super) fn options(list: &Devices) -> Vec<(String, &str)> {
    let mut options = vec![(String::new(), "System default")];
    options.extend(list.iter().map(|(id, name)| (id.clone(), name.as_str())));
    options
}
/// The chosen device, or the system's default while it is unplugged.
pub(super) fn known(id: &str, list: &Devices) -> String {
    list.iter().find(|d| d.0 == id).map(|d| d.0.clone()).unwrap_or_default()
}

/// Draw it for a session's state and whether that has ended.
pub(super) fn show(ui: &mut Ui, button: &Button, state: Option<&(State, bool)>, choices: &mut Choices) -> Out {
    let mut out = Out::default();
    let closed = state.is_none_or(|s| s.1);
    let s = state.map(|s| &s.0);
    let on = s.filter(|_| !closed);
    if on.is_some() {
        ui.ctx().request_repaint_after(Duration::from_millis(150));
    }
    let status = match on {
        None if state.is_none() => "Not in voice chat.".to_owned(),
        None => "Voice chat didn't connect.".into(),
        Some(s) if s.reconnecting => "Reconnecting voice chat…".into(),
        Some(s) if !s.connected => "Joining voice chat…".into(),
        Some(s) if s.mic => "You can be heard.".into(),
        Some(_) if choices.push_to_talk => format!("Muted. Hold the mic or {} to talk.", label(choices.talk_key())),
        Some(_) => "Muted. Click the mic to talk.".into(),
    };
    ui.horizontal(|ui| {
        out.press = button.show(ui).1;
        ui.add_space(8.);
        ui.label(RichText::new(status).font(fonts::body(14.)));
        if state.is_some() {
            let away = if closed { "Close" } else { "Leave voice" };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                out.leave = buttons::text(ui, None, away, palette::accent()).clicked();
            });
        }
    });
    if let Some(error) = s.and_then(|s| s.warning.as_ref()) {
        ui.add_space(4.);
        cards::paragraph(ui, error, fonts::body(14.), palette::ERROR, 0, 1.43);
    }
    if let Some(s) = on.filter(|s| s.connected) {
        check(ui, s, choices, &mut out);
    }
    out
}

/// Proof that voice works: your level, and who can be heard.
fn check(ui: &mut Ui, s: &State, choices: &mut Choices, out: &mut Out) {
    ui.add_space(12.);
    ui.label(RichText::new("Voice check").font(fonts::semibold(14.)));
    ui.add_space(8.);
    ui.horizontal(|ui| {
        icon(ui, if s.mic { icons::MIC } else { icons::MIC_OFF }, Color32::WHITE);
        ui.label("Your mic");
        ui.add_space(4.);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.), Sense::hover());
        ui.painter().rect_filled(r, 4, palette::TOOLTIP);
        let level = if s.mic { s.level } else { 0. };
        ui.painter().rect_filled(r.with_max_x(r.left() + r.width() * level), 4, SPEAKING);
    });
    ui.add_space(4.);
    let hint = match (s.mic, choices.push_to_talk) {
        (true, _) => "Talk: the bar should move.",
        (false, true) => "Hold to talk, and the bar should move.",
        (false, false) => "Unmute to test your mic.",
    };
    ui.label(RichText::new(hint).font(fonts::body(12.)).color(palette::MUTED));
    ui.add_space(8.);
    if s.members.is_empty() {
        ui.label(RichText::new("Nobody else is in voice yet.").font(fonts::body(12.)));
    }
    for m in &s.members {
        let volume = choices.volume_of(&m.id);
        let (mark, ink, note) = match () {
            _ if volume == 0 => (icons::VOLUME_OFF, palette::MUTED, "silenced by you"),
            _ if m.speaking => (icons::GRAPHIC_EQ, SPEAKING, "speaking"),
            _ if m.audible => (icons::MIC, Color32::WHITE, "audio reaching you"),
            _ => (icons::MIC_OFF, Color32::WHITE, "muted"),
        };
        ui.push_id(&m.id, |ui| {
            let row = vec2(ui.available_width(), 32.);
            ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
                // As wide as its longest words, so the sliders line up.
                ui.allocate_ui_with_layout(vec2(118., 24.), Layout::right_to_left(Align::Center), |ui| {
                    ui.set_min_width(118.);
                    ui.label(RichText::new(note).font(fonts::body(12.)).color(palette::MUTED));
                });
                loudness(ui, m, volume, choices, out);
                ui.add_space(8.);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    icon(ui, mark, ink);
                    ui.add(egui::Label::new(&m.name).truncate());
                });
            });
        });
    }
    ui.add_space(8.);
    let mut pick = |title, list: &Devices, id: &mut String| {
        let mut chosen = known(id, list);
        let before = chosen.clone();
        form::pick(ui, None, (title, ""), &mut chosen, &options(list));
        if chosen != before {
            *id = chosen;
            out.changed = true;
        }
    };
    pick("Microphone", &s.inputs, &mut choices.microphone);
    pick("Speakers", &s.outputs, &mut choices.speakers);
    out.refresh = buttons::text(ui, None, "Look for new devices", palette::accent()).clicked();
}

/// How loud one person is here. Saved once the slider is let go.
fn loudness(ui: &mut Ui, m: &super::Member, mut volume: u16, choices: &mut Choices, out: &mut Out) {
    ui.spacing_mut().slider_width = 150.;
    ui.visuals_mut().selection.bg_fill = palette::accent();
    ui.visuals_mut().widgets.inactive.bg_fill = palette::TONAL;
    let slider = Slider::new(&mut volume, 0..=LOUDEST).step_by(10.).show_value(false).trailing_fill(true);
    let hit = ui.add(slider);
    // The handle in the accent colour, as in the Flutter app.
    let r = hit.rect.shrink2(vec2(8., 0.));
    let x = r.left() + r.width() * f32::from(volume) / f32::from(LOUDEST);
    let size = if hit.hovered() || hit.has_focus() || hit.dragged() { 10. } else { 9. };
    ui.painter().circle_filled(egui::pos2(x, r.center().y), size, palette::accent());
    let name = format!("{}'s volume", m.name);
    hit.widget_info(|| egui::WidgetInfo::slider(true, volume.into(), &name));
    if hit.changed() {
        choices.set_volume_of(&m.id, volume);
    }
    out.changed |= hit.drag_stopped() || hit.changed() && !hit.dragged();
    hit.on_hover_text(format!("{name}: {volume}%"));
}

fn icon(ui: &mut Ui, icon: char, ink: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(18., 24.), Sense::hover());
    icons::paint(ui.painter(), r.center(), 18., icon, ink);
}
