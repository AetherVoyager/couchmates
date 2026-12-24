mod direct;
use super::{Handle, Hub, check_grant, egui};
use crate::{buttons, cards, fonts, form, icons, palette};
use couchmates_core::api::VoiceTokenRequest;
use eframe::egui::{Align, Color32, Layout, RichText, Sense, vec2};
use livekit::prelude::*;
use std::{collections::HashSet, time::Duration};
use tokio::sync::{Mutex, mpsc, watch};

// PlatformAudio shares a process-wide device module. The previous room must
// stop recording before another session is allowed to acquire its devices.
static DEVICE: Mutex<()> = Mutex::const_new(());

#[derive(Default, Clone)]
struct State {
    connected: bool,
    reconnecting: bool,
    mic: bool,
    level: f32,
    warning: Option<String>,
    inputs: Vec<(String, String)>,
    outputs: Vec<(String, String)>,
    input: Option<String>,
    output: Option<String>,
    members: Vec<Member>,
}

#[derive(Clone)]
struct Member {
    id: String,
    name: String,
    speaking: bool,
    audible: bool,
    silenced: bool,
}

enum Command {
    Mic(bool),
    Silence(String, bool),
    Refresh,
    Input(String),
    Output(String),
}

pub(super) struct Session {
    commands: mpsc::UnboundedSender<Command>,
    state: watch::Receiver<State>,
}

impl Session {
    pub(super) fn start(runtime: &Handle, hub: Hub, code: String) -> Self {
        let (tx, state) = watch::channel(State::default());
        let (commands, rx) = mpsc::unbounded_channel();
        runtime.spawn(async move {
            if let Err(error) = run(hub, code, &tx, rx).await {
                tx.send_replace(State { warning: Some(error), ..Default::default() });
            }
        });
        Self { commands, state }
    }

    pub(super) fn others_speaking(&self) -> bool {
        let s = self.state.borrow();
        s.connected && s.members.iter().any(|m| m.speaking && !m.silenced)
    }

    /// The microphone, who is in voice and the sound devices. True to leave.
    pub(super) fn ui(&mut self, ui: &mut egui::Ui) -> bool {
        let s = self.state.borrow().clone();
        let closed = self.commands.is_closed();
        if !closed {
            ui.ctx().request_repaint_after(Duration::from_millis(150));
        }
        let ready = (s.connected || s.mic) && !closed;
        let status = match (closed, s.reconnecting, s.connected, s.mic) {
            (true, ..) => "Voice chat didn't connect.",
            (_, true, ..) => "Reconnecting voice chat…",
            (_, _, false, _) => "Joining voice chat…",
            (_, _, _, true) => "You can be heard.",
            _ => "Muted. Click the mic to talk.",
        };
        let leave = ui
            .horizontal(|ui| {
                let name = if s.mic { "Mute" } else { "Unmute" };
                let icon = if s.mic { icons::MIC } else { icons::MIC_OFF };
                if buttons::round(ui, icon, name, s.mic).clicked() && ready {
                    let _ = self.commands.send(Command::Mic(!s.mic));
                }
                ui.add_space(8.);
                ui.label(RichText::new(status).font(fonts::body(14.)));
                let away = if closed { "Close" } else { "Leave voice" };
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    buttons::text(ui, None, away, palette::accent()).clicked()
                })
                .inner
            })
            .inner;
        if let Some(error) = &s.warning {
            ui.add_space(4.);
            cards::paragraph(ui, error, fonts::body(14.), palette::ERROR, 0, 1.43);
        }
        if s.connected && !closed {
            self.check(ui, &s);
        }
        leave
    }

    /// Proof that voice works: your level, and who can be heard.
    fn check(&self, ui: &mut egui::Ui, s: &State) {
        ui.add_space(12.);
        ui.label(RichText::new("Voice check").font(fonts::semibold(14.)));
        ui.add_space(8.);
        ui.horizontal(|ui| {
            icon(ui, if s.mic { icons::MIC } else { icons::MIC_OFF }, Color32::WHITE);
            ui.label("Your mic");
            ui.add_space(4.);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.), Sense::hover());
            ui.painter().rect_filled(r, 4, palette::TOOLTIP);
            let level = if s.mic { s.level } else { 0. };
            ui.painter().rect_filled(r.with_max_x(r.left() + r.width() * level), 4, SPEAKING);
        });
        ui.add_space(4.);
        let hint = if s.mic { "Talk: the bar should move." } else { "Unmute to test your mic." };
        ui.label(RichText::new(hint).font(fonts::body(12.)).color(palette::MUTED));
        ui.add_space(8.);
        if s.members.is_empty() {
            ui.label(RichText::new("Nobody else is in voice yet.").font(fonts::body(12.)));
        }
        for m in &s.members {
            let (mark, ink, note) = match () {
                _ if m.silenced => (icons::VOLUME_OFF, palette::MUTED, "silenced by you"),
                _ if m.speaking => (icons::GRAPHIC_EQ, SPEAKING, "speaking"),
                _ if m.audible => (icons::MIC, Color32::WHITE, "audio reaching you"),
                _ => (icons::MIC_OFF, Color32::WHITE, "muted"),
            };
            ui.push_id(&m.id, |ui| {
                ui.horizontal(|ui| {
                    icon(ui, mark, ink);
                    ui.label(&m.name);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let act = if m.silenced { "Hear again" } else { "Silence" };
                        if buttons::text(ui, None, act, palette::accent()).clicked() {
                            let _ = self.commands.send(Command::Silence(m.id.clone(), !m.silenced));
                        }
                        ui.label(RichText::new(note).font(fonts::body(12.)).color(palette::MUTED));
                    });
                });
            });
        }
        ui.add_space(8.);
        for (title, list, current, input) in
            [("Microphone", &s.inputs, &s.input, true), ("Speakers", &s.outputs, &s.output, false)]
        {
            let mut options = vec![(None, "System default".to_owned())];
            options.extend(list.iter().map(|(id, name)| (Some(id.clone()), name.clone())));
            let mut chosen = current.clone().filter(|id| list.iter().any(|(known, _)| known == id));
            let options: Vec<_> = options.iter().map(|(id, name)| (id.clone(), name.as_str())).collect();
            let before = chosen.clone();
            form::pick(ui, None, (title, ""), &mut chosen, &options);
            if chosen != before
                && let Some(id) = chosen
            {
                let _ = self.commands.send(if input { Command::Input(id) } else { Command::Output(id) });
            }
        }
        if buttons::text(ui, None, "Look for new devices", palette::accent()).clicked() {
            let _ = self.commands.send(Command::Refresh);
        }
    }
}

