//! The player owns the entire content area for the duration of a video.
//! The seek bar previews locally until the gesture is committed.
use crate::{
    buttons, cards, fonts,
    hub::Hub,
    icons, motion, palette,
    player::{Entry, Player},
    preferences::Preferences,
    voice,
};
use couchmates_core::api::SubtitleSearchRequest;
use eframe::egui::{
    self, Align2, Button, Color32, ColorImage, CursorIcon, FontId, Key, Rect, RichText, Sense, Stroke, TextureHandle,
    TextureOptions, Ui, UiBuilder, ViewportCommand, WidgetInfo, pos2, vec2,
};
use std::time::{Duration, Instant};
pub(crate) mod menus;
use menus::Menu;

const WHITE: Color32 = Color32::WHITE;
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
    /// The watch party's size and code, while in one. Set by the caller.
    pub party: Option<String>,
    open_party: bool,
    /// The mic button, while in a watch party with voice chat. Set by the caller.
    pub mic: Option<voice::Button>,
    mic_press: voice::Press,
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

    /// True once after the viewer asked for the watch party.
    pub fn take_party(&mut self) -> bool {
        std::mem::take(&mut self.open_party)
    }

    /// What the viewer does with the mic button.
    pub fn mic_press(&self) -> voice::Press {
        self.mic_press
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

fn shortcuts(ui: &Ui, p: &mut Player, state: &mut Overlay, prefs: &Preferences) -> bool {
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
    if key(Key::Space) || key(Key::K) {
        p.toggle_pause();
    }
    if key(Key::ArrowLeft) || key(Key::J) {
        p.seek_relative(-i32::from(prefs.skip_back));
    }
    if key(Key::ArrowRight) || key(Key::L) {
        p.seek_relative(prefs.skip_forward.into());
    }
    if key(Key::I) {
        state.stats = !state.stats;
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

/// A button of the player: an icon that lights up under the pointer.
fn tool(ui: &mut Ui, state: &mut Overlay, icon: char, name: &str) -> bool {
    let hit = icons::tinted(ui, icon, 24., name, WHITE);
    state.focused |= hit.has_focus();
    hit.clicked()
}

fn time_text(ui: &Ui, text: String, ink: Color32) -> std::sync::Arc<egui::Galley> {
    ui.painter().layout_no_wrap(text, fonts::semibold(13.), ink)
}

/// The time, the bar to move through the video, and its length.
fn timeline(ui: &mut Ui, p: &mut Player, state: &mut Overlay, row: Rect, position: f64, total: f64) {
    let middle = row.center().y;
    let ready = total > 0.;
    let end = time_text(ui, if ready { clock(total) } else { "--:--".into() }, Color32::from_white_alpha(179));
    let start = time_text(ui, clock(state.preview.unwrap_or(position)), WHITE);
    let start_width = start.size().x;
    let bar = Rect::from_min_max(
        pos2(row.left() + start_width + 16., row.top()),
        pos2(row.right() - end.size().x - 16., row.bottom()),
    );
    ui.painter().galley(pos2(row.left(), middle - start.size().y / 2.), start, WHITE);
    ui.painter().galley(pos2(row.right() - end.size().x, middle - end.size().y / 2.), end, WHITE);
    if ready {
        seek_bar(ui, p, state, bar, position, total);
    } else {
        ui.painter().rect_filled(Rect::from_center_size(bar.center(), vec2(bar.width(), 4.)), 2, white(61));
    }
}

fn white(alpha: u8) -> Color32 {
    Color32::from_white_alpha(alpha)
}

fn chapter_name(p: &Player, index: usize) -> String {
    let title = &p.controls.chapters[index].title;
    if title.is_empty() { format!("Chapter {}", index + 1) } else { title.clone() }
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
    let hover = state.preview.or_else(|| response.hover_pos().map(|pt| time(pt.x)));
    let (thick, knob) = if hover.is_some() || response.has_focus() { (6., 8.) } else { (4., 5.) };
    let whole = Rect::from_center_size(bar.center(), vec2(bar.width(), thick));
    let painter = ui.painter();
    painter.rect_filled(whole, thick / 2., white(61));
    painter.rect_filled(whole.with_max_x(x(p.controls.buffered)), thick / 2., white(138));
    painter.rect_filled(whole.with_max_x(x(value)), thick / 2., palette::accent());
    for chapter in p.controls.chapters.iter().filter(|c| c.time > 0. && c.time < total) {
        let gap = Rect::from_center_size(pos2(x(chapter.time), y), vec2(2., 8.));
        painter.rect_filled(gap, 0, Color32::from_black_alpha(222));
    }
    painter.circle_filled(pos2(x(value), y), knob, WHITE);
    let Some(at) = hover else { return };
    response.on_hover_cursor(CursorIcon::PointingHand);
    let chapter = p.controls.chapters.iter().rposition(|c| c.time <= at).map(|i| chapter_name(p, i));
    let words = time_text(ui, clock(at), WHITE);
    let name = chapter.map(|c| cards::lines(ui.painter(), &c, fonts::semibold(13.), white(179), 172., 1, 0.));
    let name_size = name.as_ref().map_or(egui::Vec2::ZERO, |n| n.size());
    let size = vec2(words.size().x.max(name_size.x) + 24., words.size().y + name_size.y + 14.);
    let left = (x(at) - size.x / 2.).clamp(bar.left(), (bar.right() - size.x).max(bar.left()));
    let bubble = Rect::from_min_size(pos2(left, bar.bottom() - 36. - size.y), size);
    let fill = Color32::from_rgba_unmultiplied(0x11, 0x12, 0x1B, 0xEE);
    let painter = ui.painter();
    painter.rect(bubble, 10, fill, Stroke::new(1., white(61)), egui::StrokeKind::Inside);
    if let Some(name) = name {
        painter.galley(pos2(bubble.center().x - name_size.x / 2., bubble.top() + 7.), name, WHITE);
    }
    let at = pos2(bubble.center().x - words.size().x / 2., bubble.bottom() - 7. - words.size().y);
    painter.galley(at, words, WHITE);
}

/// The dark band behind the controls at the top or the foot of the picture.
fn band(ui: &Ui, r: Rect, top: bool) {
    let ink = |alpha| Color32::from_rgba_unmultiplied(6, 7, 13, alpha);
    let stops = [(0., ink(0xE0)), (0.46, ink(0x99)), (1., ink(0))];
    if top {
        cards::fade(ui.painter(), r, false, &stops);
    } else {
        let up = stops.map(|(at, color)| (1. - at, color));
        cards::fade(ui.painter(), r, false, &[up[2], up[1], up[0]]);
    }
}

/// Play or pause, the one filled button.
fn play_button(ui: &mut Ui, p: &mut Player, state: &mut Overlay) {
    let name = if p.paused() { "Play" } else { "Pause" };
    let (r, hit) = ui.allocate_exact_size(vec2(48., 48.), Sense::click());
    hit.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, name));
    state.focused |= hit.has_focus();
    let fill = if hit.hovered() { Color32::from_gray(225) } else { WHITE };
    ui.painter().circle_filled(r.center(), 24., fill);
    if hit.has_focus() {
        ui.painter().circle_stroke(r.center(), 27., Stroke::new(2., palette::accent()));
    }
    let icon = if p.paused() { icons::PLAY_ARROW } else { icons::PAUSE };
    icons::paint(ui.painter(), r.center(), 34., icon, Color32::BLACK);
    if hit.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(name).clicked() {
        p.toggle_pause();
    }
}

fn transport(ui: &mut Ui, p: &mut Player, state: &mut Overlay, prefs: &Preferences, position: f64) {
    let chapters = !p.controls.chapters.is_empty();
    if chapters {
        let to = p.controls.chapters.iter().rposition(|c| c.time < position - 3.);
        let name = to.map_or("Previous chapter".to_owned(), |i| chapter_name(p, i));
        if tool(ui, state, icons::FAST_REWIND, &name) {
            p.seek_to(to.map_or(0., |i| p.controls.chapters[i].time));
        }
    }
    let back = match prefs.skip_back {
        5 => icons::REPLAY_5,
        10 => icons::REPLAY_10,
        30 => icons::REPLAY_30,
        _ => icons::REPLAY,
    };
    if tool(ui, state, back, &format!("Back {} seconds", prefs.skip_back)) {
        p.seek_relative(-i32::from(prefs.skip_back));
    }
    play_button(ui, p, state);
    let forward = match prefs.skip_forward {
        5 => icons::FORWARD_5,
        10 => icons::FORWARD_10,
        30 => icons::FORWARD_30,
        _ => icons::FAST_FORWARD,
    };
    if tool(ui, state, forward, &format!("Forward {} seconds", prefs.skip_forward)) {
        p.seek_relative(prefs.skip_forward.into());
    }
    if chapters && let Some(to) = p.controls.chapters.iter().position(|c| c.time > position) {
        let name = chapter_name(p, to);
        if tool(ui, state, icons::FAST_FORWARD, &name) {
            p.seek_to(p.controls.chapters[to].time);
        }
    }
    if state.next && tool(ui, state, icons::SKIP_NEXT, "Next episode") {
        state.play_next = true;
    }
}

/// Mute, with a slider beside it where there is room.
fn volume(ui: &mut Ui, p: &mut Player, state: &mut Overlay, slider: bool) {
    let level = if p.controls.muted { 0. } else { p.volume() };
    if slider {
        let (r, hit) = ui.allocate_exact_size(vec2(108., 40.), Sense::click_and_drag());
        hit.widget_info(|| WidgetInfo::slider(true, level, "Volume"));
        state.focused |= hit.has_focus();
        let track = Rect::from_center_size(r.center(), vec2(84., 3.));
        if let Some(at) = hit.interact_pointer_pos() {
            let to = f64::from((at.x - track.left()) / track.width()).clamp(0., 1.) * 100.;
            if p.controls.muted {
                p.toggle_mute();
            }
            p.set_volume(to.round());
        }
        if hit.has_focus() {
            ui.memory_mut(|m| {
                let arrows = egui::EventFilter { horizontal_arrows: true, ..Default::default() };
                m.set_focus_lock_filter(hit.id, arrows);
            });
            let step = |key| ui.input(|i| i.num_presses(key)) as f64 * 5.;
            let by = step(Key::ArrowRight) - step(Key::ArrowLeft);
            if by != 0. {
                change_volume(p, state, by);
            }
        }
        let x = track.left() + track.width() * (level / 100.) as f32;
        let painter = ui.painter();
        painter.rect_filled(track, 1.5, white(61));
        painter.rect_filled(track.with_max_x(x), 1.5, WHITE);
        let knob = if hit.hovered() || hit.has_focus() || hit.dragged() { 8. } else { 6. };
        painter.circle_filled(pos2(x, track.center().y), knob, WHITE);
        hit.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!("Volume {level:.0}%"));
    }
    let (icon, name) = match level {
        l if l <= 0. => (icons::VOLUME_OFF, "Unmute (M)"),
        l if l < 50. => (icons::VOLUME_DOWN, "Mute (M)"),
        _ => (icons::VOLUME_UP, "Mute (M)"),
    };
    if tool(ui, state, icon, name) {
        p.toggle_mute();
    }
}

