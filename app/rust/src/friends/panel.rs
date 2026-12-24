//! The bubble, its panel, and the list of who is watching what. Sizes follow
//! app/ui/lib/watch_together/friends_bubble.dart on Windows.
use super::{Friends, Join, now, people::*, poster_key, talk};
use crate::{art::Art, fonts, icons, palette, preferences::Preferences, room::Room};
use couchmates_core::api::*;
use eframe::egui::{
    self, Area, Color32, Context, CornerRadius, CursorIcon, Id, LayerId, Order, Painter, Pos2, Rect, Response, Role,
    ScrollArea, Sense, Shadow, StrokeKind, Ui, UiBuilder, WidgetInfo, emath::TSTransform, pos2, vec2,
};

/// The colours of the Flutter theme that only the bubble uses.
const PRIMARY_CONTAINER: Color32 = Color32::from_rgb(0x33, 0x44, 0x78);
const ON_PRIMARY_CONTAINER: Color32 = Color32::from_rgb(0xDB, 0xE1, 0xFF);
const SECONDARY_CONTAINER: Color32 = Color32::from_rgb(0x41, 0x46, 0x59);
const ON_SECONDARY_CONTAINER: Color32 = Color32::from_rgb(0xDD, 0xE1, 0xF9);
const TERTIARY: Color32 = Color32::from_rgb(0xE2, 0xBB, 0xDB);
const ON_TERTIARY: Color32 = Color32::from_rgb(0x42, 0x27, 0x40);
const ON_ERROR: Color32 = Color32::from_rgb(0x69, 0x00, 0x05);
const WHITE: Color32 = Color32::WHITE;

const SIZE: f32 = 56.;
const EDGE: f32 = 20.;

/// A light over what the pointer is on.
pub fn hover() -> Color32 {
    palette::faded(WHITE, 0.08)
}

pub fn hairline(p: &Painter, r: Rect, y: f32) {
    p.hline(r.x_range(), y, (1., palette::faded(palette::OUTLINE, 0.5)));
}

pub fn count(n: u32) -> String {
    if n > 99 { "99+".into() } else { n.to_string() }
}

/// A small filled count. Gives its width.
pub fn badge(p: &Painter, left: Pos2, text: &str, fill: Color32, ink: Color32) -> f32 {
    let g = label_small().line(p, text, ink, f32::INFINITY);
    let width = (g.size().x + 8.).max(16.);
    let r = Rect::from_min_size(left - vec2(0., 8.), vec2(width, 16.));
    p.rect_filled(r, 8, fill);
    p.galley(r.center() - g.size() / 2. + vec2(0.25, 0.), g, ink);
    width
}

pub fn chat_icon(p: &Painter, center: Pos2) {
    p.circle_filled(center, 19., PRIMARY_CONTAINER);
    icons::paint(p, center, 20., icons::FORUM, ON_PRIMARY_CONTAINER);
}

/// A round icon button at a place, `size` across.
pub fn icon_button(ui: &mut Ui, center: Pos2, size: f32, icon: (char, f32), ink: Color32, label: &str) -> Response {
    let r = Rect::from_center_size(center, vec2(size, size));
    let hit = ui.interact(r, ui.scope_id().with(label), Sense::click());
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    if hit.hovered() || hit.has_focus() {
        ui.painter().circle_filled(center, size / 2., hover());
    }
    icons::paint(ui.painter(), center, icon.1, icon.0, ink);
    hit.on_hover_cursor(CursorIcon::PointingHand)
}

