//! The Chat tab: the list of chats, or one conversation with its composer.
//! Follows app/ui/lib/chat/chat_view.dart.
use super::{
    Friends,
    chat::Chat,
    emoji, now,
    panel::{badge, chat_icon, count, hairline, hover, icon_button, spin},
    people::*,
};
use crate::{icons, palette};
use chrono::{DateTime, Local, TimeZone};
use couchmates_core::{api::*, rules};
use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, Id, Key, KeyboardShortcut, Label, Modifiers, Popup, Rect, RectAlign, Role,
    ScrollArea, Sense, TextEdit, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};

const WHITE: Color32 = Color32::WHITE;
/// The widest a message gets, with its edges.
const BUBBLE: f32 = 250.;

/// A call the open conversation asks for.
pub enum Call {
    Send(ChatSend),
    Delete(ChatMessage),
    Mute { channel: String, body: ChatMute, note: String },
}

/// The open conversation's own state.
#[derive(Default)]
pub struct Talk {
    channel: String,
    draft: String,
    picking: bool,
    tab: usize,
    sending: bool,
    error: Option<String>,
    /// What a moderation step did, shown where errors show.
    note: Option<String>,
    /// Put the text cursor in the message field.
    focus: bool,
    /// Go to the newest message.
    down: bool,
    /// Scroll here when next drawn.
    goto: Option<f32>,
    /// The oldest message and the height of them all when last drawn.
    top: Option<i64>,
    height: f32,
    pub calls: Vec<Call>,
}

impl Talk {
    fn open(&mut self, channel: &str) {
        if self.channel != channel {
            *self = Self {
                channel: channel.into(),
                focus: true,
                down: true,
                calls: std::mem::take(&mut self.calls),
                ..Default::default()
            };
        }
    }
    pub fn failed(&mut self, channel: &str, problem: &str) {
        if self.channel == channel {
            self.error = Some(problem.into());
        }
    }
    pub fn noted(&mut self, channel: &str, note: String) {
        if self.channel == channel {
            self.note = Some(note);
        }
    }
    pub fn sent(&mut self, channel: &str, result: Result<(), String>) {
        if self.channel != channel {
            return;
        }
        self.sending = false;
        self.focus = true;
        match result {
            Ok(()) => {
                self.draft.clear();
                self.down = true;
            }
            Err(e) => self.error = Some(e),
        }
    }
}

/// A chat's name: Everyone, or the other person.
fn title(channel: Option<&ChatChannel>) -> &str {
    match channel {
        Some(c) if c.id != rules::PUBLIC_CHANNEL => c.person.as_ref().map_or("Private chat", |p| &p.name),
        _ => "Everyone",
    }
}

fn first_name(person: &Person) -> &str {
    person.name.split(' ').next().unwrap_or_default()
}

/// The time today, the weekday this week, and the date before that.
fn when<Z: TimeZone>(t: DateTime<Z>, now: DateTime<Z>) -> String
where
    Z::Offset: std::fmt::Display,
{
    if t.date_naive() == now.date_naive() {
        t.format("%-I:%M %p").to_string()
    } else if (now - t.clone()).num_days() < 7 {
        t.format("%a").to_string()
    } else {
        t.format("%b %-d").to_string()
    }
}

fn local(seconds: i64) -> DateTime<Local> {
    Local.timestamp_opt(seconds, 0).single().unwrap_or_default()
}

/// What the composer says instead while this user is muted.
fn muted_notice(until: i64) -> String {
    if until >= rules::CHAT_MUTED_FOREVER {
        return "A chat admin turned off sending messages for you. You can still read.".into();
    }
    let t = local(until);
    let format = if t.date_naive() == Local::now().date_naive() { "%-I:%M %p" } else { "%b %-d %-I:%M %p" };
    format!("A chat admin muted you. You can write again at {}.", t.format(format))
}

pub fn show(friends: &mut Friends, ui: &mut Ui, r: Rect, recent: &mut Vec<String>) {
    match friends.selected.clone() {
        Some(id) => conversation(friends, ui, r, &id, recent),
        None => {
            friends.talk.open("");
            channels(friends, ui);
        }
    }
}

