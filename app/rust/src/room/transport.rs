//! Open Watch Party v1. Only the worker owns the resume token and WebSocket.
use eframe::egui::Context;
use futures_util::{SinkExt, StreamExt, stream::FuturesUnordered};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::{
    net::TcpStream,
    sync::mpsc,
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};
use url::Url;

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
const OFFLINE: &str = "Couldn't reach the watch party relay.";
pub(super) const RELAYS: [(&str, &str); 3] = [
    ("2345678", "wss://na.relay.openwatch.party/v1/ws"),
    ("9ABCDEF", "wss://eu.relay.openwatch.party/v1/ws"),
    ("GHJKMNP", "wss://asia.relay.openwatch.party/v1/ws"),
];

fn endpoints(base: Option<&str>, code: Option<&str>) -> Result<Vec<String>, &'static str> {
    if let Some(base) = base.map(str::trim).filter(|s| !s.is_empty()) {
        let invalid = "Check your Hub's watch party relay address.";
        let mut url = Url::parse(base).map_err(|_| invalid)?;
        if !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || !url.has_host()
        {
            return Err(invalid);
        }
        let scheme = match url.scheme() {
            "http" => "ws",
            "https" => "wss",
            _ => return Err(invalid),
        };
        url.set_scheme(scheme).map_err(|_| invalid)?;
        url.set_path(&format!("{}/v1/ws", url.path().trim_end_matches('/')));
        return Ok(vec![url.into()]);
    }
    Ok(super::discovery::route(code))
}

#[derive(Clone, Copy)]
pub(super) struct Clock {
    at: Instant,
    server: u64,
    rtt: u64,
}
impl Clock {
    pub fn now(self) -> u64 {
        self.server.saturating_add(self.at.elapsed().as_millis() as u64)
    }
    fn sample(sent: Instant, pong: &Value) -> Option<Self> {
        let rtt = sent.elapsed().as_millis() as u64;
        let server = pong["serverTime"].as_u64()?.checked_add(rtt / 2)?;
        (rtt <= 1000).then(|| Self { at: Instant::now(), server, rtt })
    }
}

async fn send(socket: &mut Socket, msg: Value) -> Result<(), ()> {
    timeout(Duration::from_secs(5), socket.send(Message::Text(msg.to_string().into())))
        .await
        .map_err(|_| ())?
        .map_err(|_| ())
}

async fn probe(url: &str) -> Option<(Socket, Clock)> {
    let config = WebSocketConfig::default().max_message_size(Some(65536)).max_frame_size(Some(65536));
    let (mut socket, _) = connect_async_with_config(url, Some(config), true).await.ok()?;
    let sent = Instant::now();
    send(&mut socket, json!({"type":"ping","id":1})).await.ok()?;
    while let Some(Ok(msg)) = socket.next().await {
        if let Message::Text(text) = msg {
            let pong: Value = serde_json::from_str(&text).ok()?;
            if pong["type"] == "pong" && pong["id"] == 1 {
                return Some((socket, Clock::sample(sent, &pong)?));
            }
        }
    }
    None
}

async fn race(urls: &[String]) -> Option<(String, Socket, Clock)> {
    let mut probes: FuturesUnordered<_> = urls
        .iter()
        .map(|url| async move {
            let (socket, clock) = probe(url).await?;
            Some((url.clone(), socket, clock))
        })
        .collect();
    while let Some(reply) = probes.next().await {
        if reply.is_some() {
            return reply;
        }
    }
    None
}

pub(super) enum Event {
    Message(Value, Clock),
    ClockUpdate(Clock),
    Reconnecting,
    Failed(&'static str),
}
pub(super) struct Link {
    pub commands: mpsc::Sender<Value>,
    pub events: mpsc::Receiver<Event>,
}

pub(super) fn error(code: &Value) -> &'static str {
    match code.as_str() {
        Some("room_not_found") => "Room not found. Check the code.",
        Some("room_full") => "This room is full.",
        Some("room_locked") => "The host locked this room.",
        Some("forbidden") => "Only the host can do that.",
        Some("rate_limited") => "Too many changes. Try again in a moment.",
        Some("resume_failed") => "Your room membership expired. Join again.",
        Some("client_blocked") => "This relay doesn't accept this client.",
        _ => "The relay couldn't complete that action.",
    }
}

struct Worker {
    ctx: Context,
    commands: mpsc::Receiver<Value>,
    events: mpsc::Sender<Event>,
    resume: Option<Value>,
    connected: bool,
    public: bool,
}

enum DropReason {
    Network,
    Final(&'static str),
    Full,
    Missing,
}
impl Worker {
    async fn post(&self, event: Event) -> Result<(), ()> {
        self.events.send(event).await.map_err(|_| ())?;
        self.ctx.request_repaint();
        Ok(())
    }