/// Chapters, audio, subtitles, settings and full screen, from the right.
fn tools(ui: &mut Ui, p: &Player, state: &mut Overlay) {
    let full = current_fullscreen(ui);
    let (icon, name) =
        if full { (icons::FULLSCREEN_EXIT, "Exit full screen") } else { (icons::FULLSCREEN, "Full screen") };
    if tool(ui, state, icon, name) {
        fullscreen(ui);
    }
    let shown = p.controls.tracks.iter().any(|t| t.kind == "sub" && t.selected);
    let subtitles = if shown { icons::CLOSED_CAPTION } else { icons::CLOSED_CAPTION_OFF };
    for (icon, name, which) in [
        (icons::SETTINGS, "Playback settings", Menu::Settings),
        (subtitles, "Subtitles", Menu::Subtitles),
        (icons::GRAPHIC_EQ, "Audio", Menu::Audio),
        (icons::FORMAT_LIST_NUMBERED, "Chapters", Menu::Chapters),
    ] {
        if which == Menu::Chapters && p.controls.chapters.is_empty() {
            continue;
        }
        if which == Menu::Audio {
            let (r, _) = ui.allocate_exact_size(vec2(8., 20.), Sense::hover());
            ui.painter().vline(r.center().x, r.y_range(), Stroke::new(1., white(97)));
        }
        let open = state.menu.map(Menu::root) == Some(which);
        if tool(ui, state, icon, name) {
            state.menu = (!open).then_some(which);
        }
    }
}

