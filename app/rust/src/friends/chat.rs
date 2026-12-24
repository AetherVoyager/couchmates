//! The Hub's chat as this app knows it: channels, the messages loaded so far
//! and what has been read. Follows app/core/lib/src/social/chat.dart. No
//! drawing and no network here: `Friends` does the calls this asks for.
use couchmates_core::{api::*, rules};
use std::collections::{HashMap, HashSet};

/// One channel's messages loaded so far, oldest first.
#[derive(Default)]
pub struct Thread {
    pub messages: Vec<ChatMessage>,
    /// The latest page has arrived; new messages are added from then on.
    pub started: bool,
    /// There are older messages on the Hub.
    pub more: bool,
    pub loading: bool,
}

impl Thread {
    /// Adds a message in order, unless it is already here.
    pub fn add(&mut self, message: ChatMessage) {
        if let Err(at) = self.messages.binary_search_by_key(&message.id, |m| m.id) {
            self.messages.insert(at, message);
        }
    }
}

/// What the Hub should be asked next.
#[derive(Debug, PartialEq)]
pub enum Need {
    Overview,
    /// The page before the oldest loaded message, or the latest page.
    Page(String, Option<i64>),
    /// Everything after this message.
    Newer(String, i64),
    Read(ChatRead),
}

pub struct Chat {
    me: String,
    /// The public channel first, then private chats, latest first.
    pub channels: Vec<ChatChannel>,
    threads: HashMap<String, Thread>,
    /// The live socket is up: messages arrive as they are sent.
    pub connected: bool,
    pub admin: bool,
    muted_until: Option<i64>,
    /// The channel on screen. What arrives in it counts as read.
    viewing: Option<String>,
    marked: HashMap<String, i64>,
    seen: HashSet<i64>,
    pub needs: Vec<Need>,
}

fn public() -> ChatChannel {
    ChatChannel { id: rules::PUBLIC_CHANNEL.into(), person: None, last: None, unread: 0 }
}

impl Chat {
    pub fn new(me: &str) -> Self {
        Self {
            me: me.into(),
            channels: vec![public()],
            threads: HashMap::new(),
            connected: false,
            admin: false,
            muted_until: None,
            viewing: None,
            marked: HashMap::new(),
            seen: HashSet::new(),
            needs: vec![Need::Overview],
        }
    }

    pub fn me(&self) -> &str {
        &self.me
    }
    pub fn channel(&self, id: &str) -> Option<&ChatChannel> {
        self.channels.iter().find(|c| c.id == id)
    }
    pub fn thread(&self, id: &str) -> Option<&Thread> {
        self.threads.get(id)
    }
    pub fn unread(&self) -> u32 {
        self.channels.iter().map(|c| c.unread).sum()
    }
    /// Until when this user can't write, in Unix seconds.
    pub fn muted(&self, now: i64) -> Option<i64> {
        self.muted_until.filter(|t| *t > now)
    }
    /// Their own messages, or any public one for a chat admin.
    pub fn can_delete(&self, m: &ChatMessage) -> bool {
        m.from.id == self.me || self.admin && m.channel == rules::PUBLIC_CHANNEL
    }
    pub fn can_mute(&self, person: &Person) -> bool {
        self.admin && !person.admin && person.id != self.me
    }

    /// The private chat with someone, listed (empty) if it is new.
    pub fn direct(&mut self, person: &Person) -> String {
        let id = rules::direct_channel(&self.me, &person.id);
        if self.channel(&id).is_none() {
            self.channels.push(ChatChannel { id: id.clone(), person: Some(person.clone()), last: None, unread: 0 });
        }
        id
    }

    /// Put a channel on screen, or none. Opening one loads its latest page
    /// and marks it read.
    pub fn view(&mut self, id: Option<&str>) {
        if self.viewing.as_deref() == id {
            return;
        }
        self.viewing = id.map(str::to_owned);
        if let Some(id) = id {
            if !self.threads.get(id).is_some_and(|t| t.started) {
                self.older(id);
            }
            self.read(id);
        }
    }

