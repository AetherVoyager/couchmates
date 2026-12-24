//! One voice session per watch room. Dropping the session closes its worker.
use crate::{buttons, form, hub::Hub, icons, work::Job};
use eframe::egui;
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
};

pub mod choices;
#[cfg(feature = "livekit")]
mod native;
mod panel;
#[cfg(any(test, feature = "livekit"))]
mod protocol;
mod talk;
use choices::Choices;

/// Sound devices: their ids and names.
type Devices = Vec<(String, String)>;

#[derive(Default, Clone)]
struct State {
    connected: bool,
    reconnecting: bool,
    mic: bool,
    level: f32,
    warning: Option<String>,
    inputs: Devices,
    outputs: Devices,
    members: Vec<Member>,
}

#[derive(Clone)]
struct Member {
    id: String,
    name: String,
    speaking: bool,
    audible: bool,
}

#[cfg_attr(not(feature = "livekit"), expect(dead_code, reason = "only the native worker reads them"))]
enum Command {
    /// Open or close the microphone.
    Mic(bool),
    /// Push-to-talk. Letting go leaves the device open but silent, so the
    /// next press doesn't cut off the first word.
    Talk(bool),
    Choose(Box<Choices>),
    Refresh,
}

struct Session {
    commands: mpsc::UnboundedSender<Command>,
    state: watch::Receiver<State>,
}

impl Session {
    fn start(runtime: &Handle, hub: Hub, code: String, choices: Choices) -> Self {
        let (tx, state) = watch::channel(State::default());
        let (commands, rx) = mpsc::unbounded_channel();
        #[cfg(feature = "livekit")]
        runtime.spawn(async move {
            if let Err(error) = native::run(hub, code, choices, &tx, rx).await {
                tx.send_replace(State { warning: Some(error), ..Default::default() });
            }
        });
        #[cfg(not(feature = "livekit"))]
        {
            let _ = (runtime, hub, code, choices, rx);
            tx.send_replace(State {
                warning: Some("This build doesn't include voice chat.".into()),
                ..Default::default()
            });
        }
        Self { commands, state }
    }

    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }
    fn closed(&self) -> bool {
        self.commands.is_closed()
    }
}

/// The microphones on this computer, outside a call.
async fn microphones() -> Devices {
    #[cfg(feature = "livekit")]
    return native::microphones().await;
    #[cfg(not(feature = "livekit"))]
    Vec::new()
}

/// The mic button, for the player and the watch party.
#[derive(Clone)]
pub struct Button {
    icon: char,
    name: String,
    on: bool,
    act: Act,
}
#[derive(Clone, Copy, PartialEq)]
enum Act {
    Wait,
    Join,
    Mic(bool),
    Hold,
}
/// What the user did with the button in this frame.
#[derive(Clone, Copy, Default)]
pub struct Press {
    pub clicked: bool,
    pub held: bool,
}

impl Button {
    pub fn show(&self, ui: &mut egui::Ui) -> (egui::Response, Press) {
        let hit = buttons::round(ui, self.icon, &self.name, self.on);
        // egui forgets the button once a press is too long for a click.
        let id = hit.id.with("held");
        let was = ui.data(|d| d.get_temp(id)).unwrap_or(false);
        let held = hit.is_pointer_button_down_on() || was && ui.input(|i| i.pointer.primary_down());
        ui.data_mut(|d| d.insert_temp(id, held));
        let press = Press { clicked: hit.clicked(), held };
        (hit, press)
    }
}

#[derive(Default)]
pub struct Voice {
    room: Option<(Handle, Hub, String)>,
    session: Option<Session>,
    choices: Choices,
    /// The microphones as last seen outside a call.
    found: Option<Devices>,
    looking: Job<Devices>,
    key: talk::Held,
    /// The mic button was held in the last frame.
    pressed: bool,
    /// Whether the session was told that the user talks.
    talking: bool,
}

impl Voice {
    pub fn code(&self) -> Option<&str> {
        self.room.as_ref().map(|(_, _, code)| code.as_str())
    }

    pub fn join(&mut self, runtime: &Handle, hub: &Hub, code: &str) {
        if self.code() == Some(code) {
            return;
        }
        self.leave();
        self.room = Some((runtime.clone(), hub.clone(), code.to_owned()));
        self.start();
    }

    fn start(&mut self) {
        self.talking = false;
        self.session = self
            .room
            .as_ref()
            .map(|(runtime, hub, code)| Session::start(runtime, hub.clone(), code.clone(), self.choices.clone()));
    }

    pub fn leave(&mut self) {
        self.room = None;
        self.session = None;
        self.talking = false;
        self.pressed = false;
    }

    /// Someone who can be heard here is talking.
    pub fn others_speaking(&self) -> bool {
        self.session.as_ref().is_some_and(|session| {
            let s = session.state.borrow();
            s.connected && s.members.iter().any(|m| m.speaking && self.choices.gain(&m.id) > 0.)
        })
    }

