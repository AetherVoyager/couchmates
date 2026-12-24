//! Settings: its pages beside the open one in wide windows, or a list that
//! opens each page in narrow ones. Also the frame of the profile page. Both
//! have a bar of their own in place of the menu bar.
use super::{Desktop, Page};
use couchmates_desktop::{buttons, cards, fonts, form::Tile, icons, palette};
use eframe::egui::{Color32, Margin, Rect, Role, ScrollArea, Sense, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2};

/// Each page, what it holds and its icon.
pub const PAGES: [(&str, &str, char); 7] = [
    ("Appearance", "Theme, accent color, poster size", icons::PALETTE),
    ("Video playback", "Languages, subtitles, resume, next episode", icons::MOVIE),
    ("Player controls", "Skip steps, auto-hide, keyboard", icons::GAMEPAD),
    ("Voice chat", "Microphone, volume, push-to-talk", icons::HEADSET_MIC),
    ("Friends", "The who's-watching bubble, sharing what you watch", icons::LIVE_TV),
    ("Trackers", "Trakt, Simkl", icons::TRACK_CHANGES),
    ("Updates", "Version, automatic updates", icons::SYSTEM_UPDATE_ALT),
];
const TOP: f32 = 56.;
/// From this width on, the list stays beside the open page.
const WIDE: f32 = 860.;
/// The widest a page gets, so a title stays near its control.
const MOST: f32 = 900.;

impl Desktop {
    /// The bar with Back and the page's name. True when Back was clicked.
    fn title_bar(ui: &mut Ui, screen: Rect, name: &str) -> bool {
        let bar = screen.with_max_y(screen.top() + TOP);
        let hit = ui.interact(bar, ui.scope_id().with("title-bar"), Sense::hover());
        hit.widget_info(|| WidgetInfo::labeled(Role::Heading, true, name));
        let words = cards::lines(ui.painter(), name, fonts::heading(22.), Color32::WHITE, bar.width() - 90., 1, 0.);
        ui.painter().galley(pos2(bar.left() + 72., bar.center().y - words.size().y / 2.), words, Color32::WHITE);
        let spot = Rect::from_center_size(pos2(bar.left() + 28., bar.center().y), vec2(40., 40.));
        ui.scope_builder(UiBuilder::new().max_rect(spot), |ui| buttons::back(ui, "Back")).inner.clicked()
    }

    /// Settings, with one of its pages open. No name is the list of them.
    pub fn settings(&mut self, ui: &mut Ui, screen: Rect, name: &'static str) {
        let ctx = ui.ctx().clone();
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let below = screen.with_min_y(screen.top() + TOP);
        let wide = screen.width() >= WIDE;
        let title = if wide || name.is_empty() { "Settings" } else { name };
        if Self::title_bar(ui, screen, title) {
            self.back(&ctx);
            return;
        }
        if !wide {
            let mut pane = ui.new_child(UiBuilder::new().max_rect(below));
            ScrollArea::vertical().id_salt(("settings", name)).auto_shrink(false).show(&mut pane, |ui| {
                if !name.is_empty() {
                    self.settings_page(ui, name);
                    ui.add_space(32.);
                    return;
                }
                for (page, note, icon) in PAGES {
                    let row = Tile::new(page).note(note).icon(icon).click();
                    let (hit, _) = row.with(ui, 24., |ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(24., 24.), Sense::hover());
                        icons::paint(ui.painter(), r.center(), 24., icons::CHEVRON_RIGHT, palette::MUTED);
                    });
                    if hit.clicked() {
                        self.go(&ctx, Page::Settings(page));
                    }
                }
            });
            return;
        }
        let name = if name.is_empty() { PAGES[0].0 } else { name };
        let list = below.with_max_x(below.left() + 300.);
        let mut pane = ui.new_child(UiBuilder::new().max_rect(list.shrink2(vec2(12., 8.))));
        ScrollArea::vertical().id_salt("settings-list").auto_shrink(false).show(&mut pane, |ui| {
            for (page, note, icon) in PAGES {
                if Tile::new(page).note(note).icon(icon).entry(page == name).show(ui).clicked() {
                    // The pages are one stop on the way back.
                    self.page = Page::Settings(page);
                }
                ui.add_space(4.);
            }
        });
        ui.painter().vline(list.right() + 0.5, list.y_range(), (1., palette::OUTLINE));
        let mut pane = ui.new_child(UiBuilder::new().max_rect(below.with_min_x(list.right() + 1.)));
        ScrollArea::vertical().id_salt(("settings", name)).auto_shrink(false).show(&mut pane, |ui| {
            let margin = Margin { left: 24, right: 24, top: 8, bottom: 32 };
            eframe::egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
                ui.set_width(ui.available_width().min(MOST));
                let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
                hit.widget_info(|| WidgetInfo::labeled(Role::Heading, true, name));
                let words = cards::lines(ui.painter(), name, fonts::heading(24.), Color32::WHITE, r.width(), 1, 0.);
                ui.painter().galley(pos2(r.left() + 16., r.center().y - words.size().y / 2.), words, Color32::WHITE);
                self.settings_page(ui, name);
            });
        });
    }

    fn settings_page(&mut self, ui: &mut Ui, page: &'static str) {
        if page == "Trackers" {
            self.community.show_trackers(ui, &self.session.as_ref().unwrap().0);
            return;
        }
        let mut changed = false;
        #[cfg(any(all(windows, target_arch = "x86_64"), test))]
        if page == "Updates" {
            changed = self.updates.settings(ui, &mut self.preferences.auto_update);
        }
        if page == "Voice chat" {
            let before = self.preferences.voice.clone();
            self.voice.microphone(ui, &mut self.preferences.voice);
            changed = self.preferences.voice != before;
        }
        changed |= self.preferences.show(ui, page);
        if changed {
            self.restyle(ui.ctx());
            self.persist();
        }
    }

    pub fn profile(&mut self, ui: &mut Ui, screen: Rect) {
        let ctx = ui.ctx().clone();
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if Self::title_bar(ui, screen, "Profile") {
            self.back(&ctx);
            return;
        }
        let mut pane = ui.new_child(UiBuilder::new().max_rect(screen.with_min_y(screen.top() + TOP)));
        let mut out = false;
        ScrollArea::vertical().id_salt("profile").auto_shrink(false).show(&mut pane, |ui| {
            let side = ((ui.available_width() - MOST) / 2.).max(0.) + 16.;
            ui.add_space(16.);
            let place =
                Rect::from_min_max(ui.cursor().min + vec2(side, 0.), pos2(ui.max_rect().right() - side, f32::INFINITY));
            ui.scope_builder(UiBuilder::new().max_rect(place), |ui| {
                ui.set_width(place.width());
                let (hub, config) = self.session.as_ref().unwrap();
                out = self.community.show_profile(ui, hub, config);
            });
            ui.add_space(40.);
        });
        if self.community.take_trackers() {
            self.go(&ctx, Page::Settings("Trackers"));
        }
        if out {
            self.logout(&ctx, false);
        }
    }
}