/// A filled button with an icon, as small as the ones under a friend's name.
/// Gives its rectangle.
fn small_button(ui: &mut Ui, at: Pos2, icon: Option<char>, label: &str, look: Look) -> bool {
    let (fill, ink, edge, enabled) = match look {
        Look::Tonal => (SECONDARY_CONTAINER, ON_SECONDARY_CONTAINER, Color32::TRANSPARENT, true),
        Look::Outlined => (Color32::TRANSPARENT, palette::accent(), palette::EDGE, true),
        Look::Off => (palette::faded(WHITE, 0.12), palette::faded(WHITE, 0.38), Color32::TRANSPARENT, false),
    };
    let g = label_medium().line(ui.painter(), label, ink, f32::INFINITY);
    let r = Rect::from_min_size(at, vec2(12. + 14. + 8. + g.size().x + 12., 28.));
    let hit = ui.interact(r, ui.scope_id().with("join"), if enabled { Sense::click() } else { Sense::hover() });
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let p = ui.painter();
    p.rect(r, palette::RADIUS, fill, (1., edge), StrokeKind::Inside);
    if enabled && (hit.hovered() || hit.has_focus()) {
        p.rect_filled(r, palette::RADIUS, hover());
    }
    let spot = pos2(r.left() + 19., r.center().y);
    match icon {
        Some(icon) => icons::paint(p, spot, 14., icon, ink),
        None => spin(ui, spot, 12., ink),
    }
    ui.painter().galley(pos2(r.left() + 34., r.center().y - g.size().y / 2.), g, ink);
    enabled && hit.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

enum Look {
    Tonal,
    Outlined,
    Off,
}

pub fn spin(ui: &Ui, center: Pos2, size: f32, ink: Color32) {
    egui::Spinner::new().size(size).color(ink).paint_at(ui, Rect::from_center_size(center, vec2(size, size)));
}

fn text_button(ui: &mut Ui, right: Pos2, label: &str, icon: Option<Option<char>>, enabled: bool) -> (f32, bool) {
    let filled = icon.is_some();
    let ink = match (enabled, filled) {
        (false, _) => palette::faded(WHITE, 0.38),
        (_, true) => palette::on_accent(),
        (_, false) => palette::accent(),
    };
    let style = Type::button();
    let g = style.line(ui.painter(), label, ink, f32::INFINITY);
    let width = if filled { 16. + 18. + 8. + g.size().x + 24. } else { g.size().x + 24. };
    let r = Rect::from_min_size(right - vec2(width, 16.), vec2(width, 32.));
    let hit = ui.interact(r, ui.scope_id().with(label), if enabled { Sense::click() } else { Sense::hover() });
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let p = ui.painter();
    if filled {
        p.rect_filled(r, palette::RADIUS, if enabled { palette::accent() } else { palette::faded(WHITE, 0.12) });
    }
    if enabled && (hit.hovered() || hit.has_focus()) {
        p.rect_filled(r, palette::RADIUS, hover());
    }
    let mut x = r.left() + if filled { 16. } else { 12. };
    if let Some(icon) = icon {
        let spot = pos2(x + 9., r.center().y);
        match icon {
            Some(icon) => icons::paint(p, spot, 18., icon, ink),
            None => spin(ui, spot, 14., ink),
        }
        x += 26.;
    }
    ui.painter().galley(pos2(x, r.center().y - g.size().y / 2.), g, ink);
    (width, enabled && hit.on_hover_cursor(CursorIcon::PointingHand).clicked())
}

/// "22 h ago", or "for 22 h" without `ago`.
fn since(then: i64, ago: bool) -> String {
    let minutes = (now() - then).max(0) / 60;
    let span = match minutes {
        0 => return if ago { "just now" } else { "just started" }.into(),
        1..60 => format!("{minutes} min"),
        60..1440 => format!("{} h", minutes / 60),
        _ => format!("{} d", minutes / 1440),
    };
    if ago { format!("{span} ago") } else { format!("for {span}") }
}

/// What a click in the Watching list asks for.
enum Act {
    Ask(Person),
    Cancel(JoinRequest),
    Accept(JoinRequest),
    Decline(JoinRequest),
    Message(Person),
}

impl Friends {
    /// Draw the bubble, and its panel while open. `player` is whether the open
    /// player's controls are showing, or None without a player. True when a
    /// choice in it changed the preferences.
    pub fn show(
        &mut self,
        ctx: &Context,
        art: &mut Art,
        prefs: &mut Preferences,
        room: &Room,
        player: Option<bool>,
    ) -> bool {
        if !prefs.show_bubble || self.chat.is_none() {
            self.open = false;
            return false;
        }
        let before = (prefs.share_activity, prefs.recent_emoji.clone());
        let screen = ctx.content_rect();
        let lift =
            ctx.animate_value_with_time(Id::unique("bubble lift"), if player.is_some() { 112. } else { EDGE }, 0.2);
        let shown = ctx.animate_bool_with_time(Id::unique("bubble panel"), self.open, 0.18);
        if self.open {
            // A click anywhere else closes the panel and does nothing more.
            let away = Area::new(Id::unique("bubble away"))
                .order(Order::Middle)
                .fixed_pos(screen.min)
                .constrain(false)
                .show(ctx, |ui| ui.allocate_rect(screen, Sense::click()).clicked());
            if away.inner {
                self.open = false;
            }
        }
        if shown > 0. {
            let width = (screen.width() - 32.).clamp(0., 360.);
            let most = (screen.height() - lift - 96.).clamp(0., 520.);
            let height = if self.chatting { most } else { (self.list_height + 77. + 53.).min(most) };
            let corner = pos2(screen.right() - EDGE, screen.bottom() - lift - SIZE - 12.);
            let r = Rect::from_min_max(corner - vec2(width, height), corner);
            let ease = 1. - (1. - shown).powi(3);
            let id = Id::unique("bubble box");
            let scale = 0.92 + 0.08 * ease;
            let grow = TSTransform::from_translation(corner.to_vec2())
                * TSTransform::from_scaling(scale)
                * TSTransform::from_translation(-corner.to_vec2());
            ctx.set_transform_layer(LayerId::new(Order::Foreground, id), grow);
            Area::new(id).order(Order::Foreground).fixed_pos(r.min).constrain(false).interactable(self.open).show(
                ctx,
                |ui| {
                    ui.multiply_opacity(ease);
                    ui.allocate_rect(r, Sense::click_and_drag());
                    self.panel(ui, r, art, prefs, room);
                },
            );
        }
        self.bubble(ctx, pos2(screen.right() - EDGE - SIZE / 2., screen.bottom() - lift - SIZE / 2.), prefs, player);
        before != (prefs.share_activity, prefs.recent_emoji.clone())
    }

    fn bubble(&mut self, ctx: &Context, center: Pos2, prefs: &Preferences, player: Option<bool>) {
        let asking = self.incoming().count() as u32;
        // Over a movie: only with the player's controls, unless someone is
        // asking to join or the panel is open.
        let hidden = asking == 0 && !self.open && player.is_some_and(|controls| !controls || !prefs.bubble_in_player);
        let id = Id::unique("bubble");
        let hot = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        let quiet = player.is_some() && !self.open && !hot && asking == 0;
        let strength = if hidden {
            0.
        } else if quiet {
            0.7
        } else {
            1.
        };
        let strength = ctx.animate_value_with_time(id.with("strength"), strength, 0.2);
        if hidden && strength <= 0. {
            return;
        }
        let unread = self.chat.as_ref().map_or(0, |c| c.unread());
        let watching = self.activity.iter().flat_map(|a| &a.friends).filter(|f| f.watching.is_some()).count() as u32;
        let label = match (asking, unread, watching) {
            (1.., ..) => format!("{asking} asking to join"),
            (_, 1.., _) => format!("{unread} unread messages"),
            (_, _, 1..) => format!("{watching} watching now"),
            _ => "Who's watching".into(),
        };
        let r = Rect::from_center_size(center, vec2(SIZE, SIZE));
        let area = Area::new(id.with("area"))
            .order(Order::Foreground)
            .fixed_pos(r.min)
            .constrain(false)
            .interactable(!hidden)
            .show(ctx, |ui| {
                ui.multiply_opacity(strength);
                let hit = ui.allocate_rect(r, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
                let p = ui.painter().clone().with_clip_rect(Rect::EVERYTHING);
                let shadow = Shadow { offset: [0, 4], blur: 10, spread: 0, color: Color32::from_black_alpha(110) };
                p.add(shadow.as_shape(r, SIZE as u8 / 2));
                let turn = ctx.animate_bool_with_time(id.with("icon"), self.open, 0.15);
                p.circle_filled(center, SIZE / 2., PRIMARY_CONTAINER.lerp_to_gamma(palette::accent(), turn));
                if hit.hovered() || hit.has_focus() {
                    p.circle_filled(center, SIZE / 2., hover());
                }
                let tv = palette::faded(ON_PRIMARY_CONTAINER, 1. - turn);
                icons::paint(&p, center, 24., icons::LIVE_TV, tv);
                icons::paint(&p, center, 24., icons::CLOSE, palette::faded(palette::on_accent(), turn));
                let (n, fill, ink) = match (asking, unread, watching) {
                    (1.., ..) => (asking, palette::ERROR, ON_ERROR),
                    (_, 1.., _) => (unread, TERTIARY, ON_TERTIARY),
                    _ => (watching, GREEN, Color32::BLACK),
                };
                if !self.open && n > 0 {
                    badge(&p, r.right_top() + vec2(-14., 10.), &count(n), fill, ink);
                }
                hit
            });
        ctx.data_mut(|d| d.insert_temp(id, area.inner.contains_pointer()));
        if area.inner.clicked() {
            self.open = !self.open;
        }
    }

    fn panel(&mut self, ui: &mut Ui, r: Rect, art: &mut Art, prefs: &mut Preferences, room: &Room) {
        let p = ui.painter().clone().with_clip_rect(Rect::EVERYTHING);
        let shadow = Shadow { offset: [0, 8], blur: 26, spread: 0, color: Color32::from_black_alpha(150) };
        p.add(shadow.as_shape(r, 18));
        p.rect_filled(r, CornerRadius::same(18), palette::HIGH);
        ui.set_clip_rect(r);

        let middle = r.top() + 30.;
        let mut x = r.left() + 14.;
        x += self.tab(ui, pos2(x, middle), "Watching", false) + 6.;
        self.tab(ui, pos2(x, middle), "Chat", true);
        if icon_button(ui, pos2(r.right() - 28., middle), 40., (icons::CLOSE, 20.), palette::MUTED, "Close").clicked() {
            self.open = false;
        }
        if self.chatting {
            hairline(ui.painter(), r, r.top() + 58.5);
            let body = r.with_min_y(r.top() + 59.);
            let mut ui = ui.new_child(UiBuilder::new().max_rect(body).id_salt("chat"));
            ui.set_clip_rect(body);
            let which = Id::unique("bubble chat page");
            let same = ui.ctx().data(|d| d.get_temp::<Option<String>>(which)) == Some(self.selected.clone());
            if !same {
                ui.ctx().data_mut(|d| d.insert_temp(which, self.selected.clone()));
            }
            // The new page fades in, as Flutter's AnimatedSwitcher does.
            let fade = ui.ctx().animate_bool_with_time(which, same, if same { 0.16 } else { 0. });
            ui.multiply_opacity(fade);
            talk::show(self, &mut ui, body, &mut prefs.recent_emoji);
            return;
        }
        body_small().left(ui.painter(), pos2(r.left() + 18., r.top() + 60.), &self.summary(), palette::MUTED, 300.);
        hairline(ui.painter(), r, r.top() + 76.5);
        let foot = r.bottom() - 52.;
        let body = Rect::from_min_max(pos2(r.left(), r.top() + 77.), pos2(r.right(), foot - 1.));
        self.watching(ui, body, art, room);
        hairline(ui.painter(), r, foot - 0.5);
        share(ui, r.with_min_y(foot), &mut prefs.share_activity);
    }

    fn summary(&self) -> String {
        let Some(activity) = self.activity.as_ref().filter(|_| !self.offline) else {
            return if self.offline { "Can't reach the Hub right now" } else { "Looking around…" }.into();
        };
        let online = activity.friends.iter().filter(|f| f.online).count();
        match activity.friends.iter().filter(|f| f.watching.is_some()).count() {
            0 => format!("{online} online"),
            n => format!("{n} watching · {online} online"),
        }
    }

    /// A header tab, with the unread count on Chat. Gives its width.
    fn tab(&mut self, ui: &mut Ui, left: Pos2, label: &str, chat: bool) -> f32 {
        let on = self.chatting == chat;
        let ink = if on { ON_SECONDARY_CONTAINER } else { palette::MUTED };
        let g = title_small().line(ui.painter(), label, ink, f32::INFINITY);
        let unread = self.chat.as_ref().map_or(0, |c| c.unread());
        let number = (chat && unread > 0).then(|| count(unread));
        let side = number
            .as_ref()
            .map_or(0., |n| 6. + (label_small().line(ui.painter(), n, ink, f32::INFINITY).size().x + 8.).max(16.));
        let r = Rect::from_min_size(left - vec2(0., 16.), vec2(24. + g.size().x + side, 32.));
        let hit = ui.interact(r, ui.scope_id().with(label), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        hit.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, label));
        let p = ui.painter();
        if on {
            p.rect_filled(r, 16, SECONDARY_CONTAINER);
        }
        if hit.hovered() || hit.has_focus() {
            p.rect_filled(r, 16, hover());
        }
        let end = left.x + 12. + g.size().x;
        p.galley(pos2(left.x + 12., left.y - g.size().y / 2.), g, ink);
        if let Some(n) = number {
            badge(p, pos2(end + 6., left.y), &n, TERTIARY, ON_TERTIARY);
        }
        if hit.clicked() {
            self.chatting = chat;
        }
        r.width()
    }

    /// Requests to join, then everyone else on the Hub.
    fn watching(&mut self, ui: &mut Ui, body: Rect, art: &mut Art, room: &Room) {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(body).id_salt("watching"));
        ui.set_clip_rect(body);
        let Some(activity) = self.activity.clone() else {
            self.list_height = 0.;
            return;
        };
        let asking: Vec<_> = activity.requests.iter().filter(|r| super::waiting(r)).collect();
        if activity.friends.is_empty() && asking.is_empty() {
            self.list_height = 154.;
            let p = ui.painter();
            let x = body.center().x;
            icons::paint(p, pos2(x, body.top() + 50.), 36., icons::WEEKEND, palette::MUTED);
            for (style, text, y, ink) in [
                (title_small(), "Nobody else is here yet", 88., WHITE),
                (body_small(), "Friends show up once they open Couchmates.", 110., palette::MUTED),
            ] {
                let g = style.line(p, text, ink, body.width() - 48.);
                p.galley(pos2(x, body.top() + y) - g.size() / 2., g, ink);
            }
            return;
        }
        let mut act = None;
        let out = ScrollArea::vertical().id_salt("friends").auto_shrink(false).show(&mut ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0., 0.);
            ui.add_space(6.);
            for request in asking {
                ui.push_id(&request.id, |ui| self.ask_card(ui, request, &mut act));
            }
            for friend in &activity.friends {
                ui.push_id(&friend.person.id, |ui| self.friend(ui, friend, &activity, art, room, &mut act));
            }
            ui.add_space(6.);
        });
        if (self.list_height - out.content_size.y).abs() > 0.5 {
            self.list_height = out.content_size.y;
            ui.ctx().request_discard("friends list changed height");
        }
        match act {
            Some(Act::Accept(request)) => self.accept(request),
            Some(Act::Message(person)) => self.message(&person),
            Some(Act::Ask(person)) => self.joins.push((person.id.clone(), Join::Ask(person))),
            Some(Act::Cancel(r)) => self.joins.push((r.person.id, Join::Cancel(r.id))),
            Some(Act::Decline(r)) => self.joins.push((r.id.clone(), Join::Decline(r.id))),
            None => {}
        }
    }

    fn ask_card(&mut self, ui: &mut Ui, request: &JoinRequest, act: &mut Option<Act>) {
        let width = ui.available_width();
        let mut job = egui::text::LayoutJob::default();
        let strong = title_small().format(WHITE);
        let plain = body_medium().format(WHITE);
        job.append(&request.person.name, 0., strong.clone());
        job.append(" wants to join you for ", 0., plain);
        job.append(&request.title, 0., strong);
        job.wrap.max_width = width - 20. - 24. - 42.;
        let text = ui.painter().layout_job(job);
        let top = text.size().y.max(32.);
        let (space, _) = ui.allocate_exact_size(vec2(width, 4. + 12. + top + 8. + 32. + 8. + 6.), Sense::hover());
        let r = Rect::from_min_max(space.min + vec2(10., 4.), space.max - vec2(10., 6.));
        let p = ui.painter();
        let edge = palette::faded(palette::accent(), 0.5);
        p.rect(r, 14, palette::faded(PRIMARY_CONTAINER, 0.55), (1., edge), StrokeKind::Inside);
        let row = r.top() + 12. + top / 2.;
        self.photos.face(p, pos2(r.left() + 28., row), 32., &request.person, None);
        p.galley(pos2(r.left() + 54., row - text.size().y / 2.), text, WHITE);
        let busy = self.busy.contains(&request.id);
        let y = r.top() + 12. + top + 8. + 16.;
        let icon = if busy { None } else { Some(icons::CHECK) };
        let (used, yes) = text_button(ui, pos2(r.right() - 12., y), "Let in", Some(icon), !busy);
        let (_, no) = text_button(ui, pos2(r.right() - 18. - used, y), "Not now", None, !busy);
        if yes {
            *act = Some(Act::Accept(request.clone()));
        } else if no {
            *act = Some(Act::Decline(request.clone()));
        }
    }

    fn friend(
        &mut self,
        ui: &mut Ui,
        friend: &FriendActivity,
        activity: &Activity,
        art: &mut Art,
        room: &Room,
        act: &mut Option<Act>,
    ) {
        let person = &friend.person;
        let height = if friend.watching.is_some() { 98. } else { 50. };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        if !ui.is_rect_visible(r) {
            return;
        }
        self.photos.face(ui.painter(), pos2(r.left() + 33., r.center().y), 38., person, Some(friend.online));
        let left = r.left() + 64.;
        let poster = if friend.watching.is_some() { 44. } else { 0. };
        let width = r.right() - 14. - poster - 32. - left;
        let small = body_small();
        let p = ui.painter();
        let Some(w) = &friend.watching else {
            let top = r.center().y - 18.;
            name(p, pos2(left, top + 10.), (&person.name, person.admin), &title_small(), WHITE, width);
            let status =
                if friend.online { "Online".into() } else { format!("Seen {}", since(friend.last_seen, true)) };
            small.left(p, pos2(left, top + 28.), &status, palette::MUTED, width);
            if self.message_button(ui, pos2(r.right() - 30., r.center().y), person) {
                *act = Some(Act::Message(person.clone()));
            }
            return;
        };
        let top = r.top() + 6.;
        name(p, pos2(left, top + 10.), (&person.name, person.admin), &title_small(), WHITE, width);
        let (icon, ink) = if w.paused { (icons::PAUSE, palette::MUTED) } else { (icons::PLAY_ARROW, GREEN) };
        icons::paint(p, pos2(left + 7., top + 28.), 14., icon, ink);
        small.left(p, pos2(left + 17., top + 28.), &w.title, WHITE, width - 17.);
        let party = if w.in_party { Some("watch party") } else { None };
        let time = since(w.since, false);
        let more: Vec<_> = w.episode.as_deref().into_iter().chain(party).chain([time.as_str()]).collect();
        small.left(p, pos2(left, top + 44.), &more.join(" · "), palette::MUTED, width);

        let at = pos2(left, top + 58.);
        let request = activity.requests.iter().find(|q| !q.incoming && q.person.id == person.id);
        let status = request.map(|q| q.status.as_str());
        if room.has(&person.name) {
            small_button(ui, at, Some(icons::GROUPS), "In your party", Look::Off);
        } else if self.busy.contains(&person.id) || status == Some("accepted") {
            let label = if status == Some("accepted") { "Joining…" } else { "Asking…" };
            small_button(ui, at, None, label, Look::Off);
        } else if status == Some("pending") {
            if small_button(ui, at, Some(icons::HOURGLASS_TOP), "Asked · Cancel", Look::Outlined) {
                *act = request.cloned().map(Act::Cancel);
            }
        } else {
            let label = if status == Some("declined") { "Ask again" } else { "Ask to join" };
            if small_button(ui, at, Some(icons::LOGIN), label, Look::Tonal) {
                *act = Some(Act::Ask(person.clone()));
            }
        }
        if self.message_button(ui, pos2(r.right() - 74., r.center().y), person) {
            *act = Some(Act::Message(person.clone()));
        }
        let picture = Rect::from_center_size(pos2(r.right() - 34., r.center().y), vec2(40., 60.));
        match self.posters.get(&poster_key(w)).and_then(Option::as_ref) {
            Some(url) => art.paint_rounded(ui, picture, url, false, 6),
            None => {
                ui.painter().rect_filled(picture, 6, palette::RAISED);
            }
        }
    }

    fn message_button(&self, ui: &mut Ui, center: Pos2, person: &Person) -> bool {
        let label = format!("Message {}", person.name);
        icon_button(ui, center, 32., (icons::CHAT_BUBBLE_OUTLINE, 18.), palette::MUTED, &label)
            .on_hover_text(label)
            .clicked()
    }
}

