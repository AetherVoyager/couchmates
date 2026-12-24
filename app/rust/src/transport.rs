//! The player owns the entire content area for the duration of a video.
//! The seek bar previews locally until the gesture is committed.
use crate::{hub::Hub, palette, player::Player};
use couchmates_core::api::SubtitleSearchRequest;
use eframe::egui::{
    self, Align2, Button, Color32, ColorImage, FontId, Key, Mesh, Rect, RichText, Sense, Slider, TextureHandle,
    TextureOptions, Ui, UiBuilder, ViewportCommand, pos2, vec2,
};
use std::time::{Duration, Instant};
mod icons;
use icons::Icon;
pub(crate) mod menus;
use menus::Menu;

const GOLD: Color32 = crate::palette::ACCENT;
const WHITE: Color32 = Color32::WHITE;
const INK: Color32 = palette::CARD;
/// How long a click waits to see whether it is the first half of a double-click.
const DOUBLE_CLICK: f64 = 0.3;

#[derive(Default)]
pub struct Overlay {
    timer: Option<Instant>,
    stats: bool,
    texture: Option<TextureHandle>,
    last_input: Option<f64>,
    /// The controls are showing.
    controls: bool,
    menu: Option<Menu>,
    preview: Option<f64>,
    dragging: bool,
    focused: bool,
    /// When a single click on the picture should pause or play.
    click: Option<f64>,
    /// A short confirmation at the top of the picture, and when it appeared.
    note: Option<(String, Instant)>,
    /// The subtitle to bring back when C turns subtitles on again.
    last_sub: Option<i64>,
    subtitle_loading: bool,
    /// How far the viewer moved subtitles up, in percent of the height.
    sub_raise: f64,
    /// The subtitle position last given to mpv.
    sub_place: Option<f64>,
    /// Whether another episode follows. Set by the caller.
    pub next: bool,
    play_next: bool,
}

impl Overlay {
    pub fn timer_active(&self) -> bool {
        self.timer.is_some()
    }

    /// Whether the controls are showing. The friends bubble shows with them.
    pub fn controls(&self) -> bool {
        self.controls
    }

    /// True once after the viewer asked for the next episode.
    pub fn take_next(&mut self) -> bool {
        std::mem::take(&mut self.play_next)
    }