fn channels(friends: &mut Friends, ui: &mut Ui) {
    let Friends { chat, photos, activity, selected, .. } = friends;
    let Some(chat) = chat else { return };
    let mut pick = None;
    ScrollArea::vertical().id_salt("chats").auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0., 0.);
        ui.add_space(6.);
        if !chat.connected {
            let text = "Reconnecting… new messages show up once the Hub is back.";
            let g = body_small().wrap(ui.painter(), text, palette::MUTED, ui.available_width() - 36.);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 8.), Sense::hover());
            ui.painter().galley(r.min + vec2(18., 2.), g, palette::MUTED);
        }
        for channel in &chat.channels {
            if tile(ui, photos, channel, chat.me()) {
                pick = Some(channel.id.clone());
            }
        }
        let others: Vec<_> = activity
            .iter()
            .flat_map(|a| &a.friends)
            .filter(|f| !chat.channels.iter().any(|c| c.person.as_ref().is_some_and(|p| p.id == f.person.id)))
            .cloned()
            .collect();
        if !others.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
            let at = pos2(r.left() + 18., r.top() + 22.);
            label_medium().left(ui.painter(), at, "Start a private chat", palette::accent(), r.width());
        }
        for f in others {
            let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::click());
            let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
            hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Message {}", f.person.name)));
            let p = ui.painter();
            if hit.hovered() || hit.has_focus() {
                p.rect_filled(r, 0, hover());
            }
            let y = r.center().y;
            photos.face(p, pos2(r.left() + 33., y), 34., &f.person, Some(f.online));
            let who = (f.person.name.as_str(), f.person.admin);
            name(p, pos2(r.left() + 62., y), who, &body_dense(), WHITE, r.width() - 62. - 50.);
            icons::paint(p, pos2(r.right() - 33., y), 18., icons::CHAT_BUBBLE_OUTLINE, palette::MUTED);
            if hit.clicked() {
                pick = Some(chat.direct(&f.person));
            }
        }
    });
    if pick.is_some() {
        *selected = pick;
    }
}

fn tile(ui: &mut Ui, photos: &mut Photos, c: &ChatChannel, me: &str) -> bool {
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 64.), Sense::click());
    let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
    let label = match c.unread {
        0 => title(Some(c)).to_owned(),
        n => format!("{}, {n} unread", title(Some(c))),
    };
    hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
    if !ui.is_rect_visible(r) {
        return hit.clicked();
    }
    let p = ui.painter();
    if hit.hovered() || hit.has_focus() {
        p.rect_filled(r, 0, hover());
    }
    let y = r.center().y;
    match &c.person {
        Some(person) => photos.face(p, pos2(r.left() + 35., y), 38., person, None),
        None if c.id == rules::PUBLIC_CHANNEL => chat_icon(p, pos2(r.left() + 35., y)),
        None => {
            let unknown = Person { id: c.id.clone(), name: "?".into(), photo: None, admin: false };
            photos.face(p, pos2(r.left() + 35., y), 38., &unknown, None);
        }
    }
    let unread = c.unread > 0;
    let end = r.right() - 24.;
    let mut side = 0f32;
    if let Some(last) = &c.last {
        let at = pos2(end, y - if unread { 11. } else { 0. });
        side = label_small().right(p, at, &when(local(last.sent_at), Local::now()), palette::MUTED);
    }
    if unread {
        let n = count(c.unread);
        let width = (label_small().line(p, &n, WHITE, f32::INFINITY).size().x + 8.).max(16.);
        let at = pos2(end - width, y + if c.last.is_some() { 10. } else { 0. });
        badge(p, at, &n, palette::accent(), palette::on_accent());
        side = side.max(width);
    }
    let left = r.left() + 66.;
    let width = end - side - 16. - left;
    let admin = c.person.as_ref().is_some_and(|p| p.admin);
    name(p, pos2(left, y - 7.), (title(Some(c)), admin), &title_medium(), WHITE, width);
    let preview = match &c.last {
        Some(m) => format!("{}: {}", if m.from.id == me { "You" } else { first_name(&m.from) }, m.text),
        None if c.id == rules::PUBLIC_CHANNEL => "Say hi to everyone".into(),
        None => "No messages yet".into(),
    };
    let (style, ink) = if unread { (body_small_strong(), WHITE) } else { (body_small(), palette::MUTED) };
    style.left(p, pos2(left, y + 14.), &preview, ink, width);
    hit.clicked()
}