/// Whether friends see what plays here. The whole row is the switch.
fn share(ui: &mut Ui, r: Rect, on: &mut bool) {
    let hit = ui.interact(r, ui.scope_id().with("share"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if hit.clicked() {
        *on = !*on;
    }
    let text = if *on { "Others can see what you watch" } else { "What you watch is hidden from friends" };
    hit.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, text));
    let p = ui.painter();
    if hit.hovered() || hit.has_focus() {
        p.rect_filled(r, CornerRadius { nw: 0, ne: 0, sw: 18, se: 18 }, hover());
    }
    let icon = if *on { icons::VISIBILITY } else { icons::VISIBILITY_OFF };
    icons::paint(p, pos2(r.left() + 27., r.center().y), 18., icon, WHITE);
    body_small().left(p, pos2(r.left() + 46., r.center().y), text, WHITE, r.width() - 46. - 70.);
    let track = Rect::from_center_size(pos2(r.right() - 40., r.center().y), vec2(41.6, 25.6));
    let t = ui.ctx().animate_bool_with_time(hit.id, *on, 0.2);
    p.rect_filled(track, 13, palette::RAISED.lerp_to_gamma(palette::accent(), t));
    p.rect_stroke(track, 13, (1.6, palette::faded(palette::EDGE, 1. - t)), StrokeKind::Inside);
    let x = egui::lerp(track.left() + 12.8..=track.right() - 12.8, t);
    let ink = palette::EDGE.lerp_to_gamma(palette::on_accent(), t);
    p.circle_filled(pos2(x, track.center().y), egui::lerp(6.4..=9.6, t), ink);
}

impl Type {
    fn button() -> Self {
        let mut t = title_small();
        t.0 = fonts::semibold(14.);
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_like_the_flutter_app() {
        let at = |s| now() - s;
        assert_eq!(since(at(5), true), "just now");
        assert_eq!(since(at(5), false), "just started");
        assert_eq!(since(at(26 * 60 + 5), false), "for 26 min");
        assert_eq!(since(at(22 * 3600 + 5), true), "22 h ago");
        assert_eq!(since(at(3 * 86400 + 5), true), "3 d ago");
        assert_eq!(count(100), "99+");
    }
}
