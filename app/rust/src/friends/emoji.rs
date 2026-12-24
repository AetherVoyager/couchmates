//! The emoji picker under the message field. `assets/emoji.txt` is the list of
//! the Flutter app's picker (emoji_picker_flutter, MIT, Stefan Humm): one
//! category per line, with a tilde before emoji that come in skin tones. The
//! pictures come from the system's own colour emoji font.
use super::people;
use crate::{fonts, icons, palette};
use eframe::egui::{
    Align2, Color32, CursorIcon, Popup, Rect, Role, ScrollArea, Sense, Ui, WidgetInfo, pos2, scroll_area, vec2,
};
use unicode_properties::UnicodeEmoji;
use unicode_segmentation::UnicodeSegmentation;

pub const HEIGHT: f32 = 220.;
const TABS: f32 = 38.;
const COLUMNS: usize = 8;
const RECENT: usize = 28;
const TONES: [char; 5] = ['\u{1F3FB}', '\u{1F3FC}', '\u{1F3FD}', '\u{1F3FE}', '\u{1F3FF}'];
const NAMES: [(&str, char); 9] = [
    ("Recent", icons::ACCESS_TIME),
    ("Smileys", icons::TAG_FACES),
    ("Animals", icons::PETS),
    ("Food", icons::FASTFOOD),
    ("Travel", icons::LOCATION_CITY),
    ("Activities", icons::DIRECTIONS_RUN),
    ("Objects", icons::LIGHTBULB_OUTLINE),
    ("Symbols", icons::EMOJI_SYMBOLS),
    ("Flags", icons::FLAG),
];

/// A message of one to three emoji and nothing else, which is shown larger.
pub fn only(text: &str) -> bool {
    let text: String = text.split_whitespace().collect();
    let emoji = |c: char| {
        !c.is_ascii() && c.is_emoji_char()
            || matches!(c, '\u{1F3FB}'..='\u{1F3FF}' | '\u{1F1E6}'..='\u{1F1FF}' | '\u{FE0F}' | '\u{200D}')
    };
    !text.is_empty() && text.chars().all(emoji) && text.graphemes(true).count() <= 3
}

/// The emoji in a skin tone, which goes right after the person or hand.
fn toned(emoji: &str, tone: char) -> String {
    let mut chars = emoji.chars();
    let mut out: String = chars.next().into_iter().collect();
    out.push(tone);
    let rest = chars.as_str();
    out.push_str(rest.strip_prefix('\u{FE0F}').unwrap_or(rest));
    out
}

pub fn remember(recent: &mut Vec<String>, emoji: &str) {
    recent.retain(|e| e != emoji);
    recent.insert(0, emoji.to_owned());
    recent.truncate(RECENT);
}