    // A resume is always pinned to the original WebSocket endpoint.
    async fn session(&mut self, mut socket: Socket, clock: Clock, hello: &Value) -> Result<(), DropReason> {
        send(&mut socket, self.resume.as_ref().unwrap_or(hello).clone()).await.map_err(|_| DropReason::Network)?;
        let mut samples = vec![clock];
        let mut best = clock;
        let mut ping = 1_u64;
        let mut sent = Instant::now();
        let mut last = sent;
        self.connected = false;
        loop {
            let interval = if ping < 3 { 500 } else { 5000 };
            tokio::select! {
                _=self.events.closed()=>{
                    let _=send(&mut socket,json!({"type":"leave"})).await;
                    return Ok(());
                }
                _=sleep(Duration::from_millis(interval).saturating_sub(sent.elapsed()))=>{
                    if last.elapsed()>=Duration::from_secs(15) || (!self.connected && clock.at.elapsed()>=Duration::from_secs(10)){return Err(DropReason::Network)}
                    ping+=1;
                    sent=Instant::now();
                    send(&mut socket,json!({"type":"ping","id":ping})).await.map_err(|_|DropReason::Network)?;
                }
                command=self.commands.recv(),if self.connected=>{
                    let Some(mut msg)=command else {
                        let _=send(&mut socket,json!({"type":"leave"})).await;
                        return Ok(())
                    };
                    if msg["type"]=="status"{msg["rttMs"]=best.rtt.into();}
                    send(&mut socket,msg).await.map_err(|_|DropReason::Network)?;
                }
                incoming=socket.next()=>{
                    let Some(Ok(msg))=incoming else {return Err(DropReason::Network)};
                    if matches!(&msg,Message::Close(Some(frame)) if u16::from(frame.code)==4000){
                        return Err(DropReason::Final("The room was resumed on another connection."));
                    }
                    let Message::Text(text)=msg else {continue};
                    let Ok(mut value)=serde_json::from_str::<Value>(&text) else {continue};
                    last=Instant::now();
                    match value["type"].as_str(){
                        Some("pong") if value["id"]==ping=>{
                            if let Some(sample)=Clock::sample(sent,&value){
                                if sample.now().abs_diff(best.now())>100+(best.rtt+sample.rtt)/2 { samples.clear(); }
                                if samples.len()==8{samples.remove(0);}
                                samples.push(sample);
                                best = *samples.iter().min_by_key(|c|c.rtt).unwrap();
                                if self.connected{self.post(Event::ClockUpdate(best)).await.map_err(|_|DropReason::Network)?;}
                            }
                        }
                        Some("joined") if !self.connected=>{
                            let request=self.resume.as_ref().unwrap_or(hello);
                            if request.get("code").is_some_and(|code|code!=&value["code"])||request.get("peerId").is_some_and(|peer|peer!=&value["you"]["peerId"]) {return Err(DropReason::Network)}
                            if !value["you"]["peerId"].is_string() || !value["you"]["token"].is_string() || value["room"]["code"]!=value["code"] { return Err(DropReason::Network); }
                            let code=value["code"].as_str().filter(|s|super::normalize(s).as_deref()==Some(*s)).ok_or(DropReason::Network)?;
                            self.resume=Some(json!({"type":"resume","code":code,"peerId":value["you"]["peerId"],"token":value["you"]["token"]}));
                            value["you"]["token"]=Value::Null;
                            if self.public {tokio::spawn(super::discovery::refresh(false));}
                            self.connected=true;
                        }
                        Some("closed")=>return Err(DropReason::Final("The room closed.")),
                        Some("error") if !self.connected=>{
                            let reason=match value["code"].as_str(){
                                Some("client_blocked"|"resume_failed")=>DropReason::Final(error(&value["code"])),
                                _ if self.resume.is_some()=>DropReason::Network,
                                Some("relay_full") if hello["type"]=="create"=>DropReason::Full,
                                Some("room_not_found")=>DropReason::Missing,
                                _=>DropReason::Final(error(&value["code"])),
                            };
                            return Err(reason)
                        }
                        Some("room") if self.connected && value["code"]==self.resume.as_ref().unwrap()["code"]=>{},
                        Some("error") if self.connected=>{},
                        _=>continue,
                    }
                    self.post(Event::Message(value,best)).await.map_err(|_|DropReason::Network)?;
                }
            }
        }
    }

