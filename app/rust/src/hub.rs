//! Session-scoped HTTP client. Only fixed Hub endpoints receive the device token.
//! In particular, catalog, poster and playback URLs must use their own client.
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use couchmates_core::api::*;
use futures_util::{SinkExt, StreamExt};
use reqwest::{
    Client, Method, RequestBuilder,
    header::{ACCEPT, AUTHORIZATION, HeaderValue},
};
use serde::de::DeserializeOwned;
use tokio::{
    sync::mpsc,
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{Message, client::IntoClientRequest, protocol::WebSocketConfig},
};
use url::Url;

#[cfg(any(windows, test))]
mod session;

const SIGNED_OUT: &str = "This device was signed out. Sign in again.";
const INVALID_ADDRESS: &str = "Enter a Hub address without credentials, a query or a fragment.";
const OFFLINE: &str = "Couldn't reach the Hub. Check the address and your connection.";
const BAD_REPLY: &str = "The Hub sent an unreadable response.";
const MAX_JSON_BYTES: usize = 8 * 1024 * 1024;
const MAX_PHOTO_BYTES: usize = 1024 * 1024;

pub(crate) fn hub_address(address: &str) -> Result<Url, String> {
    let text = address.trim();
    if text.is_empty() || text.starts_with('/') || text.contains('\\') || text.chars().any(char::is_control) {
        return Err(INVALID_ADDRESS.into());
    }
    let mut base = if text.contains("://") { Url::parse(text) } else { Url::parse(&format!("https://{text}")) }
        .map_err(|_| INVALID_ADDRESS)?;
    if !matches!(base.scheme(), "https" | "http")
        || !base.has_host()
        || !base.username().is_empty()
        || base.password().is_some()
        || base.query().is_some()
        || base.fragment().is_some()
    {
        return Err(INVALID_ADDRESS.into());
    }
    // A trailing slash keeps a reverse proxy prefix when joining relative paths.
    if !base.path().ends_with('/') {
        base.path_segments_mut().map_err(|_| INVALID_ADDRESS)?.push("");
    }
    Ok(base)
}

fn endpoint(base: &Url, path: &str) -> Url {
    base.join(path.trim_start_matches('/')).expect("fixed Hub API path")
}