/// Where the title sequence ends, while it plays. Files name its chapter.
fn intro_end(chapters: &[Entry], position: f64, total: f64) -> Option<f64> {
    let now = chapters.iter().rposition(|c| c.time <= position)?;
    let title = chapters[now].title.to_lowercase();
    let named = ["intro", "opening", "opening credits", "title sequence", "op", "main title", "main titles"];
    let end = chapters.get(now + 1).map_or(total, |c| c.time);
    (named.contains(&title.trim()) && end - chapters[now].time < 300. && end - position > 2.).then_some(end)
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

/// Back, what is playing and the watch party. True to close the player.
fn heading(ui: &mut Ui, state: &mut Overlay, area: Rect, (name, detail): (&str, &str), t: f32) -> bool {
    let narrow = area.width() < 760.;
    let (inset, above) = if narrow { (10., 6.) } else { (28., 14.) };
    let height = above + 48. + 36.;
    let top = area.with_max_y(area.top() + height).translate(vec2(0., -height * 0.12 * (1. - t)));
    let mut pane = ui.new_child(UiBuilder::new().id_salt("player-head").max_rect(top));
    pane.multiply_opacity(t);
    band(&pane, top, true);
    let row = Rect::from_min_size(top.min + vec2(inset, above), vec2(top.width() - inset * 2., 48.));
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let mut left = pane.new_child(UiBuilder::new().id_salt("back").max_rect(row).layout(layout));
    let stop = tool(&mut left, state, icons::ARROW_BACK, "Back");
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let mut right = pane.new_child(UiBuilder::new().id_salt("party").max_rect(row).layout(layout));
    state.open_party |= tool(&mut right, state, icons::GROUP_ADD, "Watch together");
    if let Some(mic) = state.mic.clone() {
        let (hit, press) = mic.show(&mut right);
        state.focused |= hit.has_focus();
        state.mic_press = press;
    }
    if let Some(party) = state.party.clone().filter(|_| !narrow) {
        let words = right.painter().layout_no_wrap(party, fonts::body(14.), WHITE);
        right.add_space(4.);
        let (r, _) = right.allocate_exact_size(vec2(words.size().x + 56., 34.), Sense::hover());
        let painter = right.painter();
        painter.rect_filled(r, 17, white(31));
        icons::paint(painter, r.left_center() + vec2(24., 0.), 20., icons::GROUPS, WHITE);
        painter.galley(pos2(r.left() + 42., r.center().y - words.size().y / 2.), words, WHITE);
    }
    let x = row.left() + 48.;
    let most = right.min_rect().left() - x - 12.;
    let size = if narrow { 17. } else { 22. };
    let title = cards::lines(pane.painter(), name, fonts::heading(size), WHITE, most, 1, 0.);
    let note = cards::lines(pane.painter(), detail, fonts::body(14.), white(179), most, 1, 0.);
    let both = title.size().y + if detail.is_empty() { 0. } else { note.size().y };
    let y = row.center().y - both / 2.;
    let below = y + title.size().y;
    pane.painter().galley(pos2(x, y), title, WHITE);
    if !detail.is_empty() {
        pane.painter().galley(pos2(x, below), note, WHITE);
    }
    stop
}

pub fn show(
    ui: &mut Ui,
    p: &mut Player,
    state: &mut Overlay,
    prefs: &mut Preferences,
    (name, detail): (&str, &str),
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
    let mut stop =
        p.finished() || state.timer.is_some_and(|end| Instant::now() >= end) || shortcuts(ui, p, state, prefs);
    let position = p.position().unwrap_or_default();
    let duration = p.duration().unwrap_or_default();
    picture(ui, p, state, area);
    if state.stats {
        menus::stats(ui, p, area);
    }
    let surface = ui.allocate_rect(area, Sense::click());
    if surface.double_clicked() && prefs.double_click {
        state.click = None;
        fullscreen(ui);
    } else if surface.clicked() && state.menu.take().is_none() {
        state.click = Some(now);
    }
    if state.click.is_some_and(|at| now - at > DOUBLE_CLICK) {
        state.click = None;
        p.toggle_pause();
    }
    let visible = now - state.last_input.unwrap_or(now) < f64::from(prefs.hide_after)
        || state.menu.is_some()
        || state.preview.is_some()
        || p.paused()
        || state.mic_press.held
        || state.focused;
    state.controls = visible;
    ui.ctx().request_repaint_after(Duration::from_millis(if p.paused() { 100 } else { 12 }));
    // Subtitles move up while the controls are showing, instead of behind them.
    let controls = if visible { 116. / f64::from(area.height().max(1.)) * 100. } else { 0. };
    let place = (100. - state.sub_raise - controls).max(0.).round();
    if state.sub_place != Some(place) {
        state.sub_place = Some(place);
        p.set(c"sub-pos", place);
    }
    if !visible {
        ui.ctx().set_cursor_icon(CursorIcon::None);
    }
    let loading = !p.paused() && duration <= 0.;
    if loading {
        let spot = Rect::from_center_size(area.center(), vec2(40., 40.));
        ui.put(spot, egui::Spinner::new().size(40.).color(palette::accent()));
    }
    // The controls slide in from the edges, and out again.
    let t = motion::settle(ui.ctx().animate_bool_with_time(egui::Id::unique("player-controls"), visible, 0.18));
    let narrow = area.width() < 760.;
    state.mic_press = voice::Press::default();
    if t > 0. {
        state.focused = false;
        stop |= heading(ui, state, area, (name, detail), t);
        let split = area.width() < 768.;
        let inset = if narrow { 10. } else { 28. };
        let height = 36. + 40. + if split { 100. } else { 48. } + if narrow { 8. } else { 16. };
        let foot = area.with_min_y(area.bottom() - height).translate(vec2(0., height * 0.12 * (1. - t)));
        let mut pane = ui.new_child(UiBuilder::new().id_salt("player-foot").max_rect(foot.shrink2(vec2(inset, 0.))));
        pane.multiply_opacity(t);
        band(&pane, foot, false);
        let row =
            Rect::from_min_size(pos2(foot.left() + inset, foot.top() + 36.), vec2(foot.width() - inset * 2., 40.));
        timeline(&mut pane, p, state, row, position, duration);
        let row = Rect::from_min_size(row.left_bottom(), vec2(row.width(), 48.));
        pane.spacing_mut().item_spacing.x = 0.;
        let line = |r: Rect, salt: &str, right: bool| {
            let layout = if right {
                egui::Layout::right_to_left(egui::Align::Center)
            } else {
                egui::Layout::left_to_right(egui::Align::Center)
            };
            UiBuilder::new().id_salt(salt).max_rect(r).layout(layout)
        };
        let slider = area.width() >= 480.;
        if split {
            let id = ui.scope_id().with("transport-width");
            let wide = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(row.width());
            let middle = Rect::from_center_size(row.center(), vec2(wide, 48.));
            let mut buttons = pane.new_child(line(middle, "transport", false));
            transport(&mut buttons, p, state, prefs, position);
            ui.data_mut(|d| d.insert_temp(id, buttons.min_rect().width()));
            let below = row.translate(vec2(0., 50.));
            let mut side = pane.new_child(line(below, "tools", true));
            tools(&mut side, p, state);
            side.add_space(8.);
            volume(&mut side, p, state, slider);
        } else {
            let mut buttons = pane.new_child(line(row, "transport", false));
            transport(&mut buttons, p, state, prefs, position);
            let left = duration - position;
            if area.width() >= 936. && !p.paused() && left > 0. && p.speed() > 0. {
                let end = chrono::Local::now() + chrono::Duration::seconds((left / p.speed()) as i64);
                let text = format!("Ends at {}", end.format("%-I:%M %p"));
                let at = pos2(buttons.min_rect().right() + 12., row.center().y);
                pane.painter().text(at, Align2::LEFT_CENTER, text, fonts::body(13.), white(179));
            }
            let mut side = pane.new_child(line(row, "tools", true));
            tools(&mut side, p, state);
            side.add_space(16.);
            volume(&mut side, p, state, slider);
        }
        if visible {
            menus::show(ui, p, state, area, hub, &request, prefs);
        }
    }
    if let Some(end) = intro_end(&p.controls.chapters, position, duration) {
        let up = 32. + t * if narrow { 136. } else { 96. };
        let place = Rect::from_min_max(pos2(area.right() - 224., area.bottom() - up - 44.), area.max - vec2(24., up));
        let layout = egui::Layout::right_to_left(egui::Align::Max);
        ui.scope_builder(UiBuilder::new().max_rect(place).layout(layout), |ui| {
            if buttons::over_poster(ui, icons::FAST_FORWARD, "Skip intro").clicked() {
                p.seek_to(end);
            }
        });
    }
    note(ui, state, area);
    stop
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_intro_can_be_skipped_only_while_it_plays() {
        let chapter = |time, title: &str| super::Entry { time, title: title.into(), ..Default::default() };
        let file = [chapter(0., "Cold open"), chapter(20., "Intro"), chapter(80., "Part 1")];
        assert_eq!(super::intro_end(&file, 10., 600.), None);
        assert_eq!(super::intro_end(&file, 30., 600.), Some(80.));
        assert_eq!(super::intro_end(&file, 90., 600.), None);
        // A long chapter with that name is not a title sequence.
        assert_eq!(super::intro_end(&[chapter(0., "Opening")], 5., 600.), None);
        assert_eq!(super::intro_end(&[], 5., 600.), None);
    }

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