/// Draw the picker. Gives the emoji that was picked.
pub fn show(ui: &mut Ui, tab: &mut usize, recent: &[String]) -> Option<String> {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    let width = r.width() / NAMES.len() as f32;
    for (i, (name, icon)) in NAMES.iter().enumerate() {
        let cell = Rect::from_min_size(pos2(r.left() + width * i as f32, r.top()), vec2(width, TABS));
        let hit = ui.interact(cell, ui.scope_id().with(name), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        hit.widget_info(|| WidgetInfo::selected(Role::Tab, true, *tab == i, *name));
        if hit.clicked() {
            *tab = i;
        }
        let p = ui.painter();
        if hit.hovered() || hit.has_focus() {
            p.rect_filled(cell, 0, palette::faded(Color32::WHITE, 0.08));
        }
        let ink = if *tab == i { palette::accent() } else { palette::MUTED };
        icons::paint(p, cell.center() - vec2(0., 1.), 24., *icon, ink);
        if *tab == i {
            let bar = Rect::from_center_size(pos2(cell.center().x, cell.bottom() - 1.5), vec2(24., 3.));
            p.rect_filled(bar, eframe::egui::CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 }, ink);
        }
    }
    ui.painter().hline(r.x_range(), r.top() + TABS, (1., palette::OUTLINE));
    let area = r.with_min_y(r.top() + TABS + 1.);
    let list: Vec<&str> = match tab {
        0 => recent.iter().map(String::as_str).collect(),
        _ => include_str!("../../assets/emoji.txt").lines().nth(*tab - 1).unwrap_or_default().split(' ').collect(),
    };
    if list.is_empty() {
        let g = people::body_small().line(ui.painter(), "Your recent emoji show here", palette::MUTED, area.width());
        ui.painter().galley(area.center() - g.size() / 2., g, palette::MUTED);
        return None;
    }
    let mut picked = None;
    let cell = area.width() / COLUMNS as f32;
    let mut ui = ui.new_child(eframe::egui::UiBuilder::new().max_rect(area).id_salt(("emoji", *tab)));
    ui.spacing_mut().item_spacing = vec2(0., 0.);
    ScrollArea::vertical()
        .auto_shrink(false)
        .scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show_rows(&mut ui, cell, list.len().div_ceil(COLUMNS), |ui, rows| {
            for row in rows {
                ui.horizontal(|ui| {
                    for entry in list.iter().skip(row * COLUMNS).take(COLUMNS) {
                        let emoji = entry.trim_start_matches('~');
                        let tones = entry.len() != emoji.len();
                        let (r, hit) = ui.allocate_exact_size(vec2(cell, cell), Sense::click());
                        let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
                        hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, emoji));
                        if hit.hovered() || hit.has_focus() {
                            ui.painter().circle_filled(r.center(), cell / 2., palette::faded(Color32::WHITE, 0.08));
                        }
                        draw(ui, r, emoji);
                        if tones {
                            // The corner that says a right click or long press has more.
                            let c = r.right_bottom() - vec2(4., 4.);
                            ui.painter().add(eframe::egui::Shape::convex_polygon(
                                vec![c, c - vec2(6., 0.), c - vec2(0., 6.)],
                                palette::MUTED,
                                (0., Color32::TRANSPARENT),
                            ));
                            Popup::context_menu(&hit).show(|ui| {
                                ui.spacing_mut().item_spacing = vec2(0., 0.);
                                ui.horizontal(|ui| {
                                    let all = std::iter::once(emoji.to_owned())
                                        .chain(TONES.iter().map(|tone| toned(emoji, *tone)));
                                    for emoji in all {
                                        let (r, hit) = ui.allocate_exact_size(vec2(36., 36.), Sense::click());
                                        if hit.hovered() {
                                            ui.painter().rect_filled(r, palette::RADIUS, palette::RAISED);
                                        }
                                        draw(ui, r, &emoji);
                                        if hit.clicked() {
                                            picked = Some(emoji);
                                            ui.close();
                                        }
                                    }
                                });
                            });
                        }
                        if hit.clicked() {
                            picked = Some(emoji.to_owned());
                        }
                    }
                });
            }
        });
    picked
}

fn draw(ui: &Ui, r: Rect, emoji: &str) {
    ui.painter().text(r.center(), Align2::CENTER_CENTER, emoji, fonts::body(24.), Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_only_for_a_few_emoji_alone() {
        for yes in ["🍿", "🎉 🎉", "👩\u{200D}👧", "👍🏽👍🏽👍🏽", "🇮🇳", "❤️"] {
            assert!(only(yes), "{yes}");
        }
        for no in ["", " ", "ok 🍿", "🍿🍿🍿🍿", "123", "#"] {
            assert!(!only(no), "{no}");
        }
    }

    #[test]
    fn list_is_whole_and_tones_go_after_the_base() {
        let lines: Vec<_> = include_str!("../../assets/emoji.txt").lines().collect();
        assert_eq!(lines.len(), NAMES.len() - 1);
        assert_eq!(lines.iter().map(|l| l.split(' ').count()).sum::<usize>(), 1625);
        assert_eq!(toned("👍", TONES[2]), "👍🏽");
        assert_eq!(toned("✌\u{FE0F}", TONES[0]), "✌🏻");
        assert_eq!(toned("🧗\u{200D}♂\u{FE0F}", TONES[4]), "🧗🏿\u{200D}♂\u{FE0F}");
    }

    #[test]
    fn recent_puts_the_last_one_first() {
        let mut recent = Vec::new();
        for e in ["a", "b", "a"] {
            remember(&mut recent, e);
        }
        assert_eq!(recent, ["a", "b"]);
        for i in 0..40 {
            remember(&mut recent, &i.to_string());
        }
        assert_eq!((recent.len(), recent[0].as_str()), (RECENT, "39"));
    }
}