    /// Follow the settings and the talk key. Call it in every frame, before
    /// anything else looks at the keyboard.
    pub fn tick(&mut self, ctx: &egui::Context, choices: &Choices) {
        if self.choices != *choices {
            self.choices = choices.clone();
            if let Some(session) = &self.session {
                session.send(Command::Choose(Box::new(choices.clone())));
            }
        }
        let pressed = std::mem::take(&mut self.pressed);
        let ready = self.session.as_ref().is_some_and(|s| !s.closed() && s.state.borrow().connected);
        if !choices.push_to_talk || !ready {
            // Reconnecting or leaving let go of the mic already.
            self.key = talk::Held::default();
            if std::mem::take(&mut self.talking)
                && let Some(session) = &self.session
            {
                session.send(Command::Talk(false));
            }
            return;
        }
        let talking = self.key.update(ctx, choices.talk_key()) || pressed && ctx.input(|i| i.focused);
        if talking != self.talking {
            self.talking = talking;
            self.session.as_ref().unwrap().send(Command::Talk(talking));
        }
    }

    /// The mic button. None outside a watch party.
    pub fn button(&self) -> Option<Button> {
        self.room.as_ref()?;
        let state = self.session.as_ref().filter(|s| !s.closed()).map(|s| s.state.borrow().clone());
        let Some(s) = state else {
            let name = "Join voice chat".into();
            return Some(Button { icon: icons::HEADSET_MIC, name, on: false, act: Act::Join });
        };
        let (name, act) = match () {
            _ if s.reconnecting => ("Reconnecting voice chat…".into(), Act::Wait),
            _ if !s.connected => ("Joining voice chat…".into(), Act::Wait),
            _ if self.choices.push_to_talk => {
                let key = choices::label(self.choices.talk_key());
                (format!("Hold to talk, or hold {key}"), Act::Hold)
            }
            _ => (if s.mic { "Mute" } else { "Unmute" }.into(), Act::Mic(!s.mic)),
        };
        Some(Button { icon: if s.mic { icons::MIC } else { icons::MIC_OFF }, name, on: s.mic, act })
    }

    /// Do what the button's press asks for.
    pub fn press(&mut self, ctx: &egui::Context, button: &Button, press: Press) {
        match (button.act, &self.session) {
            (Act::Join, _) if press.clicked => self.start(),
            (Act::Mic(on), Some(session)) if press.clicked => session.send(Command::Mic(on)),
            (Act::Hold, _) => {
                self.pressed |= press.held;
                if press.held != self.talking {
                    ctx.request_repaint();
                }
            }
            _ => {}
        }
    }

    /// The voice part of the watch party sheet. True when a choice should be saved.
    pub fn ui(&mut self, ui: &mut egui::Ui, choices: &mut Choices) -> bool {
        let Some(button) = self.button() else { return false };
        let state = self.session.as_ref().map(|s| (s.state.borrow().clone(), s.closed()));
        let out = panel::show(ui, &button, state.as_ref(), choices);
        self.press(ui.ctx(), &button, out.press);
        if out.refresh
            && let Some(session) = &self.session
        {
            session.send(Command::Refresh);
        }
        if out.leave {
            self.session = None;
        }
        out.changed
    }

    /// The settings of voice chat that need the sound devices or the keyboard.
    pub fn microphone(&mut self, ui: &mut egui::Ui, choices: &mut Choices) {
        if let Some(devices) = self.looking.take() {
            self.found = Some(devices);
        }
        let live = self.session.as_ref().filter(|s| s.state.borrow().connected);
        let list = match live {
            Some(session) => session.state.borrow().inputs.clone(),
            None => self.found.clone().unwrap_or_default(),
        };
        let mut look = live.is_none() && self.found.is_none() && !self.looking.busy();
        let options = panel::options(&list);
        let mut chosen = panel::known(&choices.microphone, &list);
        let before = chosen.clone();
        form::pick_with(ui, icons::MIC_NONE, ("Microphone", ""), &mut chosen, &options, 40., |ui| {
            look |= icons::button(ui, icons::REFRESH, 24., "Look for microphones again").clicked();
        });
        if chosen != before {
            choices.microphone = chosen;
        }
        if look {
            match live {
                Some(session) => session.send(Command::Refresh),
                None => self.looking = Job::new(ui.ctx(), microphones()),
            }
        }
    }
}

/// The talk key's row in the settings.
pub fn talk_key(ui: &mut egui::Ui, choices: &mut Choices) {
    talk::picker(ui, choices);
}