fn conversation(friends: &mut Friends, ui: &mut Ui, r: Rect, id: &str, recent: &mut Vec<String>) {
    let Friends { chat, photos, talk, selected, .. } = friends;
    let Some(chat) = chat else { return };
    talk.open(id);
    let channel = chat.channel(id).cloned();
    let public = id == rules::PUBLIC_CHANNEL;

    // Who this is with.
    let y = r.top() + 24.;
    let back = icon_button(ui, pos2(r.left() + 24., y), 40., (icons::ARROW_BACK, 20.), palette::MUTED, "All chats");
    if back.on_hover_text("All chats").clicked() {
        *selected = None;
    }
    let admin = channel.as_ref().and_then(|c| c.person.as_ref()).is_some_and(|p| p.admin);
    let who = (title(channel.as_ref()), admin);
    name(ui.painter(), pos2(r.left() + 44., y), who, &title_small(), WHITE, r.width() - 44. - 40.);
    if !chat.connected {
        let spot = Rect::from_center_size(pos2(r.right() - 20., y), vec2(24., 24.));
        icons::paint(ui.painter(), spot.center(), 16., icons::CLOUD_OFF, palette::MUTED);
        ui.interact(spot, ui.scope_id().with("offline"), Sense::hover()).on_hover_text("Reconnecting to the Hub");
    }
    hairline(ui.painter(), r, r.top() + 48.5);

    // The composer, from the bottom up.
    let mut foot = r.bottom();
    let muted = chat.muted(now());
    if talk.picking && muted.is_none() {
        foot -= emoji::HEIGHT;
        let area = Rect::from_min_max(pos2(r.left(), foot), r.right_bottom());
        let picked = ui
            .scope_builder(UiBuilder::new().max_rect(area).id_salt("emoji"), |ui| {
                emoji::show(ui, &mut talk.tab, recent)
            })
            .inner;
        if let Some(picked) = picked {
            insert(ui, talk, &picked);
            emoji::remember(recent, &picked);
        }
    }
    foot = match muted {
        Some(until) => {
            let g = body_small().wrap(ui.painter(), &muted_notice(until), palette::MUTED, r.width() - 56.);
            let height = g.size().y.max(18.) + 24.;
            let y = foot - height / 2.;
            icons::paint(ui.painter(), pos2(r.left() + 23., y), 18., icons::VOLUME_OFF, palette::MUTED);
            ui.painter().galley(pos2(r.left() + 42., y - g.size().y / 2.), g, palette::MUTED);
            foot - height
        }
        None => composer(ui, talk, Rect::from_min_max(r.min, pos2(r.right(), foot))),
    };
    hairline(ui.painter(), r, foot - 0.5);
    foot -= 1.;
    if let Some((text, ink)) = match (&talk.error, &talk.note) {
        (Some(e), _) => Some((e, palette::ERROR)),
        (_, Some(n)) => Some((n, palette::MUTED)),
        _ => None,
    } {
        let g = body_small().wrap(ui.painter(), text, ink, r.width() - 28.);
        foot -= g.size().y + 4.;
        ui.painter().galley(pos2(r.left() + 14., foot), g, ink);
    }

    let area = Rect::from_min_max(pos2(r.left(), r.top() + 49.), pos2(r.right(), foot));
    let Some((messages, more, waiting)) =
        chat.thread(id).map(|t| (t.messages.clone(), t.more, t.loading || !t.started)).filter(|_| area.is_positive())
    else {
        return;
    };
    if messages.is_empty() {
        if waiting && talk.error.is_none() {
            spin(ui, area.center(), 22., palette::accent());
        } else if !waiting {
            let text = if public { "No messages yet. Say hi 👋" } else { "Start your private chat 👋" };
            let g = body_small().line(ui.painter(), text, palette::MUTED, area.width());
            ui.painter().galley(area.center() - g.size() / 2., g, palette::MUTED);
        }
        return;
    }
    let mut list = ui.new_child(UiBuilder::new().max_rect(area).id_salt("messages"));
    list.set_clip_rect(area);
    let mut call = None;
    if std::mem::take(&mut talk.down) {
        talk.goto = Some((talk.height - area.height()).max(0.));
    }
    let mut scroll = ScrollArea::vertical().id_salt(id).auto_shrink(false).stick_to_bottom(true);
    if let Some(offset) = talk.goto.take() {
        scroll = scroll.vertical_scroll_offset(offset);
    }
    let out = scroll.show(&mut list, |ui| {
        ui.spacing_mut().item_spacing = vec2(0., 0.);
        // A short conversation sits at the bottom.
        ui.add_space((area.height() - talk.height).max(0.));
        let start = ui.cursor().top();
        ui.add_space(8.);
        if more {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
            spin(ui, r.center(), 16., palette::accent());
        }
        for (i, m) in messages.iter().enumerate() {
            let before = i.checked_sub(1).map(|i| &messages[i]);
            let after = messages.get(i + 1);
            let run = Run {
                mine: m.from.id == chat.me(),
                name: public && before.is_none_or(|b| b.from.id != m.from.id),
                last: after.is_none_or(|a| a.from.id != m.from.id || a.sent_at - m.sent_at > 300),
            };
            if let Some(c) = ui.push_id(m.id, |ui| message(ui, photos, chat, m, run)).inner {
                call = Some(c);
            }
        }
        ui.add_space(8.);
        ui.cursor().top() - start
    });
    if let Some(call) = call {
        talk.error = None;
        talk.note = None;
        talk.calls.push(call);
    }
    // Older messages above mustn't move what is being read.
    let grown = out.inner - talk.height;
    let oldest = messages.first().map(|m| m.id);
    if grown.abs() > 0.5 {
        if talk.top.is_some_and(|top| oldest.is_some_and(|o| o < top)) && talk.height > area.height() {
            talk.goto = Some(out.state.clamped_offset().y + grown);
        }
        talk.height = out.inner;
        ui.ctx().request_discard("messages changed height");
    } else if out.state.clamped_offset().y < 200. && more && !waiting {
        chat.older(id);
        ui.ctx().request_repaint();
    }
    talk.top = oldest;
}

