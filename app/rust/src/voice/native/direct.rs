//! Direct voice uses the same WebRTC device module as LiveKit. Hub calls run
//! outside the device loop so a blocked heartbeat cannot delay a mute.
use super::{Command, Hub, MIC_ERROR, Member, PlatformAudio, State};
use crate::{
    hub::Live,
    voice::protocol::{Signal, decode},
};
use couchmates_core::{
    api::{VoicePeers, VoicePeersRequest, VoiceSignalSend, VoiceTokenResponse},
    rules::VOICE_PEER_HEARTBEAT_SECS,
};
use futures_util::StreamExt;
use livekit::{
    rtc_engine::lk_runtime::LkRuntime,
    webrtc::{
        audio_stream::native::NativeAudioStream, peer_connection_factory::native::PeerConnectionFactoryExt, prelude::*,
    },
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU16, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::{mpsc, watch},
    time::{interval, timeout},
};

struct Meter {
    level: Arc<AtomicU16>,
    task: tokio::task::JoinHandle<()>,
}
impl Meter {
    fn new(track: RtcAudioTrack) -> Self {
        let mut stream = NativeAudioStream::new(track, 16000, 1);
        let level = Arc::new(AtomicU16::new(0));
        let sink = level.clone();
        let task = tokio::spawn(async move {
            while let Some(frame) = stream.next().await {
                let peak = frame.data.iter().map(|s| s.unsigned_abs()).max().unwrap_or_default();
                sink.fetch_max(peak, Relaxed);
            }
        });
        Self { level, task }
    }
    fn read(&self) -> f32 {
        self.level.swap(0, Relaxed) as f32 / 32768.
    }
}
impl Drop for Meter {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Peer {
    id: u64,
    name: String,
    pc: PeerConnection,
    channel: DataChannel,
    muted: Arc<AtomicBool>,
    announced: Option<bool>,
    remote_set: bool,
    ice: Vec<IceCandidate>,
    meter: Option<Meter>,
    started: Instant,
}

impl Drop for Peer {
    fn drop(&mut self) {
        self.channel.close();
        self.pc.close();
    }
}

type Outgoing = (String, &'static str, String);
struct Mesh {
    config: RtcConfiguration,
    mic: RtcAudioTrack,
    outgoing: mpsc::Sender<Outgoing>,
    peers: HashMap<String, Peer>,
    next: u64,
}

impl Mesh {
    async fn negotiate(&mut self, who: &str, name: &str, offer: Option<(u64, String)>) -> Option<()> {
        self.next += 1;
        let id = offer.as_ref().map_or(self.next, |v| v.0);
        let pc = LkRuntime::instance().pc_factory().create_peer_connection(self.config.clone()).ok()?;
        let channel =
            pc.create_data_channel("state", DataChannelInit { negotiated: true, id: 0, ..Default::default() }).ok()?;
        let muted = Arc::new(AtomicBool::new(true));
        let flag = muted.clone();
        channel.on_message(Some(Box::new(move |msg| {
            if !msg.binary
                && msg.data.len() < 4096
                && let Ok(data) = serde_json::from_slice::<Value>(msg.data)
                && let Some(m) = data["muted"].as_bool()
            {
                flag.store(m, Relaxed);
            }
        })));
        let sender = self.outgoing.clone();
        let target = who.to_owned();
        let (ice_tx, mut ice_rx) = mpsc::channel(64);
        pc.on_ice_candidate(Some(Box::new(move|ice|{
            let data=json!({"id":id,"candidate":ice.candidate(),"sdpMid":ice.sdp_mid(),"sdpMLineIndex":ice.sdp_mline_index()});
            let _=ice_tx.try_send(data.to_string());
        })));
        let mut peer = Peer {
            id,
            name: name.into(),
            pc,
            channel,
            muted,
            announced: None,
            remote_set: false,
            ice: Vec::new(),
            meter: None,
            started: Instant::now(),
        };
        peer.pc.add_track(MediaStreamTrack::Audio(self.mic.clone()), &["voice"]).ok()?;
        let local = if let Some((_, sdp)) = offer {
            peer.pc.set_remote_description(SessionDescription::parse(&sdp, SdpType::Offer).ok()?).await.ok()?;
            peer.remote_set = true;
            peer.pc.create_answer(Default::default()).await.ok()?
        } else {
            peer.pc.create_offer(Default::default()).await.ok()?
        };
        let kind = if peer.remote_set { "answer" } else { "offer" };
        let data = json!({"id":id,"type":kind,"sdp":local.to_string()});
        peer.pc.set_local_description(local).await.ok()?;
        sender.try_send((who.into(), kind, data.to_string())).ok()?;
        // Never send trickled ICE ahead of the SDP it belongs to.
        tokio::spawn(async move {
            while let Some(data) = ice_rx.recv().await {
                if sender.send((target.clone(), "ice", data)).await.is_err() {
                    break;
                }
            }
        });
        self.peers.insert(who.into(), peer);
        Some(())
    }

    async fn signal(&mut self, who: &str, name: &str, event: Signal) -> Option<()> {
        match event {
            Signal::Left => {
                self.peers.remove(who);
            }
            Signal::Start => {
                if self.peers.get(who).is_some_and(|p| p.started.elapsed() < Duration::from_secs(2)) {
                    return Some(());
                }
                self.negotiate(who, name, None).await?;
            }
            Signal::Offer(id, sdp) => self.negotiate(who, name, Some((id, sdp))).await?,
            Signal::Answer(id, sdp) => {
                let p = self.peers.get_mut(who).filter(|p| p.id == id && !p.remote_set)?;
                p.pc.set_remote_description(SessionDescription::parse(&sdp, SdpType::Answer).ok()?).await.ok()?;
                p.remote_set = true;
                for ice in p.ice.drain(..) {
                    let _ = p.pc.add_ice_candidate(ice).await;
                }
            }
            Signal::Ice(data) => {
                let p = self.peers.get_mut(who).filter(|p| p.id == data.id)?;
                let ice = IceCandidate::parse(&data.sdp_mid, data.sdp_m_line_index, &data.candidate).ok()?;
                if p.remote_set {
                    let _ = p.pc.add_ice_candidate(ice).await;
                } else if p.ice.len() < 64 {
                    p.ice.push(ice);
                }
            }
        }
        Some(())
    }

    fn update(&mut self, state: &mut State, silenced: &HashSet<String>) {
        state.members.clear();
        for (id, p) in &mut self.peers {
            if p.channel.state() == DataChannelState::Open
                && p.announced != Some(state.mic)
                && p.channel.send(json!({"muted":!state.mic}).to_string().as_bytes(), false).is_ok()
            {
                p.announced = Some(state.mic);
            }
            let silent = silenced.contains(id);
            for rx in p.pc.receivers() {
                if let Some(MediaStreamTrack::Audio(track)) = rx.track() {
                    if track.enabled() == silent {
                        track.set_enabled(!silent);
                    }
                    p.meter.get_or_insert_with(|| Meter::new(track));
                }
            }
            let audible = p.pc.connection_state() == PeerConnectionState::Connected && !p.muted.load(Relaxed);
            let speaking = p.meter.as_ref().is_some_and(|m| m.read() > 0.02) && audible;
            state.members.push(Member { id: id.clone(), name: p.name.clone(), speaking, audible, silenced: silent });
        }
        state.members.sort_by(|a, b| a.id.cmp(&b.id));
    }
}

async fn registry(
    hub: Hub,
    room: String,
    tx: mpsc::Sender<Result<VoicePeers, String>>,
    mut outgoing: mpsc::Receiver<Outgoing>,
) {
    let mut pulse = interval(Duration::from_secs(VOICE_PEER_HEARTBEAT_SECS as u64));
    let request = VoicePeersRequest { room: room.clone(), leaving: false };
    loop {
        tokio::select! {
            _=tx.closed()=>break,
            _=pulse.tick()=>{if tx.send(hub.voice_peers(&request).await).await.is_err(){break;}}
            message=outgoing.recv()=>{
                let Some((to,kind,data))=message else{break};
                let _=hub.voice_signal(&VoiceSignalSend{room:room.clone(),to,kind:kind.into(),data}).await;
            }
        }
    }
}

pub(super) async fn run(
    hub: Hub,
    code: String,
    grant: VoiceTokenResponse,
    audio: PlatformAudio,
    tx: &watch::Sender<State>,
    mut rx: mpsc::UnboundedReceiver<Command>,
) -> Result<(), String> {
    let me = grant.identity.as_deref().ok_or("Missing device identity.")?;
    let runtime = LkRuntime::instance();
    let factory = runtime.pc_factory();
    factory.set_adm_recording_enabled(false);
    let mic = factory.create_device_audio_track("microphone");
    mic.set_enabled(false);
    let meter = Meter::new(mic.clone());
    let mut config = RtcConfiguration::default();
    config.ice_servers = grant
        .ice_servers
        .into_iter()
        .map(|server| IceServer {
            urls: server.urls,
            username: server.username.unwrap_or_default(),
            password: server.credential.unwrap_or_default(),
        })
        .collect();
    let (outgoing, signals) = mpsc::channel(256);
    let mut mesh = Mesh { config, mic, outgoing, peers: HashMap::new(), next: 0 };
    let (feed, mut live) = mpsc::channel(128);
    let socket = hub.clone();
    tokio::spawn(async move {
        socket.live_chat(feed, || {}).await;
    });
    let (peers, mut roster) = mpsc::channel(2);
    let mut registration = None;
    let mut initial = Some((peers, signals));
    let mut state = State::default();
    state.devices(&audio);
    let mut silenced = HashSet::new();
    // Losing signaling can leave peer connections carrying audio. Stop both
    // transmission and capture until the user explicitly unmutes again.
    let mute = |mesh: &Mesh, state: &mut State| {
        mesh.mic.set_enabled(false);
        state.mic = false;
        state.level = 0.;
        let _ = audio.stop_recording();
        factory.set_adm_recording_enabled(false);
    };
    let mut tick = interval(Duration::from_millis(150));
    let result = loop {
        tokio::select! {
            biased;
            _=tx.closed()=>break Ok(()),
            cmd=rx.recv()=>{
                let Some(cmd)=cmd else{break Ok(())};
                state.warning=None;
                match cmd {
                    Command::Mic(enabled)=>{
                        let on=enabled && state.connected;
                        mesh.mic.set_enabled(false);
                        factory.set_adm_recording_enabled(on);
                        state.mic=on && audio.start_recording().is_ok();
                        if on && !state.mic{state.warning=Some(MIC_ERROR.into());}
                        if !state.mic {mute(&mesh,&mut state);}
                        mesh.mic.set_enabled(state.mic);
                    }
                    Command::Refresh=>state.devices(&audio),
                    Command::Silence(id,true)=>{silenced.insert(id);}
                    Command::Silence(id,false)=>{silenced.remove(&id);}
                    Command::Input(id)=>{
                        if audio.switch_recording_device(&livekit::RecordingDeviceId::from_unchecked_guid(&id)).is_ok(){state.input=Some(id);}
                        else{state.warning=Some(MIC_ERROR.into());mute(&mesh,&mut state);}
                    }
                    Command::Output(id)=>{
                        if audio.switch_playout_device(&livekit::PlayoutDeviceId::from_unchecked_guid(&id)).is_ok(){state.output=Some(id);}
                        else{state.warning=Some("Couldn’t change speakers.".into());}
                    }
                }
            }
            _=tick.tick()=>{
                state.level=meter.read();
                mesh.update(&mut state,&silenced);
                tx.send_replace(state.clone());
            }
            event=live.recv()=>match event{
                Some(Live::Connected)=>{
                    state.reconnecting=false;
                    if let Some((sender,receiver))=initial.take(){registration=Some(tokio::spawn(registry(hub.clone(),code.clone(),sender,receiver)));}
                    else{state.connected=true;}
                }
                Some(Live::Offline)=>{
                    if state.mic {
                        mute(&mesh,&mut state);
                        state.warning=Some("Voice interrupted. Unmute to resume after reconnecting.".into());
                    }
                    state.reconnecting=true;
                    state.connected=false;
                    tx.send_replace(state.clone());
                }
                Some(Live::Event(event))=>{
                    if let Some(s)=event.voice && let Some(signal)=decode(&s,&grant.room,me){
                        let _=mesh.signal(&s.from,&s.name,signal).await;
                    }
                }
                None=>break Err("Direct voice disconnected.".into()),
            },
            update=roster.recv()=>{
                let Some(Ok(list))=update else{break Err("Couldn’t refresh direct voice. Join again.".into())};
                if list.identity!=me{break Err("Voice identity changed.".into());}
                state.connected = !state.reconnecting;
                mesh.peers.retain(|id,_|list.peers.iter().any(|p|p.identity==*id));
                for p in list.peers{
                    if p.identity==me || mesh.peers.get(&p.identity).is_some_and(|peer|peer.pc.connection_state()==PeerConnectionState::Connected||peer.started.elapsed()<Duration::from_secs(12)){continue;}
                    if me<p.identity.as_str(){let _=mesh.negotiate(&p.identity,&p.name,None).await;}
                    else{let _=mesh.outgoing.try_send((p.identity,"hello",String::new()));}
                }
            }
        }
    };
    mute(&mesh, &mut state);
    drop(mesh);
    if let Some(worker) = registration {
        worker.abort();
        let _ =
            timeout(Duration::from_secs(2), hub.voice_peers(&VoicePeersRequest { room: code, leaving: true })).await;
    }
    result
}