/// Someone's voice, as a colour.
const SPEAKING: Color32 = Color32::from_rgb(0x00, 0xE6, 0x76);

fn icon(ui: &mut egui::Ui, icon: char, ink: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(18., 24.), Sense::hover());
    icons::paint(ui.painter(), r.center(), 18., icon, ink);
}

impl State {
    fn devices(&mut self, audio: &PlatformAudio) {
        self.inputs = audio.recording_devices().map(|d| (d.id.to_string(), d.name)).collect();
        self.outputs = audio.playout_devices().map(|d| (d.id.to_string(), d.name)).collect();
    }

    fn participants(&mut self, room: &Room, silenced: &HashSet<String>) {
        self.level = room.local_participant().audio_level().clamp(0., 1.);
        self.members = room
            .remote_participants()
            .into_values()
            .map(|p| {
                let id = p.identity().to_string();
                let silenced = silenced.contains(&id);
                let mut audible = false;
                for publication in p.track_publications().into_values() {
                    if let Some(RemoteTrack::Audio(track)) = publication.track() {
                        if silenced && track.is_enabled() {
                            track.disable();
                        }
                        if !silenced && !track.is_enabled() {
                            track.enable();
                        }
                        audible |= !publication.is_muted();
                    }
                }
                let name = p.name();
                Member {
                    id,
                    name: if name.is_empty() { "Guest".into() } else { name },
                    speaking: audible && p.is_speaking(),
                    audible,
                    silenced,
                }
            })
            .collect();
        self.members.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    }
}

const MIC_ERROR: &str =
    "Couldn’t open the microphone. Check device permissions or choose another input. You can still listen.";

async fn enable(
    room: &Room,
    audio: &PlatformAudio,
    mic: &mut Option<LocalAudioTrack>,
    tx: &watch::Sender<State>,
) -> Result<(), &'static str> {
    if mic.is_none() {
        let track = LocalAudioTrack::create_audio_track("Microphone", audio.rtc_source());
        // A delayed publication must never transmit into an abandoned room.
        track.mute();
        let options = TrackPublishOptions { source: TrackSource::Microphone, ..Default::default() };
        let local = room.local_participant();
        tokio::select! {
            biased;
            _=tx.closed()=>return Err(MIC_ERROR),
            result=local.publish_track(LocalTrack::Audio(track.clone()),options)=>{result.map_err(|_|MIC_ERROR)?;}
        }
        *mic = Some(track);
    }
    audio.start_recording().map_err(|_| MIC_ERROR)?;
    if tx.is_closed() || room.connection_state() != ConnectionState::Connected {
        return Err(MIC_ERROR);
    }
    if let Some(track) = mic {
        track.unmute();
    }
    Ok(())
}