    fn say(&mut self, text: impl Into<String>) {
        self.note = Some((text.into(), Instant::now()));
    }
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
    if p.paint_gl(ui, rect) {
        return;
    }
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

fn change_volume(p: &mut Player, state: &mut Overlay, by: f64) {
    let volume = (p.volume() + by).clamp(0., 100.);
    if by > 0. && p.controls.muted {
        p.toggle_mute();
    }
    p.set_volume(volume);
    state.say(format!("Volume {volume:.0}%"));
}

fn toggle_subtitles(p: &mut Player, state: &mut Overlay) {
    let choices = menus::tracks(&p.controls.tracks, "sub");
    if let Some((id, ..)) = choices.iter().find(|t| t.2) {
        state.last_sub = Some(*id);
        p.set(c"sid", "no");
        state.say("Subtitles off");
    } else if let Some((id, name, _)) = choices.iter().find(|t| Some(t.0) == state.last_sub).or_else(|| choices.first())
    {
        p.set(c"sid", id);
        state.say(format!("Subtitles: {name}"));
    } else {
        // Nothing in the file, so offer the online search.
        state.menu = Some(Menu::Subtitles);
    }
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
    if ui.ctx().memory(|m| m.focused().is_some()) {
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
        change_volume(p, state, 5.);
    }
    if key(Key::ArrowDown) {
        change_volume(p, state, -5.);
    }
    if key(Key::M) {
        p.toggle_mute();
    }
    if key(Key::C) {
        toggle_subtitles(p, state);
    }
    if key(Key::N) && state.next {
        state.play_next = true;
    }
    if key(Key::F) || key(Key::F11) {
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
        ui.painter().rect_filled(label.expand(6.), palette::RADIUS, INK);
        ui.painter().galley(label.min, galley, WHITE);
    }
}

/// A dark pill that briefly confirms what a key or menu just did.
fn note(ui: &Ui, state: &mut Overlay, area: Rect) {
    let Some((text, since)) = &state.note else { return };
    if since.elapsed() > Duration::from_millis(1600) {
        state.note = None;
        return;
    }
    let galley = ui.painter().layout(text.clone(), FontId::proportional(17.), WHITE, area.width() * 0.7);
    let r = Rect::from_center_size(pos2(area.center().x, area.top() + 88.), galley.size());
    ui.painter().rect_filled(r.expand2(vec2(16., 9.)), palette::RADIUS, Color32::from_black_alpha(205));
    ui.painter().galley(r.min, galley, WHITE);
}

pub fn show(
    ui: &mut Ui,
    p: &mut Player,
    state: &mut Overlay,
    autoplay: &mut bool,
    name: &str,
    hub: &Hub,
    request: SubtitleSearchRequest,
) -> bool {
    let drop = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned()));
    p.process_subtitles(drop.as_deref());
    if drop.is_some() || (state.subtitle_loading && !p.subtitles.loading) {
        state.say(p.subtitles.message.clone());
        if p.subtitles.loaded && state.menu == Some(Menu::FindSubtitles) {
            state.menu = None;
        }
    }
    state.subtitle_loading = p.subtitles.loading;
    let area = ui.available_rect_before_wrap();
    let now = ui.input(|i| i.time);
    if ui.input(|i| !i.events.is_empty()) || state.last_input.is_none() {
        state.last_input = Some(now);
    }
    // A button that was clicked keeps no keyboard focus: the shortcuts would
    // stop working and the controls would never hide.
    if ui.input(|i| i.pointer.any_released()) && !ui.ctx().text_edit_focused() {
        ui.ctx().memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
    }
    let mut stop = p.finished() || state.timer.is_some_and(|end| Instant::now() >= end) || shortcuts(ui, p, state);
    let position = p.position().unwrap_or_default();
    let duration = p.duration().unwrap_or_default();
    picture(ui, p, state, area);
    if state.stats {
        menus::stats(ui, p, area);
    }
    let surface = ui.allocate_rect(area, Sense::click());
    if surface.double_clicked() {
        state.click = None;
        fullscreen(ui);
    } else if surface.clicked() && state.menu.take().is_none() {
        state.click = Some(now);
    }
    if state.click.is_some_and(|at| now - at > DOUBLE_CLICK) {
        state.click = None;
        p.toggle_pause();
    }
    let visible = now - state.last_input.unwrap_or(now) < 3.
        || state.menu.is_some()
        || state.preview.is_some()
        || p.paused()
        || state.focused;
    state.controls = visible;
    ui.ctx().request_repaint_after(Duration::from_millis(if p.paused() { 100 } else { 12 }));
    // Subtitles move up while the controls are showing, instead of behind them.
    let controls = if visible { 88. / f64::from(area.height().max(1.)) * 100. } else { 0. };
    let place = (100. - state.sub_raise - controls).max(0.).round();
    if state.sub_place != Some(place) {
        state.sub_place = Some(place);
        p.set(c"sub-pos", place);
    }
    if !visible {
        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
    } else {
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
            stop |= Icon::Back.button(ui, false, &mut state.focused);
            ui.separator();
            ui.add(egui::Label::new(RichText::new(name).size(19.).strong().color(WHITE)).truncate());
        });
        if duration > 0. {
            seek_bar(
                ui,
                p,
                state,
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
        let words = area.width() >= 960.;
        row.spacing_mut().item_spacing.x = if compact { 2. } else { 4. };
        row.spacing_mut().button_padding = vec2(if compact { 3. } else { 6. }, 5.);
        row.horizontal_centered(|ui| {
            let play = if p.paused() { Icon::Play } else { Icon::Pause };
            if play.button(ui, true, &mut state.focused) {
                p.toggle_pause();
            }
            for forward in [false, true] {
                if Icon::Skip(forward).button(ui, false, &mut state.focused) {
                    p.seek_relative(if forward { 10 } else { -10 });
                }
            }
            if state.next && Icon::Next.button(ui, false, &mut state.focused) {
                state.play_next = true;
            }
            if Icon::Speaker(p.controls.muted).button(ui, false, &mut state.focused) {
                p.toggle_mute();
            }
            if !compact {
                ui.spacing_mut().slider_width = 82.;
                let mut volume = p.volume();
                let vol = ui.add(Slider::new(&mut volume, 0.0..=100.).show_value(false).trailing_fill(true));
                state.focused |= vol.has_focus();
                if vol.changed() {
                    if p.controls.muted {
                        p.toggle_mute();
                    }
                    p.set_volume(volume);
                }
                vol.on_hover_text(format!("Volume  {volume:.0}%"));
            }
            ui.label(
                RichText::new(format!("{}  /  {}", clock(state.preview.unwrap_or(position)), clock(duration)))
                    .color(WHITE),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let full = current_fullscreen(ui);
                if Icon::Fullscreen(full).labeled(
                    ui,
                    words.then_some(if full { "Exit full screen" } else { "Full screen" }),
                    false,
                    &mut state.focused,
                ) {
                    fullscreen(ui);
                }
                for (icon, name, which) in [
                    (Icon::Settings, "Settings", Menu::Settings),
                    (Icon::Audio, "Audio", Menu::Audio),
                    (Icon::Subtitles, "Subtitles", Menu::Subtitles),
                ] {
                    let open = state.menu.map(Menu::root) == Some(which);
                    if icon.labeled(ui, words.then_some(name), open, &mut state.focused) {
                        state.menu = (!open).then_some(which);
                    }
                }
            });
        });
        menus::show(ui, p, state, area, hub, &request, autoplay);
    }
    note(ui, state, area);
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
    fn tracks_have_plain_names() {
        use crate::player::Entry;
        let track = |id, kind: &str, lang: &str, title: &str| Entry {
            id,
            kind: kind.into(),
            lang: lang.into(),
            title: title.into(),
            ..Default::default()
        };
        let mut all = vec![
            track(1, "sub", "eng", ""),
            track(2, "sub", "eng", "SDH"),
            track(3, "sub", "eng", "English (Forced)"),
            track(4, "sub", "und", ""),
            track(5, "sub", "eng", ""),
            track(1, "audio", "mal", ""),
        ];
        all[3].forced = true;
        all[5].channels = 6;
        let names = |kind| menus::tracks(&all, kind).into_iter().map(|t| t.1).collect::<Vec<_>>();
        assert_eq!(
            names("sub"),
            ["English", "English · SDH", "English (Forced)", "Subtitles · foreign parts only", "English (3)"]
        );
        assert_eq!(names("audio"), ["Malayalam · 5.1"]);
    }

    #[test]
    fn seek_times_are_truncated() {
        assert_eq!(clock(59.999), "0:59");
        assert_eq!(clock(3601.), "1:00:01");
    }
}
