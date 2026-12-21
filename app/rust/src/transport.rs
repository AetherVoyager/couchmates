//! The player owns the entire content area for the duration of a video.
//! The seek bar previews locally until the gesture is committed.
use crate::{hub::Hub, player::Player};
use couchmates_core::api::SubtitleSearchRequest;
use eframe::egui::{
    self, Align2, Button, Color32, ColorImage, FontId, Key, Mesh, Rect, RichText, Sense, Slider, TextureHandle,
    TextureOptions, Ui, UiBuilder, ViewportCommand, pos2, vec2,
};
use std::time::Duration;

const GOLD: Color32 = Color32::from_rgb(255, 190, 100);
const WHITE: Color32 = Color32::WHITE;
const INK: Color32 = Color32::from_rgb(15, 18, 24);

#[derive(Default, Clone)]
struct Overlay {
    texture: Option<TextureHandle>,
    last_input: Option<f64>,
    menu: Option<Menu>,
    preview: Option<f64>,
    dragging: bool,
    focused: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Menu {
    Audio,
    Subtitles,
    Playback,
    Chapters,
}

fn clock(value: f64) -> String {
    let t = value.max(0.) as u64;
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{}:{:02}", t / 60, t % 60)
    }
}

fn resolution(w: f32, h: f32) -> [usize; 2] {
    let scale = (1920. / w).min(1080. / h).min(1.);
    [(w * scale).round().clamp(1., 1920.) as usize, (h * scale).round().clamp(1., 1080.) as usize]
}

fn picture(ui: &Ui, p: &mut Player, state: &mut Overlay, rect: Rect) {
    let points = ui.ctx().pixels_per_point();
    let size = resolution(rect.width() * points, rect.height() * points);
    if let Some(pixels) = p.render_frame(size) {
        let image = ColorImage::new(
            size,
            pixels
                .iter()
                .map(|pixel| {
                    let [r, g, b, _] = pixel.to_ne_bytes();
                    Color32::from_rgb(r, g, b)
                })
                .collect(),
        );
        if let Some(texture) = &mut state.texture {
            texture.set(image, TextureOptions::LINEAR);
        } else {
            state.texture = Some(ui.ctx().load_texture("Couchmates video", image, TextureOptions::LINEAR));
        }
    }
    ui.painter().rect_filled(rect, 0, Color32::BLACK);
    if let Some(texture) = &state.texture {
        ui.painter().image(texture.id(), rect, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), WHITE);
    }
}

fn shade(ui: &Ui, r: Rect, top: u8, bottom: u8) {
    let mut mesh = Mesh::default();
    for point in [r.left_top(), r.right_top()] {
        mesh.colored_vertex(point, Color32::from_black_alpha(top));
    }
    for point in [r.left_bottom(), r.right_bottom()] {
        mesh.colored_vertex(point, Color32::from_black_alpha(bottom));
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 1, 3);
    ui.painter().add(mesh);
}

fn current_fullscreen(ui: &Ui) -> bool {
    ui.input(|i| i.viewport().fullscreen.unwrap_or(false))
}
fn fullscreen(ui: &Ui) {
    ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(!current_fullscreen(ui)));
}

fn shortcuts(ui: &Ui, p: &mut Player, state: &mut Overlay) -> bool {
    let key = |k| ui.input(|i| i.key_pressed(k));
    if key(Key::Escape) {
        if state.preview.take().is_some() {
            state.dragging = false;
        } else if state.menu.take().is_none() {
            if current_fullscreen(ui) {
                fullscreen(ui);
            } else {
                return true;
            }
        }
        return false;
    }
    if state.menu.is_some() || state.focused || ui.ctx().memory(|m| m.focused().is_some()) {
        return false;
    }
    if key(Key::Space) {
        p.toggle_pause();
    }
    if key(Key::ArrowLeft) {
        p.seek_relative(-10);
    }
    if key(Key::ArrowRight) {
        p.seek_relative(10);
    }
    if key(Key::ArrowUp) {
        p.set_volume(p.volume() + 5.);
    }
    if key(Key::ArrowDown) {
        p.set_volume(p.volume() - 5.);
    }
    if key(Key::M) {
        p.toggle_mute();
    }
    if key(Key::F) {
        fullscreen(ui);
    }
    false
}

