//! Real WebSocket clients against a scripted loopback relay. No public relay or mpv required.
use super::*;
use futures_util::{SinkExt, StreamExt};
use tokio::{
    net::{TcpListener, TcpStream},
    time::{sleep, timeout},
};
use tokio_tungstenite::{WebSocketStream, accept_async, tungstenite::Message};

type Peer = WebSocketStream<TcpStream>;

async fn write(peer: &mut Peer, value: &Value) {
    peer.send(Message::Text(value.to_string().into())).await.unwrap();
}

async fn command(peer: &mut Peer, expected: &str) -> Value {
    loop {
        let msg = timeout(Duration::from_secs(3), peer.next()).await.unwrap().unwrap().unwrap();
        let value: Value = serde_json::from_str(msg.to_text().unwrap()).unwrap();
        if value["type"] == "ping" {
            write(peer, &json!({"type":"pong","id":value["id"],"serverTime":1000})).await;
            continue;
        }
        assert_eq!(value["type"], expected);
        return value;
    }
}

async fn accept(listener: &TcpListener, expected: &str) -> Peer {
    let (stream, _) = timeout(Duration::from_secs(4), listener.accept()).await.unwrap().unwrap();
    let mut peer = accept_async(stream).await.unwrap();
    let hello = command(&mut peer, expected).await;
    if expected != "create" {
        assert_eq!(hello["code"], "K7MQ2X");
    }
    if expected == "resume" {
        assert_eq!(hello["peerId"], "guest");
        assert_eq!(hello["token"], "session");
    }
    peer
}

fn start(listener: &TcpListener, host: bool) -> Room {
    let base = format!("http://{}", listener.local_addr().unwrap());
    let link = transport::connect(
        egui::Context::default(),
        Some(&base),
        if host { "Host" } else { "Guest" },
        (!host).then(|| "K7MQ2X".into()),
        None,
    )
    .unwrap();
    Room { link: Some(link), ..Room::default() }
}

fn snapshot(rev: u64, epoch: u64, phase: &str) -> Value {
    json!({"code":"K7MQ2X","rev":rev,"epoch":epoch,"holdRev":epoch,"phase":phase,"positionMs":5000,"atMs":1000,"rate":1.0,"control":"host",
        "participants":[{"peerId":"host","host":true,"name":"Host"},{"peerId":"guest","host":false,"name":"Guest"}]})
}

fn joined(id: &str, room: &Value, media: &Value) -> Value {
    json!({"type":"joined","room":room,"code":"K7MQ2X","you":{"peerId":id,"token":"session"},"media":media})
}

async fn wait(room: &mut Room, rev: u64) -> Option<RoomMedia> {
    timeout(Duration::from_secs(3), async {
        loop {
            let media = room.receive();
            assert!(room.message.is_none(), "{:?}", room.message);
            if room.snapshot["rev"] == rev {
                return media;
            }
            sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn two_clients_share_title_hold_seek_and_play() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut host = start(&listener, true);
    let mut h = accept(&listener, "create").await;
    write(&mut h, &joined("host", &snapshot(1, 0, "idle"), &Value::Null)).await;
    wait(&mut host, 1).await;
    assert!(host.host());
    let mut guest = start(&listener, false);
    let mut g = accept(&listener, "join").await;
    write(&mut g, &joined("guest", &snapshot(2, 0, "idle"), &Value::Null)).await;
    wait(&mut guest, 2).await;
    assert!(!guest.host());
    let movie = RoomMedia {
        kind: "movie".into(),
        title: "Example".into(),
        id: "tt123".into(),
        stream_id: "tt123".into(),
        size: Some(7),
    };
    host.shared = Some(movie.stream_id.clone());
    host.send(json!({"type":"setMedia","media":movie.descriptor("Example",90000).unwrap(),"positionMs":5000}));
    let request = command(&mut h, "setMedia").await;
    let mut hold = snapshot(3, 1, "waiting");
    hold["type"] = "room".into();
    hold["media"] = request["media"].clone();
    write(&mut h, &hold).await;
    write(&mut g, &hold).await;
    assert_eq!(wait(&mut host, 3).await, None);
    assert_eq!(wait(&mut guest, 3).await, Some(movie));
    for (room, peer) in [(&mut host, &mut h), (&mut guest, &mut g)] {
        room.status("ready", json!({"state":"matched"}));
        let status = command(peer, "status").await;
        assert_eq!(status["holdRev"], 1);
        assert_eq!(status["epoch"], 1);
    }
    for (rev, action, phase, pos) in
        [(4, "play", "playing", 5000), (5, "pause", "paused", 6000), (6, "seek", "paused", 47000)]
    {
        host.send(if action == "play" { json!({"type":"play"}) } else { json!({"type":action,"positionMs":pos}) });
        let request = command(&mut h, action).await;
        let mut state = snapshot(rev, 1, phase);
        state["type"] = "room".into();
        state["positionMs"] = request.get("positionMs").cloned().unwrap_or(json!(5000));
        for (room, peer) in [(&mut host, &mut h), (&mut guest, &mut g)] {
            write(peer, &state).await;
            assert_eq!(wait(room, rev).await, None);
            let goal = target(&room.snapshot, 1500, room.duration);
            assert_eq!(goal.1, phase != "playing");
            assert_eq!(goal.0, pos as f64 / 1000. + if goal.1 { 0. } else { 0.5 });
        }
    }
    // A delayed room snapshot must never roll the guest back to the old title.
    write(&mut g, &hold).await;
    let mut latest = snapshot(7, 1, "paused");
    latest["type"] = "room".into();
    write(&mut g, &latest).await;
    assert_eq!(wait(&mut guest, 7).await, None);
    host.leave();
    guest.leave();
    command(&mut h, "leave").await;
    command(&mut g, "leave").await;
}

#[tokio::test]
async fn resume_retries_transient_failure_and_accepts_restarted_relay() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut guest = start(&listener, false);
    let mut g = accept(&listener, "join").await;
    let mut movie = json!({"kind":"movie","title":"First","ids":{"imdb":"tt123"},"durationMs":90000});
    write(&mut g, &joined("guest", &snapshot(9, 1, "playing"), &movie)).await;
    assert_eq!(wait(&mut guest, 9).await.unwrap().id, "tt123");
    drop(g);
    let mut retry = accept(&listener, "resume").await;
    write(&mut retry, &json!({"type":"error","re":"resume","code":"rate_limited"})).await;
    let mut resumed = accept(&listener, "resume").await;
    guest.receive();
    assert!(guest.reconnecting);
    assert!(guest.clock.is_some());
    movie["ids"]["imdb"] = "tt456".into();
    write(&mut resumed, &joined("guest", &snapshot(2, 1, "paused"), &movie)).await;
    assert_eq!(wait(&mut guest, 2).await.unwrap().id, "tt456");
    assert!(!guest.reconnecting);
    write(&mut resumed, &json!({"type":"closed","reason":"ended"})).await;
    timeout(Duration::from_secs(2), async {
        while guest.code().is_some() {
            guest.receive();
            sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert!(guest.link.is_none());
}

#[test]
fn a_crashed_connection_does_not_connect_for_ever() {
    let (commands, _inbox) = tokio::sync::mpsc::channel(1);
    let (_, events) = tokio::sync::mpsc::channel(1);
    let mut room = Room { link: Some(transport::Link { commands, events }), ..Room::default() };
    room.receive();
    assert!(!room.connecting());
    assert_eq!(room.problem(), Some(transport::OFFLINE));
}
