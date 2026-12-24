//! The menu across the top of wide windows, and the drawer that takes its
//! place in narrow ones. After the Flutter app's home_screen.dart.
use super::{Desktop, Page, design};
use couchmates_desktop::{
    art::{Art, Kind, Look},
    cards,
    catalog::Row,
    fonts, form, icons, motion, palette,
};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Frame, Id, Margin, Popup, Rect, Response, Role, ScrollArea, Sense,
    Shadow, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};

/// Height of the menu bar, and of the plain bar in narrow windows.
pub const BAR: f32 = 72.;
pub const NARROW_BAR: f32 = 56.;
/// Below this width the menu moves into a drawer.
pub const NARROW: f32 = 820.;
const DRAWER: f32 = 264.;

/// Something chosen in the menu.
pub enum Go {
    Page(Page),
    Party,
    Refresh,
    SignOut,
}

fn white(alpha: f32) -> Color32 {
    Color32::WHITE.gamma_multiply(alpha)
}

/// The panel of a menu that drops from the bar, in the page's own colour.
pub fn panel(shade: Color32) -> Frame {
    Frame::NONE
        .fill(shade.lerp_to_gamma(Color32::WHITE, 0.07))
        .stroke(Stroke::new(1., Color32::from_white_alpha(26)))
        .corner_radius(14)
        .inner_margin(Margin::same(8))
        .shadow(Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(110) })
}

/// One of the places to go.
fn tab(ui: &mut Ui, name: &str, selected: bool, badge: bool, menu: bool) -> Response {
    let font = if selected { fonts::bold(15.) } else { fonts::semibold(15.) };
    let words = ui.painter().layout_no_wrap(name.to_owned(), font, Color32::WHITE);
    let extra = if menu { 18. } else { 0. };
    let (space, hit) = ui.allocate_exact_size(vec2(words.size().x + extra + 30., 38.), Sense::click());
    hit.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, name));
    let r = space.shrink2(vec2(2., 0.));
    let hot = hit.hovered() || hit.has_focus();
    let ctx = ui.ctx();
    let on = ctx.animate_bool_with_time(hit.id.with("on"), selected, 0.19);
    let over = ctx.animate_bool_with_time(hit.id.with("over"), hot, 0.19);
    let p = ui.painter();
    p.rect(r, 19, white((0.085 * over).max(0.16 * on)), Stroke::new(1., white(0.19 * on)), StrokeKind::Inside);
    if hit.has_focus() {
        p.rect_stroke(r, 19, Stroke::new(2., palette::accent()), StrokeKind::Inside);
    }
    let ink = white(0.72 + 0.28 * on.max(over));
    let at = pos2(r.left() + 13., r.center().y - words.size().y / 2.);
    if badge {
        p.circle_filled(pos2(at.x + words.size().x + 3., at.y + 2.), 3.5, palette::accent());
    }
    let end = at.x + words.size().x;
    p.galley_with_override_text_color(at, words, ink);
    if menu {
        icons::paint(p, pos2(end + 9., r.center().y + 1.8 * over), 18., icons::EXPAND_MORE, ink);
    }
    hit.on_hover_cursor(CursorIcon::PointingHand)
}

/// The search field in the bar: a quiet pill that opens Search.
fn search_pill(ui: &mut Ui, compact: bool, selected: bool) -> Response {
    let (r, hit) = ui.allocate_exact_size(vec2(if compact { 40. } else { 210. }, 40.), Sense::click());
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Search"));
    let hot = hit.hovered() || hit.has_focus();
    let p = ui.painter();
    let fill = white(if selected { 0.18 } else { 0.1 } + if hot { 0.05 } else { 0. });
    p.rect(r, 20, fill, Stroke::new(1., white(if selected { 0.35 } else { 0.12 })), StrokeKind::Inside);
    if compact {
        icons::paint(p, r.center(), 20., icons::SEARCH, white(0.8));
        return hit.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Search (Ctrl+K)");
    }
    icons::paint(p, r.left_center() + vec2(24., 0.), 20., icons::SEARCH, white(0.75));
    p.text(r.left_center() + vec2(44., 0.), Align2::LEFT_CENTER, "Search", fonts::body(14.), white(0.65));
    let keys = p.layout_no_wrap("Ctrl K".into(), fonts::semibold(11.), white(0.7));
    let place = Rect::from_min_max(
        pos2(r.right() - 24. - keys.size().x, r.center().y - 10.),
        pos2(r.right() - 12., r.center().y + 10.),
    );
    p.rect_stroke(place, 5, Stroke::new(1., white(0.24)), StrokeKind::Inside);
    p.galley(place.center() - keys.size() / 2., keys, Color32::WHITE);
    hit.on_hover_cursor(CursorIcon::PointingHand)
}