#[cfg(any(feature = "livekit", test))]
fn check_grant(code: &str, grant: &couchmates_core::api::VoiceTokenResponse) -> Result<(), &'static str> {
    use couchmates_core::{api::voice_mode, rules::room_for_watch_code};
    if grant.mode != voice_mode::LIVEKIT {
        return Err("This invitation is not for LiveKit.");
    }
    if room_for_watch_code(code).as_deref() != Some(grant.room.as_str())
        || grant.token.trim().is_empty()
        || !url::Url::parse(&grant.url).is_ok_and(|u| {
            matches!(u.scheme(), "ws" | "wss") && u.has_host() && u.username().is_empty() && u.password().is_none()
        })
    {
        return Err("The Hub returned an invalid voice invitation.");
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grant_is_bound_to_watch_party() {
        let mut grant = serde_json::from_str(include_str!("../../../core/contract/voice_token_response.json")).unwrap();
        assert_eq!(check_grant("abc-123", &grant), Ok(()));
        assert!(check_grant("elsewhere", &grant).is_err());
        let valid_url = grant.url.clone();
        for invalid in ["https://wrong.example", "wss://user:password@host", "invalid"] {
            grant.url = invalid.into();
            assert!(check_grant("ABC123", &grant).is_err());
        }
        grant.url = valid_url;
        grant.token.clear();
        assert!(check_grant("ABC123", &grant).is_err());
    }
    #[test]
    fn direct_grants_never_reach_livekit() {
        let grant =
            serde_json::from_str(include_str!("../../../core/contract/voice_token_response_direct.json")).unwrap();
        assert!(check_grant("abc-123", &grant).is_err());
        assert_eq!(protocol::identity("abc-123", &grant), Ok("u1:d1"));
    }
    #[test]
    fn detached_voice_is_silent() {
        let mut voice = Voice::default();
        voice.leave();
        assert!(!voice.others_speaking());
    }

    fn connected(choices: &Choices) -> (Voice, watch::Sender<State>, mpsc::UnboundedReceiver<Command>) {
        let (tx, state) = watch::channel(State { connected: true, ..Default::default() });
        let (commands, rx) = mpsc::unbounded_channel();
        let session = Some(Session { commands, state });
        (Voice { session, choices: choices.clone(), ..Default::default() }, tx, rx)
    }

    #[test]
    fn holding_the_key_or_the_button_talks() {
        use egui::{Event, Key, Modifiers, RawInput};
        let ctx = egui::Context::default();
        let choices = Choices { push_to_talk: true, ..Default::default() };
        let (mut voice, state, mut rx) = connected(&choices);
        let mut step = |voice: &mut Voice, key: Option<bool>| {
            let events = key.map(|pressed| Event::Key {
                key: Key::Backtick,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
            let input = RawInput { events: events.into_iter().collect(), ..Default::default() };
            ctx.run_ui(input, |ui| voice.tick(ui.ctx(), &choices)).textures_delta.clear();
            match rx.try_recv() {
                Ok(Command::Talk(on)) => Some(on),
                _ => None,
            }
        };
        assert_eq!(step(&mut voice, None), None);
        assert_eq!(step(&mut voice, Some(true)), Some(true));
        assert_eq!(step(&mut voice, None), None);
        assert_eq!(step(&mut voice, Some(false)), Some(false));
        voice.pressed = true;
        assert_eq!(step(&mut voice, None), Some(true));
        assert_eq!(step(&mut voice, None), Some(false));
        // Losing the connection closes the mic, and it stays closed after.
        assert_eq!(step(&mut voice, Some(true)), Some(true));
        state.send_modify(|s| s.connected = false);
        assert_eq!(step(&mut voice, None), Some(false));
        state.send_modify(|s| s.connected = true);
        assert_eq!(step(&mut voice, None), None);
    }

    #[test]
    fn a_long_press_keeps_holding_the_button() {
        use egui::{Event, Modifiers, PointerButton::Primary, RawInput, pos2};
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let button = Button { icon: icons::MIC, name: "Hold".into(), on: false, act: Act::Hold };
        let mut spot = pos2(0., 0.);
        let mut step = |time: f64, pressed: Option<bool>| {
            let mut events = vec![Event::PointerMoved(spot)];
            events.extend(pressed.map(|pressed| Event::PointerButton {
                pos: spot,
                button: Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }));
            let mut held = false;
            let input = RawInput { time: Some(time), events, ..Default::default() };
            ctx.run_ui(input, |ui| {
                let (hit, press) = button.show(ui);
                (spot, held) = (hit.rect.center(), press.held);
            })
            .textures_delta
            .clear();
            held
        };
        assert!(!step(0., None) && !step(0.1, None));
        assert!(step(0.2, Some(true)) && step(1., None) && step(9., None));
        assert!(!step(9.1, Some(false)) && !step(9.2, None));
    }

    #[test]
    fn someone_turned_down_to_nothing_does_not_lower_the_movie() {
        let (mut voice, state, _rx) = connected(&Choices::default());
        let member = Member { id: "u2:d1".into(), name: "Bea".into(), speaking: true, audible: true };
        state.send_modify(|s| s.members = vec![member]);
        assert!(voice.others_speaking());
        voice.choices.set_volume_of("u2:d1", 0);
        assert!(!voice.others_speaking());
    }
}
