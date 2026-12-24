//! Material Icons (Round), the icon set of the Flutter app. The whole font is
//! bundled, so a missing icon only needs its line below: names and code points
//! are in google/material-design-icons, font/MaterialIconsRound-Regular.codepoints.
use crate::{fonts, palette};
use eframe::egui::{
    Align2, Color32, CursorIcon, Painter, Pos2, Rect, Response, Role, Sense, Shape, Stroke, Ui, WidgetInfo, vec2,
};

/// Draw an icon centred on a point. `size` is its box, as in Flutter's `Icon`.
pub fn paint(p: &Painter, center: Pos2, size: f32, icon: char, color: Color32) {
    if icon == TAG_FACES {
        return smiley(p, center, size / 24., color);
    }
    if icon == THUMB_UP_OUTLINE {
        return thumb(p, center, size / 24., color);
    }
    p.text(center, Align2::CENTER_CENTER, icon, fonts::icon(size), color);
}

/// The outlined thumb of Flutter's icons, which the rounded font only has filled.
fn thumb(p: &Painter, c: Pos2, unit: f32, color: Color32) {
    let at = |(x, y): (f32, f32)| c + vec2(x - 12., y - 12.) * unit;
    let hand = [(8., 9.), (14., 3.), (14.6, 3.6), (13.3, 9.), (22., 9.), (22., 12.), (18.8, 20.), (8., 20.)];
    p.add(Shape::closed_line(hand.map(at).to_vec(), (2. * unit, color)));
    p.rect_filled(Rect::from_min_max(at((1., 9.)), at((5., 21.))), unit, color);
}

/// The outlined smiley of Flutter's icons, which the rounded font only has filled.
fn smiley(p: &Painter, c: Pos2, unit: f32, color: Color32) {
    p.circle_stroke(c, 9. * unit, (2. * unit, color));
    for x in [-3.5, 3.5] {
        p.circle_filled(c + vec2(x, -2.5) * unit, 1.5 * unit, color);
    }
    let mouth = (0..=12).map(|i| {
        let angle = (21. + 138. * i as f32 / 12.).to_radians();
        c + vec2(5.5 * angle.cos(), 5.5 * angle.sin()) * unit
    });
    p.add(Shape::convex_polygon(mouth.collect(), color, Stroke::NONE));
}

/// A round button showing one icon, which brightens under the pointer.
/// `size` is the icon's; the button is 16 larger.
pub fn button(ui: &mut Ui, icon: char, size: f32, tooltip: &str) -> Response {
    tinted(ui, icon, size, tooltip, palette::MUTED)
}

/// Like `button`, in a colour of its own.
pub fn tinted(ui: &mut Ui, icon: char, size: f32, tooltip: &str, color: Color32) -> Response {
    let (r, hit) = ui.allocate_exact_size(vec2(size, size) + vec2(16., 16.), Sense::click());
    let enabled = ui.is_enabled();
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, tooltip));
    let hot = enabled && (hit.hovered() || hit.has_focus());
    if hot {
        ui.painter().circle_filled(r.center(), r.width() / 2., Color32::from_white_alpha(20));
    }
    if hit.has_focus() {
        ui.painter().circle_stroke(r.center(), r.width() / 2. - 1., (2., palette::accent()));
    }
    let ink = if hot && color == palette::MUTED { Color32::WHITE } else { color };
    paint(ui.painter(), r.center(), size, icon, ink);
    let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
    if tooltip.is_empty() { hit } else { hit.on_hover_text(tooltip) }
}