/// A place in a menu, with a check when it is the open one.
pub fn choice(ui: &mut Ui, name: &str, selected: bool, width: f32) -> bool {
    let (r, hit) = ui.allocate_exact_size(vec2(width, 42.), Sense::click());
    hit.widget_info(|| WidgetInfo::selected(Role::MenuItemRadio, true, selected, name));
    let hot = hit.hovered() || hit.has_focus();
    let p = ui.painter();
    p.rect_filled(
        r,
        8,
        white(if hot {
            0.09
        } else if selected {
            0.05
        } else {
            0.
        }),
    );
    let font = if selected { fonts::semibold(15.) } else { fonts::body(15.) };
    let words = cards::lines(p, name, font, white(if selected { 1. } else { 0.82 }), width - 52., 1, 0.);
    p.galley(pos2(r.left() + 14., r.center().y - words.size().y / 2.), words, Color32::WHITE);
    if selected {
        icons::paint(p, r.right_center() - vec2(20., 0.), 18., icons::CHECK, palette::accent());
    }
    hit.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Whose list it is: an icon, its colour and the words.
fn origin(row: &Row) -> (char, Color32, String) {
    match &row.addon {
        None => (icons::CHECK_CIRCLE, palette::accent(), "Your library".into()),
        Some(addon) => (icons::ARROW_OUTWARD, palette::MUTED, format!("From {addon}")),
    }
}

/// A list in the Libraries menu. The library's own are over a backdrop of one
/// of their titles. Those from add-ons are plain, as they may hold titles that
/// aren't in the library.
fn catalog(ui: &mut Ui, art: &mut Art, row: &Row, name: &str, picture: Option<&str>, on: bool, width: f32) -> bool {
    let (r, hit) = ui.allocate_exact_size(vec2(width, if row.addon.is_some() { 58. } else { 84. }), Sense::click());
    let (icon, ink, words) = origin(row);
    hit.widget_info(|| WidgetInfo::selected(Role::MenuItemRadio, true, on, format!("{name}, {words}")));
    if !ui.is_rect_visible(r) {
        return false;
    }
    let card = r.shrink2(vec2(6., 4.));
    let grown = ui.ctx().animate_bool_with_time(hit.id.with("grown"), hit.hovered() || hit.has_focus(), 0.2);
    let look = Look::new(Kind::Wide).radius(palette::RADIUS).align(0.5, 0.25).zoom(1. + 0.05 * grown);
    if row.addon.is_some() {
        ui.painter().rect_filled(card, palette::RADIUS, white(0.03 + 0.06 * grown));
    } else {
        if !art.cover(ui, card, picture, look) {
            cards::horizon(ui.painter(), card, name);
        }
        let shade = Color32::from_black_alpha((150. - 25. * grown) as u8);
        ui.painter().rect_filled(card, palette::RADIUS, shade);
    }
    let p = ui.painter();
    let edge = white(0.12).lerp_to_gamma(palette::accent(), if on { 1. } else { grown });
    p.rect_stroke(card, palette::RADIUS, Stroke::new(1. + grown.max(f32::from(on)), edge), StrokeKind::Inside);
    let left = card.left() + 14.;
    let title = cards::lines(p, name, fonts::semibold(16.), Color32::WHITE, card.width() - 28., 1, 0.);
    p.galley(pos2(left, card.center().y - 21.), title, Color32::WHITE);
    icons::paint(p, pos2(left + 7., card.center().y + 13.), 14., icon, ink);
    let words = cards::lines(p, &words, fonts::body(12.), white(0.88), card.width() - 50., 1, 0.);
    p.galley(pos2(left + 20., card.center().y + 13. - words.size().y / 2.), words, ink);
    hit.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// A line of the account menu.
fn action(ui: &mut Ui, icon: char, name: &str, width: f32) -> bool {
    let (r, hit) = ui.allocate_exact_size(vec2(width, 48.), Sense::click());
    hit.widget_info(|| WidgetInfo::labeled(Role::MenuItem, true, name));
    let p = ui.painter();
    if hit.hovered() || hit.has_focus() {
        p.rect_filled(r, 0, white(0.08));
    }
    icons::paint(p, r.left_center() + vec2(28., 0.), 24., icon, palette::MUTED);
    p.text(r.left_center() + vec2(56., 0.), Align2::LEFT_CENTER, name, fonts::body(16.), Color32::WHITE);
    hit.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn rule(ui: &mut Ui, width: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(width, 17.), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1., palette::OUTLINE));
}

impl Desktop {
    /// The kinds of catalogs, in the order the server lists them.
    fn groups(&self) -> Vec<String> {
        let mut groups: Vec<String> = Vec::new();
        for row in &self.rows {
            if !groups.contains(&row.group) {
                groups.push(row.group.clone());
            }
        }
        groups
    }

    fn libraries(&mut self, ui: &mut Ui) -> Option<Go> {
        const WIDTH: f32 = 300.;
        let mut go = None;
        ui.set_width(WIDTH);
        ui.spacing_mut().item_spacing.y = 0.;
        let groups = self.groups();
        let mut shown = Vec::new();
        let tall = ui.ctx().content_rect().height() - 120.;
        ui.set_max_height(tall);
        ScrollArea::vertical().max_height(tall).show(ui, |ui| {
            for (i, group) in groups.iter().enumerate() {
                if groups.len() > 1 {
                    ui.add_space(if i == 0 { 6. } else { 14. });
                    let (r, _) = ui.allocate_exact_size(vec2(WIDTH, 22.), Sense::hover());
                    let mut text = egui::text::LayoutJob::default();
                    let mut format = egui::TextFormat::simple(fonts::bold(11.), white(0.5));
                    format.extra_letter_spacing = 1.2;
                    text.append(&group.to_uppercase(), 0., format);
                    let words = ui.painter().layout_job(text);
                    ui.painter().galley(r.min + vec2(14., 0.), words, Color32::WHITE);
                }
                for row in self.rows.iter().filter(|r| r.group == *group) {
                    let name = if groups.len() > 1 { &row.name } else { &row.title };
                    let page = Page::Library(row.title.clone());
                    // Lists often start with the same title, so each takes one
                    // that isn't shown yet.
                    let pictures = || row.items.iter().filter_map(|i| i.background.as_deref());
                    let picture = pictures().find(|p| !shown.contains(p)).or_else(|| pictures().next());
                    if row.addon.is_none() {
                        shown.extend(picture);
                    }
                    if catalog(ui, &mut self.art, row, name, picture, self.page == page, WIDTH) {
                        go = Some(Go::Page(page));
                        ui.close();
                    }
                }
            }
        });
        go
    }

    /// The user's picture, which opens the account menu.
    fn account(&mut self, ui: &mut Ui, named: bool) -> Option<Go> {
        const WIDTH: f32 = 240.;
        let ctx = ui.ctx().clone();
        let (hub, config) = self.session.as_ref()?;
        let me = self.community.me(config);
        let (name, username) = (me.name.clone(), me.username.clone().unwrap_or_default());
        let picture = self.community.picture(&ctx, hub, config);
        let size = vec2(if named { DRAWER - 86. } else { 46. }, 46.);
        let (r, hit) = ui.allocate_exact_size(size, Sense::click());
        hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Profile"));
        let p = ui.painter();
        let center = r.left_center() + vec2(23., 0.);
        form::face(p, center, 17., &name, picture);
        if hit.hovered() || hit.has_focus() {
            p.circle_stroke(center, 19.5, Stroke::new(2., white(0.6)));
        }
        if named {
            let words = cards::lines(p, &name, fonts::semibold(14.), Color32::WHITE, size.x - 80., 1, 0.);
            let end = r.left() + 52. + words.size().x;
            p.galley(pos2(r.left() + 52., r.center().y - words.size().y / 2.), words, Color32::WHITE);
            icons::paint(p, pos2(end + 13., r.center().y), 18., icons::EXPAND_MORE, palette::MUTED);
        }
        let hit = hit.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Profile");
        let mut go = None;
        let frame = Frame::NONE
            .fill(palette::PANEL)
            .corner_radius(palette::RADIUS)
            .inner_margin(Margin::symmetric(0, 8))
            .shadow(Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(140) });
        Popup::menu(&hit).frame(frame).show(|ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing.y = 0.;
            let (r, _) = ui.allocate_exact_size(vec2(WIDTH, 60.), Sense::hover());
            let p = ui.painter();
            form::face(p, r.left_center() + vec2(36., 0.), 20., &name, picture);
            let title = cards::lines(p, &name, fonts::semibold(14.), Color32::WHITE, WIDTH - 88., 1, 0.);
            p.galley(pos2(r.left() + 72., r.center().y - 19.), title, Color32::WHITE);
            let user = cards::lines(p, &format!("@{username}"), fonts::body(14.), palette::MUTED, WIDTH - 88., 1, 0.);
            p.galley(pos2(r.left() + 72., r.center().y + 1.), user, Color32::WHITE);
            rule(ui, WIDTH);
            for (icon, text, choice) in [
                (icons::PERSON_OUTLINE, "Profile", Go::Page(Page::Profile)),
                (icons::SETTINGS, "Settings", Go::Page(Page::Settings(""))),
                (icons::LOGOUT, "Sign out", Go::SignOut),
            ] {
                if text == "Sign out" {
                    rule(ui, WIDTH);
                }
                if action(ui, icon, text, WIDTH) {
                    go = Some(choice);
                    ui.close();
                }
            }
        });
        go
    }

    fn refresh_button(&self, ui: &mut Ui) -> Option<Go> {
        if self.browsing.busy() {
            let (r, _) = ui.allocate_exact_size(vec2(40., 40.), Sense::hover());
            let spot = Rect::from_center_size(r.center(), vec2(18., 18.));
            ui.put(spot, egui::Spinner::new().size(18.).color(palette::MUTED));
            return None;
        }
        icons::button(ui, icons::REFRESH, 22., "Refresh").clicked().then_some(Go::Refresh)
    }

    /// Draw the bar over the page. `solid` once the page has scrolled under it.
    pub fn menu_bar(&mut self, ui: &mut Ui, screen: Rect, solid: bool) -> Option<Go> {
        let width = screen.width();
        let gutter = palette::gutter(width);
        let bar = Rect::from_min_size(screen.min, vec2(width, BAR));
        let t = ui.ctx().animate_bool_with_time(Id::unique("bar-solid"), solid, 0.24);
        let shade = self.shade;
        let p = ui.painter();
        p.add(
            Shadow { offset: [0, 0], blur: 24, spread: 0, color: Color32::from_black_alpha((89. * t) as u8) }
                .as_shape(bar, 0),
        );
        p.rect_filled(bar, 0, shade.lerp_to_gamma(Color32::BLACK, 0.38).gamma_multiply(t));
        p.hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1., white(0.06 * t)));
        // The bar takes the clicks that miss its buttons.
        ui.interact(bar, Id::unique("bar"), Sense::click());

        let mut go = None;
        let mut ui = ui.new_child(
            UiBuilder::new()
                .max_rect(bar.shrink2(vec2(gutter, 0.)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let named = width >= 1100.;
        let name = ui.painter().layout_no_wrap("Couchmates".into(), fonts::heading(20.), Color32::WHITE);
        let size = vec2(if named { 52. + name.size().x } else { 42. }, 54.);
        let (r, hit) = ui.allocate_exact_size(size, Sense::click());
        hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Couchmates, home"));
        design::mark(ui.painter(), r.left_center() + vec2(21., 0.), 42.);
        if named {
            ui.painter().galley(pos2(r.left() + 52., r.center().y - name.size().y / 2.), name, Color32::WHITE);
        }
        if hit.has_focus() {
            ui.painter().rect_stroke(r, 10, Stroke::new(2., palette::accent()), StrokeKind::Outside);
        }
        if hit.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            go = Some(Go::Page(Page::Home));
        }
        ui.add_space(if named { 36. } else { 16. });

        if tab(&mut ui, "Home", self.page == Page::Home, false, false).clicked() {
            go = Some(Go::Page(Page::Home));
        }
        if !self.rows.is_empty() {
            let hit = tab(&mut ui, "Libraries", matches!(self.page, Page::Library(_)), false, true);
            let menu = Popup::menu(&hit).gap(8.).frame(panel(shade)).show(|ui| self.libraries(ui));
            go = menu.and_then(|m| m.inner).or(go);
        }
        let unseen = self.requests.unseen();
        for (name, page, badge) in [("My list", Page::MyList, false), ("Requests", Page::Requests, unseen)] {
            if tab(&mut ui, name, self.page == page, badge, false).clicked() {
                go = Some(Go::Page(page));
            }
        }
        if tab(&mut ui, "Watch together", false, self.room.code().is_some(), false).clicked() {
            go = Some(Go::Party);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            go = self.account(ui, false).or(go.take());
            ui.add_space(4.);
            go = self.refresh_button(ui).or(go.take());
            ui.add_space(6.);
            if search_pill(ui, width < 1200., self.page == Page::Search).clicked() {
                go = Some(Go::Page(Page::Search));
            }
        });
        go
    }

    /// The plain bar of narrow windows, with the button that opens the drawer.
    pub fn narrow_bar(&mut self, ui: &mut Ui, screen: Rect) {
        let bar = Rect::from_min_size(screen.min, vec2(screen.width(), NARROW_BAR));
        ui.painter().rect_filled(bar, 0, palette::background());
        ui.interact(bar, Id::unique("bar"), Sense::click());
        design::mark(ui.painter(), bar.center(), 30.);
        let spot = Rect::from_center_size(bar.left_center() + vec2(28., 0.), vec2(40., 40.));
        ui.scope_builder(UiBuilder::new().max_rect(spot), |ui| {
            if icons::button(ui, icons::MENU, 24., "Menu").clicked() {
                self.drawer = true;
            }
        });
        if self.requests.unseen() || self.room.code().is_some() {
            ui.painter().circle_filled(spot.center() + vec2(10., -9.), 4., palette::accent());
        }
    }

    /// The menu of narrow windows, sliding in over the page.
    pub fn drawer(&mut self, ctx: &egui::Context, screen: Rect) -> Option<Go> {
        let t = motion::settle(ctx.animate_bool_with_time(Id::unique("drawer-open"), self.drawer, 0.22));
        if t == 0. {
            return None;
        }
        let r = Rect::from_min_size(
            screen.min - vec2(DRAWER * (1. - t), 0.),
            vec2(DRAWER.min(screen.width() - 40.), screen.height()),
        );
        let mut go = None;
        let shown = egui::Area::new(Id::unique("drawer"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .constrain(false)
            .show(ctx, |ui| {
                let back = ui.interact(screen, Id::unique("drawer-back"), Sense::click());
                ui.painter().rect_filled(screen, 0, Color32::from_black_alpha((138. * t) as u8));
                ui.interact(r, Id::unique("drawer-panel"), Sense::click());
                ui.painter().rect_filled(r, CornerRadius { ne: 16, se: 16, ..Default::default() }, palette::PANE);
                let mut ui = ui.new_child(UiBuilder::new().max_rect(r));
                ui.spacing_mut().item_spacing.y = 0.;
                go = self.drawer_items(&mut ui, r);
                back.clicked()
            });
        if shown.inner || go.is_some() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.drawer = false;
        }
        go
    }

    fn drawer_items(&mut self, ui: &mut Ui, r: Rect) -> Option<Go> {
        let mut go = None;
        let line = |ui: &mut Ui, icon: char, name: &str, selected: bool, badge: bool, count: usize| {
            let (r, hit) = ui.allocate_exact_size(vec2(r.width(), 48.), Sense::click());
            hit.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, name));
            let hot = hit.hovered() || hit.has_focus();
            let p = ui.painter();
            let tile = Rect::from_min_size(r.min + vec2(16., 2.), vec2(44., 44.));
            let accent = palette::accent();
            if selected || hot {
                p.rect_filled(tile, 12, if selected { accent.gamma_multiply(0.16) } else { white(0.07) });
            }
            let ink = if selected {
                accent
            } else if hot {
                Color32::WHITE
            } else {
                palette::MUTED
            };
            icons::paint(p, tile.center(), 22., icon, ink);
            if badge {
                p.circle_filled(tile.center() + vec2(9., -9.), 4., accent);
            }
            let (font, ink) = if selected {
                (fonts::bold(14.), Color32::WHITE)
            } else {
                (fonts::semibold(14.), if hot { Color32::WHITE } else { palette::MUTED })
            };
            p.text(pos2(r.left() + 74., r.center().y), Align2::LEFT_CENTER, name, font, ink);
            if count > 0 {
                let at = r.right_center() - vec2(16., 0.);
                p.text(at, Align2::RIGHT_CENTER, count, fonts::semibold(12.), palette::FAINT);
            }
            hit.on_hover_cursor(CursorIcon::PointingHand).clicked()
        };
        let (head, _) = ui.allocate_exact_size(vec2(r.width(), 86.), Sense::hover());
        design::mark(ui.painter(), head.min + vec2(38., 42.), 44.);
        ui.painter().text(
            head.min + vec2(74., 42.),
            Align2::LEFT_CENTER,
            "Couchmates",
            fonts::heading(21.),
            Color32::WHITE,
        );
        ScrollArea::vertical().max_height(r.height() - 86. - 62.).auto_shrink(false).show(ui, |ui| {
            let unseen = self.requests.unseen();
            for (icon, name, page, badge, count) in [
                (icons::HOME, "Home", Page::Home, false, 0),
                (icons::SEARCH, "Search", Page::Search, false, 0),
                (icons::BOOKMARK_BORDER, "My list", Page::MyList, false, self.saved.len()),
                (icons::INBOX, "Requests", Page::Requests, unseen, 0),
            ] {
                if line(ui, icon, name, self.page == page, badge, count) {
                    go = Some(Go::Page(page));
                }
            }
            if line(ui, icons::GROUPS, "Watch together", false, self.room.code().is_some(), 0) {
                go = Some(Go::Party);
            }
            let groups = self.groups();
            if groups.is_empty() {
                return;
            }
            ui.add_space(20.);
            let label = |ui: &mut Ui, text: &str, size: f32| {
                let (r, _) = ui.allocate_exact_size(vec2(200., 32.), Sense::hover());
                let at = r.left_center() + vec2(74., 0.);
                ui.painter().text(at, Align2::LEFT_CENTER, text, fonts::semibold(size), palette::FAINT);
            };
            label(ui, "Catalogue", 14.);
            for group in &groups {
                if groups.len() > 1 {
                    label(ui, group, 12.);
                }
                for row in self.rows.iter().filter(|r| r.group == *group) {
                    let page = Page::Library(row.title.clone());
                    let on = self.page == page;
                    let (r, hit) = ui.allocate_exact_size(vec2(r.width(), 36.), Sense::click());
                    let name = if groups.len() > 1 { &row.name } else { &row.title };
                    hit.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
                    let p = ui.painter();
                    if on {
                        let mark = Rect::from_center_size(r.left_center() + vec2(62., 0.), vec2(3., 18.));
                        p.rect_filled(mark, 2, palette::accent());
                    }
                    let ink = if on || hit.hovered() || hit.has_focus() { Color32::WHITE } else { palette::MUTED };
                    let font = if on { fonts::semibold(14.) } else { fonts::body(14.) };
                    let words = cards::lines(p, name, font, ink, r.width() - 110., 1, 0.);
                    p.galley(pos2(r.left() + 74., r.center().y - words.size().y / 2.), words, ink);
                    let (icon, ink, words) = origin(row);
                    icons::paint(p, r.right_center() - vec2(22., 0.), 16., icon, ink);
                    let hit = hit.on_hover_text(words);
                    if hit.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        go = Some(Go::Page(page));
                    }
                }
            }
        });
        let foot = Rect::from_min_max(pos2(r.left() + 15., r.bottom() - 56.), pos2(r.right() - 10., r.bottom() - 10.));
        ui.scope_builder(UiBuilder::new().max_rect(foot), |ui| {
            ui.horizontal(|ui| {
                go = self.account(ui, true).or(go.take());
                go = self.refresh_button(ui).or(go.take());
            });
        });
        go
    }
}
