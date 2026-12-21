mod direct;
use super::{Handle, Hub, check_grant, egui};
use couchmates_core::api::VoiceTokenRequest;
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

    pub(super) fn ui(&mut self, ui: &mut egui::Ui) -> bool {
        let s = self.state.borrow().clone();
        let closed = self.commands.is_closed();
        if !closed {
            ui.ctx().request_repaint_after(Duration::from_millis(150));
        }
        let status = if closed {
            "Voice disconnected"
        } else if s.reconnecting {
            "Voice reconnecting…"
        } else if s.connected {
            "Voice connected"
        } else {
            "Connecting voice…"
        };
        let leave = ui
            .horizontal_wrapped(|ui| {
                ui.strong(status);
                if (s.connected || s.mic)
                    && !closed
                    && ui.button(if s.mic { "Mute mic" } else { "Unmute mic" }).clicked()
                {
                    let _ = self.commands.send(Command::Mic(!s.mic));
                }
                ui.button(if closed { "Dismiss" } else { "Leave voice" }).clicked()
            })
            .inner;
        if let Some(error) = s.warning {
            ui.colored_label(egui::Color32::from_rgb(255, 190, 100), error);
        }
        if s.connected && !closed {
            if s.mic {
                ui.add(egui::ProgressBar::new(s.level).text("Microphone"));
            }
            for m in s.members {
                ui.push_id(&m.id, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(&m.name);
                        ui.weak(if m.silenced {
                            "Silenced"
                        } else if m.speaking {
                            "Speaking"
                        } else if m.audible {
                            "Listening"
                        } else {
                            "Mic off"
                        });
                        if ui.small_button(if m.silenced { "Restore audio" } else { "Silence" }).clicked() {
                            let _ = self.commands.send(Command::Silence(m.id.clone(), !m.silenced));
                        }
                    });
                });
            }
            ui.collapsing("Audio devices", |ui| {
                for (label, list, current, input) in
                    [("Microphone", s.inputs, s.input, true), ("Speakers", s.outputs, s.output, false)]
                {
                    let selected = list
                        .iter()
                        .find(|(id, _)| Some(id) == current.as_ref())
                        .map(|(_, name)| name.as_str())
                        .unwrap_or("System default");
                    egui::ComboBox::from_label(label).selected_text(selected).show_ui(ui, |ui| {
                        for (id, name) in &list {
                            if ui.selectable_label(current.as_ref() == Some(id), name).clicked() {
                                let _ = self.commands.send(if input {
                                    Command::Input(id.clone())
                                } else {
                                    Command::Output(id.clone())
                                });
                            }
                        }
                    });
                }
                if ui.small_button("Refresh devices").clicked() {
                    let _ = self.commands.send(Command::Refresh);
                }
            });
        }
        leave
    }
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