    /// Ask for the page before the oldest loaded message.
    pub fn older(&mut self, id: &str) {
        let t = self.threads.entry(id.into()).or_default();
        if t.loading || t.started && !t.more {
            return;
        }
        t.loading = true;
        self.needs.push(Need::Page(id.into(), t.messages.first().map(|m| m.id)));
    }

    /// A page asked for by `older` arrived, or failed.
    pub fn page(&mut self, id: &str, page: Option<ChatMessages>) {
        let Some(t) = self.threads.get_mut(id) else { return };
        t.loading = false;
        let Some(page) = page else { return };
        t.more = page.more;
        t.started = true;
        for m in page.messages {
            self.seen.insert(m.id);
            t.add(m);
        }
        if self.viewing.as_deref() == Some(id) {
            self.read(id);
        }
    }

    /// The socket came up or dropped: list the channels again and fetch what
    /// open conversations missed.
    pub fn live(&mut self, connected: bool) {
        self.connected = connected;
        self.needs.push(Need::Overview);
        for (id, t) in &mut self.threads {
            match t.messages.last() {
                Some(last) if t.started => self.needs.push(Need::Newer(id.clone(), last.id)),
                // A conversation that couldn't load is tried again.
                _ if !t.loading && self.viewing.as_ref() == Some(id) => {
                    t.loading = true;
                    self.needs.push(Need::Page(id.clone(), None));
                }
                _ => {}
            }
        }
    }

    pub fn overview(&mut self, overview: ChatOverview) {
        // Keep private chats started here that have no messages yet.
        let started: Vec<_> = self
            .channels
            .drain(..)
            .filter(|c| c.person.is_some() && c.last.is_none() && !overview.channels.iter().any(|o| o.id == c.id))
            .collect();
        self.channels = overview.channels;
        if !self.channels.iter().any(|c| c.id == rules::PUBLIC_CHANNEL) {
            self.channels.insert(0, public());
        }
        self.channels.extend(started);
        self.admin = overview.admin;
        self.muted_until = overview.muted_until;
        if let Some(id) = self.viewing.clone() {
            self.read(&id);
        }
    }

    /// Takes in a message from the socket or from sending one. Each counts once.
    pub fn receive(&mut self, m: ChatMessage) {
        if let Some(t) = self.threads.get_mut(&m.channel).filter(|t| t.started) {
            t.add(m.clone());
        }
        let newest = self.channel(&m.channel).and_then(|c| c.last.as_ref()).map_or(0, |l| l.id);
        if !self.seen.insert(m.id) || newest >= m.id {
            return;
        }
        let mine = m.from.id == self.me;
        let on_screen = self.viewing.as_deref() == Some(&m.channel);
        let counts = u32::from(!mine && !on_screen);
        if let Some(c) = self.channels.iter_mut().find(|c| c.id == m.channel) {
            c.unread += counts;
            c.last = Some(m.clone());
        } else {
            // A new private chat. From this user's other device, only the Hub
            // knows who it is with.
            if mine {
                self.needs.push(Need::Overview);
            }
            let person = (!mine).then(|| m.from.clone());
            self.channels.push(ChatChannel { id: m.channel.clone(), person, last: Some(m.clone()), unread: counts });
        }
        self.channels.sort_by_key(|c| {
            (c.id != rules::PUBLIC_CHANNEL, std::cmp::Reverse(c.last.as_ref().map_or(i64::MAX, |l| l.id)))
        });
        if on_screen {
            self.read(&m.channel);
        }
    }

    /// Takes out a deleted message, wherever it shows.
    pub fn removed(&mut self, m: &ChatMessage) {
        if let Some(t) = self.threads.get_mut(&m.channel) {
            t.messages.retain(|x| x.id != m.id);
        }
        // The list shows the latest message; the Hub knows the one before it.
        if self.channel(&m.channel).and_then(|c| c.last.as_ref()).is_some_and(|l| l.id == m.id) {
            self.needs.push(Need::Overview);
        }
    }