/// Put an emoji where the text cursor is.
fn insert(ui: &Ui, talk: &mut Talk, emoji: &str) {
    if talk.draft.chars().count() + emoji.chars().count() > rules::MAX_CHAT_CHARS {
        return;
    }
    let id = field_id();
    let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let end = talk.draft.chars().count();
    let range = state.cursor.char_range().map_or(end..end, |r| {
        let (a, b) = (r.primary.index.0, r.secondary.index.0);
        a.min(b).min(end)..a.max(b).min(end)
    });
    let byte = |n: usize| talk.draft.char_indices().nth(n).map_or(talk.draft.len(), |(i, _)| i);
    let bytes = byte(range.start)..byte(range.end);
    talk.draft.replace_range(bytes, emoji);
    let at = egui::text::CCursor::new(range.start + emoji.chars().count());
    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(at)));
    state.store(ui.ctx(), id);
    talk.focus = true;
}

fn field_id() -> Id {
    Id::unique("chat message field")
}

/// The emoji button, the message field and Send. Gives its top edge.
fn composer(ui: &mut Ui, talk: &mut Talk, r: Rect) -> f32 {
    let style = body_large();
    let left = r.left() + 50.;
    let width = r.right() - 44. - 6. - left;
    let mut layouter =
        |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| style.wrap(ui.painter(), text.as_str(), WHITE, wrap);
    let lines = layouter(ui, &talk.draft, width).size().y.clamp(24., 4. * 24.);
    let top = r.bottom() - lines - 24.;
    let y = r.bottom() - 24.;

    let (icon, ink, tip) = if talk.picking {
        (icons::EMOJI_EMOTIONS, palette::accent(), "Hide emoji")
    } else {
        (icons::TAG_FACES, palette::MUTED, "Emoji")
    };
    if icon_button(ui, pos2(r.left() + 24., y), 40., (icon, 22.), ink, "Emoji").on_hover_text(tip).clicked() {
        talk.picking = !talk.picking;
        talk.focus = true;
    }

    let id = field_id();
    // Shift+Enter is a new line; `consume_key` alone would take it too.
    let enter = ui.memory(|m| m.has_focus(id))
        && ui.input_mut(|i| !i.modifiers.shift && i.consume_key(Modifiers::NONE, Key::Enter));
    let area = Rect::from_min_max(pos2(left, top + 12.), pos2(left + width, r.bottom() - 12.));
    let hint = style.format(palette::MUTED);
    ui.scope_builder(UiBuilder::new().max_rect(area).id_salt("field"), |ui| {
        ui.visuals_mut().text_cursor.stroke = (2., palette::accent()).into();
        ScrollArea::vertical().max_height(lines).auto_shrink(false).show(ui, |ui| {
            let edit = TextEdit::multiline(&mut talk.draft)
                .id(id)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .desired_rows(1)
                .desired_width(width)
                .char_limit(rules::MAX_CHAT_CHARS)
                .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
                .hint_text(egui::text::LayoutJob::single_section("Message".into(), hint))
                .layouter(&mut layouter);
            let field = ui.add(edit);
            if std::mem::take(&mut talk.focus) {
                field.request_focus();
            }
        });
    });

    let text = rules::chat_text(&talk.draft).filter(|_| !talk.sending);
    let spot = pos2(r.right() - 25., y);
    let mut send = enter;
    if talk.sending {
        spin(ui, spot, 18., palette::accent());
    } else {
        let ink = if text.is_some() { palette::accent() } else { palette::faded(WHITE, 0.76) }; // disabled halves it
        let hit =
            ui.add_enabled_ui(text.is_some(), |ui| icon_button(ui, spot, 40., (icons::SEND, 20.), ink, "Send")).inner;
        send |= hit.on_hover_text("Send").clicked();
    }
    if send && let Some(text) = text {
        talk.sending = true;
        talk.error = None;
        talk.calls.push(Call::Send(ChatSend { channel: talk.channel.clone(), text }));
    }
    top
}