fn seek_bar(ui: &mut Ui, p: &mut Player, state: &mut Overlay, bar: Rect, position: f64, total: f64) {
    let response = ui.interact(bar, ui.scope_id().with("timeline"), Sense::click_and_drag());
    state.focused |= response.has_focus();
    let x = |t: f64| bar.left() + bar.width() * (t / total).clamp(0., 1.) as f32;
    let time = |v: f32| ((v - bar.left()) / bar.width()).clamp(0., 1.) as f64 * total;
    if response.drag_started() {
        state.dragging = true;
    }
    if let Some(point) = response.interact_pointer_pos() {
        if state.dragging {
            state.preview = Some(time(point.x));
        } else if response.clicked() {
            p.seek_to(time(point.x));
            state.preview = None;
        }
    }
    if response.drag_stopped() && state.dragging {
        state.dragging = false;
        if let Some(t) = state.preview.take() {
            p.seek_to(t);
        }
    }
    if response.has_focus() {
        let delta = ui.input(|i| i.key_pressed(Key::ArrowRight) as i32 - i.key_pressed(Key::ArrowLeft) as i32);
        if delta != 0 {
            state.preview = Some((state.preview.unwrap_or(position) + 10. * delta as f64).clamp(0., total));
        }
        if ui.input(|i| i.key_pressed(Key::Enter))
            && let Some(t) = state.preview.take()
        {
            p.seek_to(t);
        }
    } else if !state.dragging {
        state.preview = None;
    }
    let value = state.preview.unwrap_or(position);
    response
        .widget_info(|| egui::WidgetInfo::slider(true, value, format!("Seek, {} of {}", clock(value), clock(total))));
    let y = bar.center().y;
    let width = if response.hovered() || response.has_focus() || state.dragging { 6. } else { 4. };
    for (to, color) in
        [(total, Color32::from_white_alpha(75)), (p.controls.buffered, Color32::from_white_alpha(115)), (value, GOLD)]
    {
        ui.painter().line_segment([pos2(bar.left(), y), pos2(x(to), y)], (width, color));
    }
    for chapter in &p.controls.chapters {
        let at = x(chapter.time);
        ui.painter().line_segment([pos2(at, y - 4.), pos2(at, y + 4.)], (2., INK));
    }
    ui.painter().circle_filled(pos2(x(value), y), width + 1., WHITE);
    let hover = state.preview.or_else(|| response.hover_pos().map(|pt| time(pt.x)));
    if let Some(t) = hover {
        let title = p.controls.chapters.iter().rev().find(|c| c.time <= t).map(|c| c.title.as_str()).unwrap_or("");
        let text = format!("{}  {}", clock(t), title.chars().take(32).collect::<String>());
        let galley = ui.painter().layout_no_wrap(text, FontId::proportional(14.), WHITE);
        let left = (x(t) - galley.size().x / 2.).clamp(bar.left(), (bar.right() - galley.size().x).max(bar.left()));
        let label = Rect::from_min_size(pos2(left, y - 46.), galley.size());
        ui.painter().rect_filled(label.expand(6.), 0, INK);
        ui.painter().galley(label.min, galley, WHITE);
    }
}

fn action(ui: &mut Ui, label: &str, selected: bool, focus: &mut bool) -> bool {
    let text = RichText::new(label).size(15.).color(if selected { GOLD } else { WHITE });
    let response = ui.add(Button::new(text).corner_radius(0).frame_when_inactive(false).min_size(vec2(32., 34.)));
    *focus |= response.has_focus();
    response.clicked()
}

