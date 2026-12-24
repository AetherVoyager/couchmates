//! The worker behind a voice session, over LiveKit or straight to each peer.
mod direct;
use super::{Choices, Command, Devices, Hub, Member, State, check_grant};
use couchmates_core::api::VoiceTokenRequest;
use livekit::{
    prelude::*, rtc_engine::lk_runtime::LkRuntime, webrtc::peer_connection_factory::native::PeerConnectionFactoryExt,
};
use tokio::sync::{Mutex, mpsc, watch};

// PlatformAudio shares a process-wide device module. The previous room must
// stop recording before another session is allowed to acquire its devices.
static DEVICE: Mutex<()> = Mutex::const_new(());

/// The system's default device, in vendor/webrtc-sys.
const SYSTEM_DEFAULT: u16 = u16::MAX;

/// Look for microphones outside a call. This opens none of them.
pub(super) async fn microphones() -> Devices {
    let _lock = DEVICE.lock().await;
    let mut state = State::default();
    if let Ok(audio) = PlatformAudio::new() {
        state.devices(&audio);
    }
    state.inputs
}

/// The chosen devices in use. None is the system's default.
#[derive(Default)]
struct InUse {
    input: Option<String>,
    output: Option<String>,
}

impl InUse {
    /// Use the chosen devices, or the system's while they are unplugged. The
    /// device module remembers the last session's, so set them at the `start`.
    fn follow(
        &mut self,
        audio: &PlatformAudio,
        state: &State,
        choices: &Choices,
        start: bool,
    ) -> Result<(), &'static str> {
        let runtime = LkRuntime::instance();
        let factory = runtime.pc_factory();
        let known = |id: &String, list: &Devices| list.iter().any(|d| d.0 == *id).then(|| id.clone());
        let mut result = Ok(());
        let input = known(&choices.microphone, &state.inputs);
        if start || input != self.input {
            let done = match &input {
                Some(id) => audio.switch_recording_device(&RecordingDeviceId::from_unchecked_guid(id)).is_ok(),
                None => {
                    let open = factory.recording_is_initialized();
                    (!open || factory.stop_recording())
                        && factory.set_recording_device(SYSTEM_DEFAULT)
                        && (!open || factory.init_recording() && factory.start_recording())
                }
            };
            // Without any microphone the start fails too, but unmuting says so.
            if !done && !start {
                result = Err(MIC_ERROR);
            }
            self.input = input;
        }
        let output = known(&choices.speakers, &state.outputs);
        if start || output != self.output {
            let done = match &output {
                Some(id) => audio.switch_playout_device(&PlayoutDeviceId::from_unchecked_guid(id)).is_ok(),
                None => {
                    let open = factory.playout_is_initialized();
                    (!open || factory.stop_playout())
                        && factory.set_playout_device(SYSTEM_DEFAULT)
                        && (!open || factory.init_playout() && factory.start_playout())
                }
            };
            if !done && !start && result.is_ok() {
                result = Err("Couldn’t change speakers. Look for new devices and try again.");
            }
            self.output = output;
        }
        result
    }
}

impl State {
    fn devices(&mut self, audio: &PlatformAudio) {
        self.inputs = audio.recording_devices().map(|d| (d.id.to_string(), d.name)).collect();
        self.outputs = audio.playout_devices().map(|d| (d.id.to_string(), d.name)).collect();
    }

    fn participants(&mut self, room: &Room, choices: &Choices) {
        self.level = room.local_participant().audio_level().clamp(0., 1.);
        self.members = room
            .remote_participants()
            .into_values()
            .map(|p| {
                let id = p.identity().to_string();
                let gain = choices.gain(&id);
                let mut audible = false;
                for publication in p.track_publications().into_values() {
                    if let Some(RemoteTrack::Audio(track)) = publication.track() {
                        track.rtc_track().set_volume(gain);
                        audible |= !publication.is_muted();
                    }
                }
                let name = p.name();
                Member {
                    id,
                    name: if name.is_empty() { "Guest".into() } else { name },
                    speaking: audible && p.is_speaking(),
                    audible,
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

pub(super) async fn run(
    hub: Hub,
    code: String,
    mut choices: Choices,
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
        return direct::run(hub, request.room, grant, audio, choices, tx, rx).await;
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
    let mut devices = InUse::default();
    let _ = devices.follow(&audio, &state, &choices, true);
    let mut mic: Option<LocalAudioTrack> = None;
    if !choices.join_muted && !choices.push_to_talk {
        state.connected = true;
        handle_command(Command::Mic(true), &room, &audio, &mut mic, (&mut choices, &mut devices), &mut state, tx).await;
    }
    loop {
        state.connected = room.connection_state() == ConnectionState::Connected;
        state.reconnecting = room.connection_state() == ConnectionState::Reconnecting;
        state.mic = mic.as_ref().is_some_and(|track| !track.is_muted());
        state.participants(&room, &choices);
        tx.send_replace(state.clone());
        tokio::select! {
            biased;
            _ = tx.closed() => break,
            cmd = rx.recv() => {
                let Some(cmd) = cmd else { break };
                handle_command(cmd, &room, &audio, &mut mic, (&mut choices, &mut devices), &mut state, tx).await;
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
    (choices, devices): (&mut Choices, &mut InUse),
    state: &mut State,
    tx: &watch::Sender<State>,
) {
    let close = |mic: &Option<LocalAudioTrack>| {
        if let Some(track) = mic {
            track.mute();
        }
        let _ = audio.stop_recording();
    };
    match cmd {
        Command::Mic(true) | Command::Talk(true) => {
            if !state.connected {
                return;
            }
            state.warning = enable(room, audio, mic, tx).await.err().map(str::to_owned);
            if state.warning.is_some() {
                close(mic);
            }
        }
        Command::Mic(false) => {
            state.warning = None;
            close(mic);
        }
        Command::Talk(false) => {
            if let Some(track) = mic {
                track.mute();
                // WebRTC closes the device once everything is muted. Open it
                // again now, or the next press waits for that.
                let _ = audio.start_recording();
            }
        }
        Command::Refresh => {
            state.devices(audio);
            state.warning = devices.follow(audio, state, choices, false).err().map(str::to_owned);
        }
        Command::Choose(new) => {
            if new.push_to_talk != choices.push_to_talk {
                close(mic);
            }
            *choices = *new;
            if let Err(error) = devices.follow(audio, state, choices, false) {
                close(mic);
                state.warning = Some(error.into());
            }
        }
    }
}