    fn read(&mut self, id: &str) {
        let newest = self.threads.get(id).and_then(|t| t.messages.last()).map(|m| m.id);
        let Some(c) = self.channels.iter_mut().find(|c| c.id == id) else { return };
        c.unread = 0;
        let Some(up_to) = newest.or(c.last.as_ref().map(|m| m.id)) else { return };
        let marked = self.marked.entry(id.into()).or_default();
        if *marked < up_to {
            *marked = up_to;
            self.needs.push(Need::Read(ChatRead { channel: id.into(), up_to }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: i64, channel: &str, from: &str) -> ChatMessage {
        let from = Person { id: from.into(), name: from.into(), photo: None, admin: false };
        ChatMessage { id, channel: channel.into(), from, text: format!("m{id}"), sent_at: id }
    }
    fn page(messages: Vec<ChatMessage>, more: bool) -> Option<ChatMessages> {
        Some(ChatMessages { messages, more })
    }
    fn ids(chat: &Chat, channel: &str) -> Vec<i64> {
        chat.thread(channel).unwrap().messages.iter().map(|m| m.id).collect()
    }

    #[test]
    fn opening_loads_and_reads_then_pages_back() {
        let mut chat = Chat::new("me");
        chat.needs.clear();
        chat.view(Some("public"));
        assert_eq!(chat.needs, [Need::Page("public".into(), None)]);
        chat.older("public");
        assert_eq!(chat.needs.len(), 1, "one page at a time");
        chat.needs.clear();
        chat.page("public", page(vec![message(5, "public", "bob"), message(6, "public", "bob")], true));
        assert_eq!(chat.needs, [Need::Read(ChatRead { channel: "public".into(), up_to: 6 })]);
        chat.needs.clear();
        chat.older("public");
        assert_eq!(chat.needs, [Need::Page("public".into(), Some(5))]);
        chat.page("public", page(vec![message(4, "public", "bob")], false));
        assert_eq!(ids(&chat, "public"), [4, 5, 6]);
        chat.needs.clear();
        chat.older("public");
        assert!(chat.needs.is_empty());
    }

    #[test]
    fn messages_count_once_and_not_when_on_screen_or_mine() {
        let mut chat = Chat::new("me");
        let dm = rules::direct_channel("me", "bob");
        chat.receive(message(1, "public", "bob"));
        chat.receive(message(1, "public", "bob"));
        chat.receive(message(2, "public", "me"));
        chat.receive(message(3, &dm, "bob"));
        assert_eq!(chat.unread(), 2);
        assert_eq!(chat.channel(&dm).unwrap().person.as_ref().unwrap().id, "bob");
        chat.view(Some("public"));
        chat.page("public", page(vec![message(1, "public", "bob"), message(2, "public", "me")], false));
        chat.receive(message(4, "public", "bob"));
        assert_eq!((chat.unread(), ids(&chat, "public")), (1, vec![1, 2, 4]));
        chat.view(None);
        chat.receive(message(5, "public", "bob"));
        assert_eq!(chat.channel("public").unwrap().unread, 1);
    }

    #[test]
    fn overview_keeps_new_private_chats_and_rights() {
        let mut chat = Chat::new("me");
        let erin = Person { id: "erin".into(), name: "Erin".into(), photo: None, admin: false };
        let id = chat.direct(&erin);
        let overview: ChatOverview =
            serde_json::from_str(include_str!("../../../../core/contract/chat_overview_moderator.json")).unwrap();
        chat.overview(overview.clone());
        chat.overview(overview);
        assert_eq!(chat.channels.iter().filter(|c| c.id == id).count(), 1);
        assert!(chat.can_mute(&erin) && chat.can_delete(&message(1, "public", "erin")));
        assert!(!chat.can_delete(&message(1, "dm:erin:me", "erin")));
        assert!(!chat.can_mute(&Person { admin: true, ..erin }));
    }

    #[test]
    fn deleting_and_reconnecting_ask_the_hub() {
        let mut chat = Chat::new("me");
        chat.view(Some("public"));
        chat.page("public", page(vec![message(7, "public", "bob")], false));
        chat.receive(message(8, "public", "bob"));
        chat.needs.clear();
        chat.live(true);
        assert_eq!(chat.needs, [Need::Overview, Need::Newer("public".into(), 8)]);
        chat.needs.clear();
        chat.removed(&message(8, "public", "bob"));
        assert_eq!((ids(&chat, "public"), chat.needs.len()), (vec![7], 1));
    }
}