fn menu(
    ui: &mut Ui,
    p: &mut Player,
    state: &mut Overlay,
    area: Rect,
    which: Menu,
    hub: &Hub,
    request: &SubtitleSearchRequest,
) {
    let bounds = Rect::from_min_max(
        pos2((area.right() - 350.).max(area.left()), area.top() + 60.),
        pos2(area.right() - 16., area.bottom() - 104.),
    );
    ui.painter().rect_filled(bounds, 0, INK);
    ui.painter().line_segment([bounds.left_top(), bounds.right_top()], (2., GOLD));
    let mut panel = ui.new_child(UiBuilder::new().max_rect(bounds.shrink(14.)).id_salt("settings"));
    panel.set_clip_rect(bounds);
    panel.interact(bounds, panel.scope_id().with("sheet"), Sense::click());
    panel.spacing_mut().item_spacing.y = 8.;
    let title = match which {
        Menu::Audio => "Audio",
        Menu::Subtitles => "Subtitles",
        Menu::Playback => "Playback",
        Menu::Chapters => "Chapters",
    };
    panel.horizontal(|ui| {
        ui.heading(title);
        if action(ui, "Close", false, &mut state.focused) {
            state.menu = None;
        }
    });
    panel.separator();
    egui::ScrollArea::vertical().id_salt(title).show(&mut panel, |ui| {
        ui.set_width(ui.available_width());
        match which {
            Menu::Audio | Menu::Subtitles => {
                let sub = which == Menu::Subtitles;
                if sub {
                    p.subtitles.panel(ui, hub, request);
                    ui.separator();
                    ui.strong("Tracks");
                }
                let kind = if sub { "sub" } else { "audio" };
                let property = if sub { c"sid" } else { c"aid" };
                let choices: Vec<_> = p.controls.tracks.iter().filter(|t| t.kind == kind).cloned().collect();
                if sub && action(ui, "Off", !choices.iter().any(|t| t.selected), &mut state.focused) {
                    p.set(property, "no");
                }
                if choices.is_empty() {
                    ui.label("No tracks available");
                }
                for track in choices {
                    let name = format!("{}   {}   {}", track.id, track.lang.to_uppercase(), track.title);
                    let name = if track.selected { format!("On    {name}") } else { name };
                    if action(ui, &name, track.selected, &mut state.focused) {
                        p.set(property, track.id);
                    }
                }
                ui.separator();
                let mut delay = if sub { p.controls.sub_delay } else { p.controls.audio_delay };
                ui.label("Sync offset");
                if ui.add(Slider::new(&mut delay, -5.0..=5.0).step_by(0.05).suffix(" s")).changed() {
                    p.set(if sub { c"sub-delay" } else { c"audio-delay" }, delay);
                }
                if sub {
                    let mut size = p.controls.sub_scale;
                    ui.label("Subtitle size");
                    if ui.add(Slider::new(&mut size, 0.5..=2.5).step_by(0.05).suffix("×")).changed() {
                        p.set(c"sub-scale", size);
                    }
                }
            }
            Menu::Playback => {
                ui.label("Playback speed");
                for speed in [0.5, 0.75, 1., 1.25, 1.5, 1.75, 2.] {
                    let label = if speed == 1. { "1×   Normal".into() } else { format!("{speed}×") };
                    if action(ui, &label, (p.speed() - speed).abs() < 0.001, &mut state.focused) {
                        p.set_speed(speed);
                    }
                }
            }
            Menu::Chapters => {
                for (i, ch) in p.controls.chapters.clone().iter().enumerate() {
                    let label = if ch.title.is_empty() { format!("Chapter {}", i + 1) } else { ch.title.clone() };
                    if action(ui, &format!("{}    {label}", clock(ch.time)), false, &mut state.focused) {
                        p.seek_to(ch.time);
                        state.menu = None;
                    }
                }
            }
        }
    });
}

