//! Wire rules shared with app/core/lib/src/voice/direct_voice.dart.
use couchmates_core::{
    api::{VoiceSignal, VoiceTokenResponse, voice_mode},
    rules::room_for_watch_code,
};
use serde::Deserialize;

pub(super) fn identity<'a>(code: &str, g: &'a VoiceTokenResponse) -> Result<&'a str, &'static str> {
    if g.mode != voice_mode::DIRECT || room_for_watch_code(code).as_deref() != Some(g.room.as_str()) {
        return Err("Invalid direct voice room.");
    }
    g.identity.as_deref().filter(|s| !s.trim().is_empty()).ok_or("Missing direct voice identity.")
}

#[derive(Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Candidate {
    pub id: u64,
    pub candidate: String,
    pub sdp_mid: String,
    pub sdp_m_line_index: i32,
}

#[derive(Debug, PartialEq)]
pub(super) enum Signal {
    Offer(u64, String),
    Answer(u64, String),
    Ice(Candidate),
    Start,
    Left,
}

pub(super) fn decode(signal: &VoiceSignal, room: &str, me: &str) -> Option<Signal> {
    if signal.room != room
        || signal.from == me
        || signal.from.is_empty()
        || signal.to.as_deref().is_some_and(|to| to != me)
    {
        return None;
    }
    let offerer = me < signal.from.as_str();
    match signal.kind.as_str() {
        "left" => Some(Signal::Left),
        "joined" | "hello" if offerer => Some(Signal::Start),
        "ice" => serde_json::from_str(&signal.data).ok().map(Signal::Ice),
        "offer" | "answer" if (signal.kind == "answer") == offerer => {
            let data: serde_json::Value = serde_json::from_str(&signal.data).ok()?;
            if data["type"] != signal.kind {
                return None;
            }
            let id = data["id"].as_u64()?;
            let sdp = data["sdp"].as_str()?.to_owned();
            Some(if offerer { Signal::Answer(id, sdp) } else { Signal::Offer(id, sdp) })
        }
        _ => None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_addressed_peer_can_receive_offer() {
        let event: couchmates_core::api::ChatEvent =
            serde_json::from_str(include_str!("../../../../core/contract/chat_event_voice.json")).unwrap();
        let mut s = event.voice.unwrap();
        let room = "couchmates-ABC123";
        assert!(decode(&s, room, "u2:d7").is_none());
        s.data = r#"{"id":17,"type":"offer","sdp":"v=0"}"#.into();
        assert_eq!(decode(&s, room, "u2:d7"), Some(Signal::Offer(17, "v=0".into())));
        assert!(decode(&s, room, "u3:d8").is_none());
        assert!(decode(&s, "other", "u2:d7").is_none());
        s.to = None;
        assert!(decode(&s, room, "u0:d1").is_none());
        s.kind = "hello".into();
        assert_eq!(decode(&s, room, "u0:d1"), Some(Signal::Start));
        assert!(decode(&s, room, "u2:d7").is_none());
    }
    #[test]
    fn flutter_ice_keys() {
        let candidate: Candidate =
            serde_json::from_str(r#"{"id":3,"candidate":"ice","sdpMid":"0","sdpMLineIndex":0}"#).unwrap();
        assert_eq!(candidate.id, 3);
    }
}