    async fn run(&mut self, mut urls: Vec<String>, hello: Value) -> Result<(), &'static str> {
        let mut deadline = None;
        let mut backoff = 500u64;
        let mut refreshed = false;
        loop {
            if urls.is_empty() {
                if self.public && !refreshed {
                    super::discovery::refresh(true).await;
                    refreshed = true;
                    urls = super::discovery::route(hello["code"].as_str());
                }
                if urls.is_empty() {
                    return Err("No relay serves that room code.");
                }
            }
            let opened = tokio::select! {
                _=self.events.closed()=>return Ok(()),
                result=timeout(Duration::from_secs(8),race(&urls))=>result.ok().flatten(),
            };
            if let Some((url, socket, clock)) = opened {
                while self.commands.try_recv().is_ok() {}
                self.connected = false;
                match self.session(socket, clock, &hello).await {
                    Ok(()) => return Ok(()),
                    Err(DropReason::Final(reason)) => return Err(reason),
                    Err(DropReason::Full) => {
                        urls.retain(|u| u != &url);
                        if urls.is_empty() {
                            return Err("The watch party relays are full.");
                        }
                        continue;
                    }
                    Err(DropReason::Missing) => {
                        if self.public && !refreshed {
                            refreshed = true;
                            super::discovery::refresh(true).await;
                            urls = super::discovery::route(hello["code"].as_str());
                            if !urls.is_empty() && !urls.contains(&url) {
                                continue;
                            }
                        }
                        return Err("Room not found. Check the code.");
                    }
                    Err(DropReason::Network) if self.resume.is_none() => return Err(OFFLINE),
                    Err(DropReason::Network) => {}
                }
                urls = vec![url];
                if self.connected {
                    deadline = Some(Instant::now() + Duration::from_secs(300));
                    backoff = 500;
                    self.post(Event::Reconnecting).await.map_err(|_| OFFLINE)?;
                }
            } else if self.resume.is_none() {
                return Err(OFFLINE);
            }
            let end = deadline.ok_or(OFFLINE)?;
            // Spread retry bursts after a relay restart. No security property depends on the jitter.
            let jitter =
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().subsec_nanos()
                    as u64;
            let wait = Duration::from_millis(backoff / 2 + jitter % (backoff / 2));
            tokio::select! {
                _=self.events.closed()=>return Ok(()),
                _=sleep(wait.min(end.saturating_duration_since(Instant::now())))=>{},
            }
            if Instant::now() >= end {
                return Err(OFFLINE);
            }
            backoff = (2 * backoff).min(8000);
        }
    }
}

pub(super) fn connect(
    ctx: Context,
    base: Option<&str>,
    name: &str,
    code: Option<String>,
) -> Result<Link, &'static str> {
    let urls = endpoints(base, code.as_deref())?;
    let (commands, inbox) = mpsc::channel(32);
    let (sender, events) = mpsc::channel(32);
    let mut worker = Worker {
        ctx,
        commands: inbox,
        events: sender,
        resume: None,
        public: base.is_none_or(|s| s.trim().is_empty()),
        connected: false,
    };
    let mut hello = json!({"type":"create","client":concat!("Couchmates/",env!("CARGO_PKG_VERSION")),"name":name});
    if let Some(code) = code {
        hello["type"] = "join".into();
        hello["code"] = code.into();
    }
    tokio::spawn(async move {
        if let Err(message) = worker.run(urls, hello).await {
            let _ = worker.post(Event::Failed(message)).await;
        }
    });
    Ok(Link { commands, events })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routes_codes_and_custom_bases() {
        assert_eq!(endpoints(None, Some("K7MQ2X")).unwrap(), [RELAYS[2].1]);
        assert_eq!(endpoints(Some("https://relay.example/site/"), None).unwrap(), ["wss://relay.example/site/v1/ws"]);
        assert!(endpoints(Some("https://secret@relay.example"), None).is_err());
    }

    #[tokio::test]
    async fn relay_round_trip() {
        use tokio::net::TcpListener;
        async fn read(socket: &mut WebSocketStream<TcpStream>) -> Value {
            let text = socket.next().await.unwrap().unwrap().into_text().unwrap();
            serde_json::from_str(&text).unwrap()
        }
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (ack, received) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            assert_eq!(read(&mut ws).await["type"], "ping");
            ws.send(Message::Text(json!({"type":"pong","id":1,"serverTime":125}).to_string().into())).await.unwrap();
            let hello = read(&mut ws).await;
            assert_eq!(hello["type"], "join");
            assert_eq!(hello["code"], "K7MQ2X");
            ws.send(Message::Text(json!({"type":"joined","code":"K7MQ2X","you":{"peerId":"p1","token":"secret"},"room":{"epoch":0,"code":"K7MQ2X","rev":1},"media":null}).to_string().into())).await.unwrap();
            assert_eq!(read(&mut ws).await["type"], "status");
            ack.send(()).unwrap();
            assert_eq!(read(&mut ws).await["type"], "leave");
        });
        let mut link = connect(Context::default(), Some(&base), "Viewer", Some("K7MQ2X".into())).unwrap();
        let Some(Event::Message(msg, _)) = timeout(Duration::from_secs(3), link.events.recv()).await.unwrap() else {
            panic!("join failed")
        };
        assert!(msg["you"]["token"].is_null());
        link.commands.send(json!({"type":"status","epoch":0,"player":"idle","match":null,"offsetMs":0})).await.unwrap();
        timeout(Duration::from_secs(3), received).await.unwrap().unwrap();
        drop(link);
        timeout(Duration::from_secs(3), server).await.unwrap().unwrap();
    }
}