pub fn show(ui: &mut Ui, p: &mut Player, name: &str, hub: &Hub, request: SubtitleSearchRequest) -> bool {
    let id = ui.scope_id().with("embedded-player");
    let mut state = ui.ctx().data_mut(|data| data.remove_temp::<Overlay>(id)).unwrap_or_default();
    let drop = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned()));
    if drop.is_some() {
        state.menu = Some(Menu::Subtitles);
    }
    p.process_subtitles(drop.as_deref());
    let area = ui.available_rect_before_wrap();
    let now = ui.input(|i| i.time);
    if ui.input(|i| !i.events.is_empty()) || state.last_input.is_none() {
        state.last_input = Some(now);
    }
    let mut stop = p.finished() || shortcuts(ui, p, &mut state);
    let position = p.position().unwrap_or_default();
    let duration = p.duration().unwrap_or_default();
    picture(ui, p, &mut state, area);
    let surface = ui.allocate_rect(area, Sense::click());
    if surface.clicked() && state.menu.take().is_none() {
        p.toggle_pause();
    }
    let visible = now - state.last_input.unwrap_or(now) < 3.
        || state.menu.is_some()
        || state.preview.is_some()
        || p.paused()
        || state.focused;
    ui.ctx().request_repaint_after(Duration::from_millis(if p.paused() { 100 } else { 12 }));
    if visible {
        state.focused = false;
        let x = area.left() + 18.;
        let right = area.right() - 18.;
        let bottom = area.bottom();
        shade(ui, Rect::from_min_max(area.left_top(), pos2(area.right(), area.top() + 106.)), 185, 0);
        shade(ui, Rect::from_min_max(pos2(area.left(), bottom - 162.), area.right_bottom()), 0, 230);
        let mut top = ui.new_child(
            UiBuilder::new().max_rect(Rect::from_min_max(pos2(x, area.top() + 12.), pos2(right, area.top() + 54.))),
        );
        top.spacing_mut().button_padding.x = 5.;
        top.spacing_mut().item_spacing.x = 6.;
        top.horizontal(|ui| {
            let (icon, _) = ui.allocate_exact_size(vec2(10., 36.), Sense::hover());
            let start = icon.center() - vec2(3., 0.);
            for offset in [-6., 6.] {
                ui.painter().line_segment([start, start + vec2(6., offset)], (1.8, WHITE));
            }
            stop |= action(ui, "Back", false, &mut state.focused);
            ui.separator();
            ui.add(egui::Label::new(RichText::new(name).size(19.).strong().color(WHITE)).truncate());
        });
        if duration > 0. {
            seek_bar(
                ui,
                p,
                &mut state,
                Rect::from_min_max(pos2(x, bottom - 92.), pos2(right, bottom - 62.)),
                position,
                duration,
            );
        } else {
            ui.painter().text(
                pos2(x, bottom - 74.),
                Align2::LEFT_CENTER,
                "Opening stream…",
                FontId::proportional(15.),
                WHITE,
            );
        }
        let mut row = ui
            .new_child(UiBuilder::new().max_rect(Rect::from_min_max(pos2(x, bottom - 56.), pos2(right, bottom - 8.))));
        let compact = area.width() < 735.;
        row.spacing_mut().item_spacing.x = if compact { 2. } else { 4. };
        row.spacing_mut().button_padding = vec2(if compact { 3. } else { 6. }, 5.);
        row.horizontal_centered(|ui| {
            if action(ui, if p.paused() { "Play" } else { "Pause" }, true, &mut state.focused) {
                p.toggle_pause();
            }
            if area.width() > 770. {
                if action(ui, "−10 s", false, &mut state.focused) {
                    p.seek_relative(-10);
                }
                if action(ui, "+10 s", false, &mut state.focused) {
                    p.seek_relative(10);
                }
            }
            ui.label(
                RichText::new(format!("{}  /  {}", clock(state.preview.unwrap_or(position)), clock(duration)))
                    .color(WHITE),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action(
                    ui,
                    if current_fullscreen(ui) {
                        "Window"
                    } else if compact {
                        "Full"
                    } else {
                        "Full screen"
                    },
                    false,
                    &mut state.focused,
                ) {
                    fullscreen(ui);
                }
                for (label, which) in [
                    (format!("{}×", p.speed()), Menu::Playback),
                    (if compact { "Subs" } else { "Subtitles" }.into(), Menu::Subtitles),
                    ("Audio".into(), Menu::Audio),
                    ("Chapters".into(), Menu::Chapters),
                ] {
                    if which == Menu::Chapters && p.controls.chapters.is_empty() {
                        continue;
                    }
                    let open = state.menu == Some(which);
                    if action(ui, &label, open, &mut state.focused) {
                        state.menu = (!open).then_some(which);
                    }
                }
                if area.width() > 965. {
                    ui.spacing_mut().slider_width = 82.;
                    let mut volume = p.volume();
                    let vol = ui.add(Slider::new(&mut volume, 0.0..=100.).show_value(false).trailing_fill(true));
                    state.focused |= vol.has_focus();
                    if vol.changed() {
                        p.set_volume(volume);
                    }
                    vol.on_hover_text(format!("Volume  {volume:.0}%"));
                }
                if action(ui, if p.controls.muted { "Unmute" } else { "Mute" }, p.controls.muted, &mut state.focused) {
                    p.toggle_mute();
                }
            });
        });
        if let Some(which) = state.menu {
            menu(ui, p, &mut state, area, which, hub, &request);
        }
    }
    if stop {
        if current_fullscreen(ui) {
            fullscreen(ui);
        }
    } else {
        ui.ctx().data_mut(|data| data.insert_temp(id, state));
    }
    stop
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimensions_preserve_aspect_and_limit_uploads() {
        assert_eq!(resolution(3840., 2160.), [1920, 1080]);
        assert_eq!(resolution(300., 600.), [300, 600]);
        assert_eq!(resolution(0., 0.), [1, 1]);
    }

    #[test]
    fn seek_times_are_truncated() {
        assert_eq!(clock(59.999), "0:59");
        assert_eq!(clock(3601.), "1:00:01");
    }
}