/// Where a message stands among its neighbours.
#[derive(Clone, Copy)]
struct Run {
    mine: bool,
    /// The sender's name goes above it.
    name: bool,
    /// The avatar and the time go on the last of a run from one person.
    last: bool,
}

fn message(ui: &mut Ui, photos: &mut Photos, chat: &Chat, m: &ChatMessage, run: Run) -> Option<Call> {
    let Run { mine, last, .. } = run;
    let named = run.name && !mine;
    let big = emoji::only(&m.text);
    let ink = if mine && !big { palette::on_accent() } else { WHITE };
    let pad = if big { vec2(2., 0.) } else { vec2(11., 7.) };
    let style = if big { emoji_large() } else { body_medium() };
    let text = style.wrap(ui.painter(), &m.text, ink, BUBBLE - 2. * pad.x);
    // A wrapped message fills the width, as in Flutter.
    let wide = if text.rows.len() > 1 { text.size().x.max(BUBBLE - 2. * pad.x) } else { text.size().x };
    let bubble = vec2(wide, text.size().y) + 2. * pad;
    let time = last.then(|| when(local(m.sent_at), Local::now()));
    let label = if named { 18. } else { 0. };
    let stamp = if last { 16.5 } else { 0. };
    let above = if run.name { 8. } else { 1. };
    let below = if last { 6. } else { 1. };
    let column = label + bubble.y + stamp;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), above + column + below), Sense::hover());
    if !ui.is_rect_visible(row) {
        return None;
    }
    let top = row.top() + above;
    let middle = top + column / 2.;
    let x = if mine { row.right() - 10. - bubble.x } else { row.left() + 44. };
    let r = Rect::from_min_size(pos2(x, top + label), bubble);
    let p = ui.painter();
    let mut wide = r;
    if !mine && last {
        photos.face(p, pos2(row.left() + 27., middle), 28., &m.from, None);
    }
    if named {
        let who = (m.from.name.as_str(), m.from.admin);
        let used = name(p, pos2(x + 4., top + 8.), who, &label_small(), palette::accent(), BUBBLE);
        wide.max.x = wide.max.x.max(x + 8. + used);
    }
    if !big {
        let corners = CornerRadius {
            nw: 14,
            ne: 14,
            sw: if !mine && last { 4 } else { 14 },
            se: if mine && last { 4 } else { 14 },
        };
        p.rect_filled(r, corners, if mine { palette::accent() } else { palette::RAISED });
    }
    if let Some(time) = time {
        let at = r.bottom() + 2. + 7.25;
        if mine {
            label_tiny().right(p, pos2(r.right() - 4., at), &time, palette::MUTED);
        } else {
            label_tiny().left(p, pos2(x + 4., at), &time, palette::MUTED, 100.);
        }
    }
    ui.scope_builder(UiBuilder::new().max_rect(r.shrink2(pad)), |ui| ui.add(Label::new(text).selectable(true)));

    let first = first_name(&m.from);
    let mut actions = Vec::new();
    if chat.can_delete(m) {
        actions.push((icons::DELETE_OUTLINE, "Delete message".to_owned(), Call::Delete(m.clone())));
    }
    if chat.can_mute(&m.from) {
        for (icon, label, minutes, note) in [
            (icons::VOLUME_OFF, format!("Mute {first} for 1 hour"), Some(60), format!("{first} is muted for an hour.")),
            (icons::VOLUME_OFF, format!("Mute {first} for 1 day"), Some(1440), format!("{first} is muted for a day.")),
            (
                icons::BLOCK,
                format!("Ban {first} from chat"),
                None,
                format!("{first} can't send messages until you lift it."),
            ),
            (icons::VOLUME_UP, format!("Lift {first}'s mute"), Some(0), format!("{first} can write again.")),
        ] {
            let body = ChatMute { user: m.from.id.clone(), minutes };
            actions.push((icon, label, Call::Mute { channel: m.channel.clone(), body, note }));
        }
    }
    if actions.is_empty() {
        return None;
    }
    let spot = pos2(if mine { wide.left() - 16. } else { wide.right() + 16. }, middle);
    let more = ui.interact(Rect::from_center_size(spot, vec2(32., 32.)), ui.scope_id().with("more"), Sense::click());
    more.widget_info(|| WidgetInfo::labeled(Role::Button, true, "More"));
    let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&more));
    let over = ui.rect_contains_pointer(row) || more.has_focus() || open;
    let shown = ui.ctx().animate_bool_with_time(more.id, over, 0.12);
    if more.hovered() || more.has_focus() {
        ui.painter().circle_filled(spot, 16., hover());
    }
    icons::paint(ui.painter(), spot, 18., icons::MORE_HORIZ, palette::faded(palette::MUTED, shown));
    let more = more.on_hover_cursor(CursorIcon::PointingHand);
    let align = if mine { RectAlign::BOTTOM_END } else { RectAlign::BOTTOM_START };
    let mut chosen = None;
    Popup::menu(&more).align(align).show(|ui| {
        ui.spacing_mut().item_spacing = vec2(0., 0.);
        let style = title_small();
        let width = actions
            .iter()
            .map(|(_, label, _)| style.line(ui.painter(), label, WHITE, f32::INFINITY).size().x)
            .fold(0., f32::max)
            + 54.;
        for (icon, label, call) in actions {
            let (r, hit) = ui.allocate_exact_size(vec2(width, 40.), Sense::click());
            let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
            hit.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
            let p = ui.painter();
            if hit.hovered() || hit.has_focus() {
                p.rect_filled(r, 6, hover());
            }
            icons::paint(p, pos2(r.left() + 21., r.center().y), 18., icon, palette::MUTED);
            style.left(p, pos2(r.left() + 42., r.center().y), &label, WHITE, width);
            if hit.clicked() {
                chosen = Some(call);
                ui.close();
            }
        }
    });
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_shorten_with_age() {
        let at = |text: &str| DateTime::parse_from_rfc3339(text).unwrap();
        let now = at("2026-12-24T15:05:00+05:30");
        assert_eq!(when(at("2026-12-24T09:02:00+05:30"), now), "9:02 AM");
        assert_eq!(when(at("2026-12-23T23:59:00+05:30"), now), "Wed");
        assert_eq!(when(at("2026-12-01T10:00:00+05:30"), now), "Dec 1");
    }

    #[test]
    fn a_reply_only_clears_the_conversation_it_belongs_to() {
        let mut talk = Talk::default();
        talk.open("public");
        talk.draft = "hello".into();
        talk.sent("dm:1:2", Ok(()));
        assert_eq!(talk.draft, "hello");
        talk.sent("public", Err("Muted.".into()));
        assert_eq!((talk.draft.as_str(), talk.error.as_deref()), ("hello", Some("Muted.")));
        talk.sent("public", Ok(()));
        assert!(talk.draft.is_empty());
        talk.draft = "for Bob".into();
        talk.open("dm:1:2");
        assert!(talk.draft.is_empty());
    }

    #[test]
    fn mutes_say_when_they_end() {
        assert!(muted_notice(rules::CHAT_MUTED_FOREVER).contains("You can still read"));
        assert!(muted_notice(now() + 60).contains("You can write again at "));
    }
}