async fn send<T: DeserializeOwned>(session: Option<&Hub>, request: RequestBuilder) -> Result<T, String> {
    let mut response = request.header(ACCEPT, "application/json").send().await.map_err(|_| OFFLINE)?;
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED
        && let Some(session) = session
    {
        session.authorization.lock().expect("session lock").take();
        return Err(SIGNED_OUT.into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| OFFLINE)? {
        if chunk.len() > MAX_JSON_BYTES - body.len() {
            return Err(BAD_REPLY.into());
        }
        body.extend_from_slice(&chunk);
    }
    if !status.is_success() {
        // Only the contract's display message is suitable for the UI, never a raw body or URL.
        return Err(serde_json::from_slice::<ErrorResponse>(&body)
            .ok()
            .map(|reply| reply.error)
            .filter(|s| !s.trim().is_empty() && s.len() <= 512 && !s.chars().any(char::is_control))
            .unwrap_or_else(|| format!("The Hub answered with an error ({}).", status.as_u16())));
    }
    serde_json::from_slice(&body).map_err(|_| BAD_REPLY.into())
}

#[derive(Clone)]
pub struct Hub {
    client: Client,
    base: Url,
    authorization: Arc<Mutex<Option<HeaderValue>>>,
}

// Bind each JSON POST to its shared request and response types at compile time.
macro_rules! post_endpoints {
    ($($method:ident : $path:ident ($body:ty) -> $response:ty;)+) => {
        $(
            pub async fn $method(&self, body: &$body) -> Result<$response, String> {
                send(Some(self),self.request(Method::POST, paths::$path, &[])?.json(body)).await
            }
        )+
    }
}

pub(crate) enum Live {
    Connected,
    Offline,
    Event(Box<ChatEvent>),
}

impl Hub {
    /// This loop is owned by the UI session. Dropping the event receiver
    /// cancels an active socket, a handshake, or a reconnect delay.
    pub(crate) async fn live_chat(&self, tx: mpsc::Sender<Live>, wake: impl Fn()) {
        let worker = async {
            let mut retry = 2;
            while !self.revoked() {
                let started = std::time::Instant::now();
                self.stream_events(&tx, &wake).await;
                if tx.send(Live::Offline).await.is_err() {
                    break;
                }
                wake();
                if started.elapsed() >= Duration::from_secs(60) {
                    retry = 2;
                }
                sleep(Duration::from_secs(retry)).await;
                retry = (retry * 2).min(60);
            }
        };
        tokio::select! { _=tx.closed()=>{},_=worker=>{} }
    }

    async fn stream_events(&self, tx: &mpsc::Sender<Live>, wake: &impl Fn()) -> Option<()> {
        let mut url = endpoint(&self.base, paths::CHAT_LIVE);
        let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
        url.set_scheme(scheme).ok()?;
        let mut request = url.as_str().into_client_request().ok()?;
        let header = self.authorization.lock().expect("session lock").clone()?;
        request.headers_mut().insert(AUTHORIZATION, header);
        let config = WebSocketConfig::default().max_frame_size(Some(256 * 1024)).max_message_size(Some(256 * 1024));
        let (mut socket, _) = timeout(Duration::from_secs(10), connect_async_with_config(request, Some(config), true))
            .await
            .ok()?
            .ok()?;
        tx.send(Live::Connected).await.ok()?;
        wake();
        let mut ping = tokio::time::interval(Duration::from_secs(30));
        ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut awaiting_pong = false;
        while !self.revoked() {
            let reply = tokio::select! {
                _=ping.tick()=>{
                    if awaiting_pong {break;}
                    awaiting_pong=true;
                    "ping"
                }
                frame=socket.next()=>match frame?.ok()? {
                    Message::Close(_)=>break,
                    Message::Text(text)=>match text.as_str(){
                        "ping"=>"pong",
                        "pong"=>{awaiting_pong=false;continue;}
                        json=>{
                            if let Ok(event)=serde_json::from_str::<ChatEvent>(json) {
                                tx.send(Live::Event(Box::new(event))).await.ok()?;
                                wake();
                            }
                            continue;
                        }
                    },
                    _=>continue,
                }
            };
            timeout(Duration::from_secs(5), socket.send(Message::Text(reply.into()))).await.ok()?.ok()?;
        }
        Some(())
    }

    pub fn revoked(&self) -> bool {
        self.authorization.lock().expect("session lock").is_none()
    }

    pub async fn login(address: &str, username: &str, password: &str) -> Result<Self, String> {
        let base = hub_address(address)?;
        let client = Self::session_client()?;
        let request = LoginRequest {
            username: username.trim().to_owned(),
            password: password.to_owned(),
            device_name: Some(format!("Couchmates Desktop ({})", std::env::consts::OS)),
        };
        let login: LoginResponse = send(None, client.post(endpoint(&base, paths::LOGIN)).json(&request)).await?;
        Self::authorized(client, base, &login.token)
    }

    fn session_client() -> Result<Client, String> {
        Client::builder()
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| OFFLINE.to_owned())
    }

    fn authorized(client: Client, base: Url, token: &str) -> Result<Self, String> {
        if token.trim().is_empty() {
            return Err(BAD_REPLY.into());
        }
        let mut header = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| BAD_REPLY)?;
        header.set_sensitive(true);
        Ok(Self { client, base, authorization: Arc::new(Mutex::new(Some(header))) })
    }

    /// The Hub's name on the network, as in its address.
    pub fn host(&self) -> &str {
        self.base.host_str().unwrap_or_default()
    }

    fn request(&self, method: Method, path: &str, query: &[(&str, &str)]) -> Result<RequestBuilder, String> {
        let header = self.authorization.lock().expect("session lock").clone().ok_or(SIGNED_OUT)?;
        let mut url = endpoint(&self.base, path);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query.iter().copied());
        }
        Ok(self.client.request(method, url).header(AUTHORIZATION, header))
    }

    pub async fn logout(&self) -> Result<(), String> {
        // Invalidate all clones immediately, including when the Hub is offline.
        let Some(header) = self.authorization.lock().expect("session lock").take() else {
            return Ok(());
        };
        let _: OkResponse =
            send(None, self.client.post(endpoint(&self.base, paths::LOGOUT)).header(AUTHORIZATION, header)).await?;
        Ok(())
    }

    pub async fn config(&self) -> Result<AppConfig, String> {
        send(Some(self), self.request(Method::GET, paths::CONFIG, &[])?).await
    }

    pub async fn profile(&self) -> Result<Profile, String> {
        send(Some(self), self.request(Method::GET, paths::PROFILE, &[])?).await
    }

    pub async fn remove_photo(&self) -> Result<Profile, String> {
        send(Some(self), self.request(Method::POST, paths::PROFILE_PHOTO_REMOVE, &[])?).await
    }

    /// A profile picture, from the path the Hub gives with a user.
    pub async fn photo(&self, path: &str) -> Option<Vec<u8>> {
        if !path.starts_with(paths::PHOTOS) || path.contains("..") {
            return None;
        }
        let mut response = self.request(Method::GET, path, &[]).ok()?.send().await.ok()?.error_for_status().ok()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.ok()? {
            if chunk.len() > MAX_PHOTO_BYTES - bytes.len() {
                return None;
            }
            bytes.extend_from_slice(&chunk);
        }
        Some(bytes)
    }

    pub async fn requests(&self) -> Result<MediaRequests, String> {
        send(Some(self), self.request(Method::GET, paths::REQUESTS, &[])?).await
    }

    pub async fn trackers(&self) -> Result<TrackersResponse, String> {
        send(Some(self), self.request(Method::GET, paths::TRACKERS, &[])?).await
    }

    pub async fn update(&self, platform: &str, version: &str) -> Result<UpdateInfo, String> {
        send(Some(self), self.request(Method::GET, paths::UPDATE, &[("platform", platform), ("version", version)])?)
            .await
    }

    pub async fn file_tracks(&self, key: &str) -> Result<FileTracks, String> {
        send(Some(self), self.request(Method::GET, paths::TRACKS, &[("key", key)])?).await
    }

    pub async fn credits(&self, kind: &str, tmdb: Option<u64>, imdb: Option<&str>) -> Result<Credits, String> {
        let tmdb = tmdb.map(|n| n.to_string());
        let mut query = vec![("type", kind)];
        if let Some(id) = tmdb.as_deref() {
            query.push(("tmdb", id));
        }
        if let Some(id) = imdb {
            query.push(("imdb", id));
        }
        send(Some(self), self.request(Method::GET, paths::CREDITS, &query)?).await
    }

    pub async fn chat_channels(&self) -> Result<ChatOverview, String> {
        send(Some(self), self.request(Method::GET, paths::CHAT, &[])?).await
    }

    pub async fn chat_messages(
        &self,
        channel: &str,
        before: Option<i64>,
        after: Option<i64>,
    ) -> Result<ChatMessages, String> {
        let before = before.map(|n| n.to_string());
        let after = after.map(|n| n.to_string());
        let mut query = vec![("channel", channel)];
        if let Some(id) = before.as_deref() {
            query.push(("before", id));
        }
        if let Some(id) = after.as_deref() {
            query.push(("after", id));
        }
        send(Some(self), self.request(Method::GET, paths::CHAT_MESSAGES, &query)?).await
    }

    post_endpoints! {
        voice_token: VOICE_TOKEN(VoiceTokenRequest) -> VoiceTokenResponse;
        voice_peers: VOICE_PEERS(VoicePeersRequest) -> VoicePeers;
        voice_signal: VOICE_SIGNAL(VoiceSignalSend) -> OkResponse;
        change_password: PASSWORD(PasswordChangeRequest) -> OkResponse;
        update_download: UPDATE_DOWNLOAD(UpdateDownloadRequest) -> UpdateDownload;
        tracker_link: TRACKERS_LINK(TrackerRequest) -> TrackerLinkStart;
        tracker_poll: TRACKERS_POLL(TrackerRequest) -> TrackerLinkPoll;
        tracker_unlink: TRACKERS_UNLINK(TrackerRequest) -> OkResponse;
        scrobble: SCROBBLE(ScrobbleRequest) -> OkResponse;
        rename: PROFILE(ProfileUpdate) -> Profile;
        sign_out_device: DEVICE_SIGN_OUT(DeviceSignOut) -> OkResponse;
        upload_photo: PROFILE_PHOTO(ProfilePhotoUpload) -> Profile;
        presence: PRESENCE(PresenceUpdate) -> Activity;
        ask_to_join: JOIN_REQUESTS(JoinRequestCreate) -> Activity;
        answer_join_request: JOIN_REQUESTS_ANSWER(JoinRequestAnswer) -> Activity;
        cancel_join_request: JOIN_REQUESTS_CANCEL(JoinRequestCancel) -> Activity;
        save_file_tracks: TRACKS(FileTracksUpload) -> OkResponse;
        send_chat: CHAT_SEND(ChatSend) -> ChatMessage;
        mark_chat_read: CHAT_READ(ChatRead) -> OkResponse;
        delete_chat: CHAT_DELETE(ChatDelete) -> OkResponse;
        mute_chat: CHAT_MUTE(ChatMute) -> OkResponse;
        ask_for_title: REQUESTS(MediaRequestCreate) -> MediaRequest;
        ask_for_episodes: REQUESTS_EPISODES(MediaRequestEpisodes) -> MediaRequests;
        withdraw_request: REQUESTS_CANCEL(MediaRequestCancel) -> OkResponse;
        search_subtitles: SUBTITLES_SEARCH(SubtitleSearchRequest) -> SubtitleSearch;
        download_subtitle: SUBTITLES_DOWNLOAD(SubtitleDownloadRequest) -> SubtitleDownload;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread,
    };

    #[test]
    fn defaults_to_tls_and_preserves_subdirectory() {
        let base = hub_address(" hub.example/media%20room ").unwrap();
        assert_eq!(endpoint(&base, paths::LOGIN).as_str(), "https://hub.example/media%20room/api/app/login");
        for invalid in ["", "ftp://hub", "https://user:pass@hub", "https://hub?key=secret", "hub#fragment", "/path"] {
            assert!(hub_address(invalid).is_err(), "{invalid}");
        }
    }

    struct Exchange {
        target: &'static str,
        status: &'static str,
        body: &'static str,
    }

    // One connection per request. Reuse the contract fixtures instead of duplicating
    // the Hub schema or requiring any real account, worker or catalog.
    fn mock(replies: Vec<Exchange>) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/prefix/", listener.local_addr().unwrap());
        let handle = thread::spawn(move || {
            for reply in replies {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = BufReader::new(&stream);
                let mut lines = (&mut reader).lines().map(Result::unwrap);
                assert_eq!(lines.next().unwrap(), format!("{} HTTP/1.1", reply.target));
                let headers: Vec<_> = lines.take_while(|s| !s.is_empty()).collect();
                let auth = headers.iter().find(|s| s.to_ascii_lowercase().starts_with("authorization:"));
                if reply.target.ends_with("/login") {
                    assert!(auth.is_none());
                    let len = headers
                        .iter()
                        .find_map(|s| {
                            s.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .and_then(|v| v.parse::<usize>().ok())
                        })
                        .unwrap();
                    let mut bytes = vec![0; len];
                    reader.read_exact(&mut bytes).unwrap();
                    let request: LoginRequest = serde_json::from_slice(&bytes).unwrap();
                    assert_eq!(request.username, "alice");
                    assert_eq!(request.password, " password ");
                } else {
                    assert_eq!(auth.unwrap().split_once(": ").unwrap().1, "Bearer dGhpcyBpcyBhIGRldmljZSB0b2tlbg");
                }
                write!(
                    stream,
                    "HTTP/1.1 {}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
                    reply.status,
                    reply.body.len(),
                    reply.body
                )
                .unwrap();
            }
        });
        (address, handle)
    }

    #[tokio::test]
    async fn shared_session_and_failed_logout() {
        let (address, server) = mock(vec![
            Exchange {
                target: "POST /prefix/api/app/login",
                status: "200 OK",
                body: include_str!("../../../core/contract/login_response.json"),
            },
            Exchange {
                target: "GET /prefix/api/app/config",
                status: "200 OK",
                body: include_str!("../../../core/contract/config_response.json"),
            },
            Exchange {
                target: "GET /prefix/api/app/tracks?key=a%26b%3Dc+%23",
                status: "200 OK",
                body: include_str!("../../../core/contract/file_tracks_none.json"),
            },
            Exchange {
                target: "POST /prefix/api/app/logout",
                status: "503 Unavailable",
                body: "<html>upstream failure</html>",
            },
        ]);
        let hub = Hub::login(&address, " alice ", " password ").await.unwrap();
        let other = hub.clone();
        assert_eq!(other.config().await.unwrap().user.name, "Alice");
        assert!(hub.file_tracks("a&b=c #").await.unwrap().tracks.is_none());
        assert_eq!(hub.logout().await.unwrap_err(), "The Hub answered with an error (503).");
        assert_eq!(other.config().await.unwrap_err(), SIGNED_OUT);
        other.logout().await.unwrap();
        server.join().unwrap();
    }

    #[tokio::test]
    async fn unauthorized_device_invalidates_all_clients() {
        let (address, server) = mock(vec![
            Exchange {
                target: "POST /prefix/api/app/login",
                status: "200 OK",
                body: include_str!("../../../core/contract/login_response.json"),
            },
            Exchange { target: "GET /prefix/api/app/config", status: "401 Unauthorized", body: "{}" },
        ]);
        let hub = Hub::login(&address, "alice", " password ").await.unwrap();
        let other = hub.clone();
        assert_eq!(hub.config().await.unwrap_err(), SIGNED_OUT);
        assert!(other.revoked());
        assert_eq!(other.profile().await.unwrap_err(), SIGNED_OUT);
        server.join().unwrap();
    }
    #[tokio::test]
    async fn login_shows_contract_error() {
        let (address, server) = mock(vec![Exchange {
            target: "POST /prefix/api/app/login",
            status: "401 Unauthorized",
            body: include_str!("../../../core/contract/error_response.json"),
        }]);
        let err = Hub::login(&address, "alice", " password ").await.err().unwrap();
        assert_eq!(err, "Wrong username or password.");
        server.join().unwrap();
    }

    #[tokio::test]
    async fn live_chat_authenticates_and_falls_back_when_the_server_closes() {
        use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let hub = Hub {
            base: hub_address(&format!("http://{}/prefix", listener.local_addr().unwrap())).unwrap(),
            authorization: Arc::new(Mutex::new(Some(HeaderValue::from_static("Bearer test-session")))),
            client: Client::new(),
        };
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_hdr_async(stream, |req: &Request, resp: Response| {
                assert_eq!(req.uri().path(), "/prefix/api/app/chat/live");
                assert_eq!(req.headers()[AUTHORIZATION], "Bearer test-session");
                assert!(req.uri().query().is_none());
                Ok(resp)
            })
            .await
            .unwrap();
            assert_eq!(socket.next().await.unwrap().unwrap(), Message::Text("ping".into()));
            for payload in ["pong", "invalid frame", "ping", include_str!("../../../core/contract/chat_event.json")] {
                socket.send(Message::Text(payload.into())).await.unwrap();
            }
            assert_eq!(socket.next().await.unwrap().unwrap(), Message::Text("pong".into()));
            socket.close(None).await.unwrap();
        });
        let (tx, mut rx) = mpsc::channel(8);
        let client = tokio::spawn(async move {
            hub.live_chat(tx, || {}).await;
        });
        timeout(Duration::from_secs(5), async move {
            assert!(matches!(rx.recv().await, Some(Live::Connected)));
            let Some(Live::Event(event)) = rx.recv().await else { panic!("expected a chat event") };
            assert_eq!(event.message.unwrap().id, 122);
            assert!(matches!(rx.recv().await, Some(Live::Offline)));
            drop(rx);
            client.await.unwrap();
            server.await.unwrap();
        })
        .await
        .unwrap();
    }
}