async fn run(
    hub: Hub,
    code: String,
    tx: &watch::Sender<State>,
    mut rx: mpsc::UnboundedReceiver<Command>,
) -> Result<(), String> {
    let request = VoiceTokenRequest { room: code };
    let grant = tokio::select! {
        _=tx.closed()=>return Ok(()),
        grant=hub.voice_token(&request)=>grant?,
    };
    let direct = grant.mode == couchmates_core::api::voice_mode::DIRECT;
    if direct {
        super::protocol::identity(&request.room, &grant)?;
    } else {
        check_grant(&request.room, &grant)?;
    }
    let _lock = tokio::select! {
        _ = tx.closed() => return Ok(()),
        lock = DEVICE.lock() => lock,
    };
    let audio = PlatformAudio::new().map_err(|_| "No audio device available. Check your sound settings.")?;
    if direct {
        return direct::run(hub, request.room, grant, audio, tx, rx).await;
    }
    let (room, mut events) = tokio::select! {
        _=tx.closed()=>return Ok(()),
        result=Room::connect(&grant.url,&grant.token,RoomOptions::default())=>result.map_err(|_|"Couldn’t connect to the voice server.")?,
    };
    if room.name() != grant.room {
        let _ = room.close().await;
        return Err("The voice room didn’t match this watch party.".into());
    }
    let mut state = State::default();
    state.devices(&audio);
    let mut mic: Option<LocalAudioTrack> = None;
    let mut silenced = HashSet::new();
    loop {
        state.connected = room.connection_state() == ConnectionState::Connected;
        state.reconnecting = room.connection_state() == ConnectionState::Reconnecting;
        state.mic = mic.as_ref().is_some_and(|track| !track.is_muted());
        state.participants(&room, &silenced);
        tx.send_replace(state.clone());
        tokio::select! {
            biased;
            _ = tx.closed() => break,
            cmd = rx.recv() => {
                let Some(cmd) = cmd else { break };
                state.warning = None;
                handle_command(cmd, &room, &audio, &mut mic, &mut silenced, &mut state, tx).await;
            }
            event = events.recv() => {
                if matches!(event, Some(RoomEvent::Disconnected {..}) | None) { break; }
            }
        }
    }
    if let Some(track) = mic {
        track.mute();
    }
    let _ = audio.stop_recording();
    let _ = room.close().await;
    Err("Voice disconnected. Join again to retry.".into())
}

async fn handle_command(
    cmd: Command,
    room: &Room,
    audio: &PlatformAudio,
    mic: &mut Option<LocalAudioTrack>,
    silenced: &mut HashSet<String>,
    state: &mut State,
    tx: &watch::Sender<State>,
) {
    match cmd {
        Command::Mic(true) if state.connected => {
            if let Err(error) = enable(room, audio, mic, tx).await {
                let _ = audio.stop_recording();
                state.warning = Some(error.into());
            }
        }
        Command::Mic(_) => {
            if let Some(track) = mic {
                track.mute();
            }
            let _ = audio.stop_recording();
        }
        Command::Refresh => state.devices(audio),
        Command::Input(id) => {
            let device = RecordingDeviceId::from_unchecked_guid(&id);
            if audio.switch_recording_device(&device).is_ok() {
                state.input = Some(id);
            } else {
                if let Some(track) = mic {
                    track.mute();
                }
                state.warning = Some(MIC_ERROR.into());
            }
            if mic.as_ref().is_none_or(|track| track.is_muted()) {
                let _ = audio.stop_recording();
            }
        }
        Command::Output(id) => {
            let device = PlayoutDeviceId::from_unchecked_guid(&id);
            if audio.switch_playout_device(&device).is_ok() {
                state.output = Some(id);
            } else {
                state.warning = Some("Couldn’t change speakers. Refresh devices and retry.".into());
            }
        }
        Command::Silence(id, true) => {
            silenced.insert(id);
        }
        Command::Silence(id, false) => {
            silenced.remove(&id);
        }
    }
}