pub const ACCESS_TIME: char = '\u{e192}';
pub const ADD: char = '\u{e145}';
pub const ARROW_BACK: char = '\u{e5c4}';
pub const ARROW_DROP_DOWN: char = '\u{e5c5}';
pub const ARROW_FORWARD: char = '\u{e5c8}';
pub const ARROW_OUTWARD: char = '\u{f8ce}';
pub const ASPECT_RATIO: char = '\u{e85b}';
pub const AUDIOTRACK: char = '\u{e3a1}';
pub const AUTO_AWESOME: char = '\u{e65f}';
pub const BEDTIME: char = '\u{ef44}';
pub const BLOCK: char = '\u{e14b}';
pub const BLUETOOTH_AUDIO: char = '\u{e60f}';
pub const BOOKMARK: char = '\u{e866}';
pub const BOOKMARK_BORDER: char = '\u{e867}';
pub const CANCEL: char = '\u{e5c9}';
pub const CHAT_BUBBLE: char = '\u{e0ca}';
pub const CHAT_BUBBLE_OUTLINE: char = '\u{e0cb}';
pub const CHECK: char = '\u{e5ca}';
pub const CHECK_BOX: char = '\u{e834}';
pub const CHECK_BOX_OUTLINE_BLANK: char = '\u{e835}';
pub const CHECK_CIRCLE: char = '\u{e86c}';
pub const CHECK_CIRCLE_OUTLINE: char = '\u{e92d}';
pub const CHEVRON_LEFT: char = '\u{e5cb}';
pub const CHEVRON_RIGHT: char = '\u{e5cc}';
pub const CLEAR_ALL: char = '\u{e0b8}';
pub const CLOSE: char = '\u{e5cd}';
pub const CLOSED_CAPTION_OFF: char = '\u{f1dc}';
pub const CLOSED_CAPTION: char = '\u{e01c}';
pub const CLOUD_OFF: char = '\u{e2c1}';
pub const COMPUTER: char = '\u{e30a}';
pub const CONTENT_COPY: char = '\u{f08a}';
pub const CONTRAST: char = '\u{eb37}';
pub const DELETE_OUTLINE: char = '\u{e92e}';
pub const DEVICES_OTHER: char = '\u{e337}';
pub const DIRECTIONS_RUN: char = '\u{e566}';
pub const DNS: char = '\u{e875}';
pub const DONE_ALL: char = '\u{e877}';
pub const DOWNLOADING: char = '\u{f001}';
pub const EDIT: char = '\u{e3c9}';
pub const EMOJI_EMOTIONS: char = '\u{ea22}';
pub const EMOJI_SYMBOLS: char = '\u{ea1e}';
pub const ERROR_OUTLINE: char = '\u{e001}';
pub const EVENT: char = '\u{e878}';
pub const EXPAND_LESS: char = '\u{e5ce}';
pub const EXPAND_MORE: char = '\u{e5cf}';
pub const FASTFOOD: char = '\u{e57a}';
pub const FAST_FORWARD: char = '\u{e01f}';
pub const FAST_REWIND: char = '\u{e020}';
pub const FIRE: char = '\u{ef55}';
pub const FLAG: char = '\u{e153}';
pub const FORMAT_SIZE: char = '\u{e245}';
pub const FORUM: char = '\u{e0bf}';
pub const FORWARD_10: char = '\u{e056}';
pub const FORWARD_30: char = '\u{e057}';
pub const FORWARD_5: char = '\u{e058}';
pub const FORMAT_LIST_NUMBERED: char = '\u{e242}';
pub const FULLSCREEN: char = '\u{e5d0}';
pub const FULLSCREEN_EXIT: char = '\u{e5d1}';
pub const GAMEPAD: char = '\u{e30f}';
pub const GRAPHIC_EQ: char = '\u{e1b8}';
pub const GROUP_ADD: char = '\u{e7f0}';
pub const GROUP: char = '\u{e7ef}';
pub const GROUPS: char = '\u{f233}';
pub const HEADSET_MIC: char = '\u{e311}';
pub const HISTORY: char = '\u{e889}';
pub const HOME: char = '\u{e88a}';
pub const HOURGLASS_TOP: char = '\u{ea5b}';
pub const INBOX: char = '\u{e156}';
pub const INFO: char = '\u{e88e}';
pub const INFO_OUTLINE: char = '\u{e88f}';
pub const KEYBOARD: char = '\u{e312}';
pub const KEYBOARD_VOICE: char = '\u{e31d}';
pub const LIGHTBULB_OUTLINE: char = '\u{e90f}';
pub const LIST: char = '\u{e896}';
pub const LIVE_TV: char = '\u{e639}';
pub const LOCATION_CITY: char = '\u{e7f1}';
pub const LOCK: char = '\u{e897}';
pub const LOCK_OUTLINE: char = '\u{e899}';
pub const LOGIN: char = '\u{ea77}';
pub const LOGOUT: char = '\u{e9ba}';
pub const MENU: char = '\u{e5d2}';
pub const MIC: char = '\u{e029}';
pub const MIC_NONE: char = '\u{e02a}';
pub const MIC_OFF: char = '\u{e02b}';
pub const MORE_HORIZ: char = '\u{eae1}';
pub const MORE_VERT: char = '\u{e5d4}';
pub const MOVIE: char = '\u{e02c}';
pub const NEW_RELEASES: char = '\u{e031}';
pub const NOTIFICATIONS_NONE: char = '\u{e7f5}';
pub const OPEN_IN_NEW: char = '\u{e89e}';
pub const PALETTE: char = '\u{e40a}';
pub const PASSWORD: char = '\u{f042}';
pub const PAUSE: char = '\u{e034}';
pub const PERSON: char = '\u{e7fd}';
pub const PERSON_OUTLINE: char = '\u{e7ff}';
pub const PETS: char = '\u{e91d}';
pub const PHOTO_CAMERA: char = '\u{e412}';
pub const PHOTO_SIZE_SELECT_LARGE: char = '\u{e433}';
pub const PLAYLIST_ADD: char = '\u{e03b}';
pub const PLAY_CIRCLE: char = '\u{e039}';
pub const PLAY_ARROW: char = '\u{e037}';
pub const PUSH_PIN: char = '\u{f10d}';
pub const QUERY_BUILDER: char = '\u{e8ae}';
pub const RADIO_BUTTON_CHECKED: char = '\u{e837}';
pub const RADIO_BUTTON_UNCHECKED: char = '\u{e836}';
pub const RECORD_VOICE_OVER: char = '\u{e91f}';
pub const REFRESH: char = '\u{e5d5}';
pub const REMOVE: char = '\u{e15b}';
pub const REMOVE_DONE: char = '\u{e9d3}';
pub const REPLAY: char = '\u{e042}';
pub const REPLAY_10: char = '\u{e059}';
pub const REPLAY_30: char = '\u{e05a}';
pub const REPLAY_5: char = '\u{e05b}';
pub const SCHEDULE: char = '\u{e8b5}';
pub const SEARCH: char = '\u{e8b6}';
pub const SEARCH_OFF: char = '\u{ea76}';
pub const SEND: char = '\u{e163}';
pub const SETTINGS: char = '\u{e8b8}';
pub const SHUFFLE: char = '\u{e043}';
pub const SKIP_NEXT: char = '\u{e044}';
pub const SKIP_PREVIOUS: char = '\u{e045}';
pub const SPEAKER: char = '\u{e32d}';
pub const SPEED: char = '\u{e9e4}';
pub const STAR: char = '\u{e838}';
pub const SUBTITLES: char = '\u{e048}';
pub const SYNC: char = '\u{e627}';
pub const SYSTEM_UPDATE_ALT: char = '\u{e8d7}';
pub const TAG_FACES: char = '\u{e420}';
pub const THEATERS: char = '\u{e8da}';
pub const THUMB_UP: char = '\u{e8dc}';
pub const THUMB_UP_OUTLINE: char = '\u{e9f3}';
pub const TIMER: char = '\u{e425}';
pub const TRACK_CHANGES: char = '\u{e8e1}';
pub const TUNE: char = '\u{e429}';
pub const UNDO: char = '\u{e166}';
pub const VERIFIED: char = '\u{ef76}';
pub const VIDEOCAM: char = '\u{e04b}';
pub const VIDEO_FILE: char = '\u{eb87}';
pub const VIDEO_LIBRARY: char = '\u{e04a}';
pub const VISIBILITY: char = '\u{e8f4}';
pub const VISIBILITY_OFF: char = '\u{e8f5}';
pub const VOLUME_DOWN: char = '\u{e04d}';
pub const VOLUME_MUTE: char = '\u{e04e}';
pub const VOLUME_OFF: char = '\u{e04f}';
pub const VOLUME_UP: char = '\u{e050}';
pub const WEEKEND: char = '\u{e16b}';
