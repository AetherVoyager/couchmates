//! One voice session per watch room. Dropping the session closes its worker.
use crate::hub::Hub;
use eframe::egui;
use tokio::runtime::Handle;

#[cfg(feature = "livekit")]
mod native;
#[cfg(any(test, feature = "livekit"))]
mod protocol;

#[derive(Default)]
pub struct Voice {
    room: Option<(Handle, Hub, String)>,
    #[cfg(feature = "livekit")]
    session: Option<native::Session>,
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
        #[cfg(feature = "livekit")]
        {
            self.session = Some(native::Session::start(runtime, hub.clone(), code.to_owned()));
        }
    }

    pub fn leave(&mut self) {
        *self = Self::default();
    }

    pub fn others_speaking(&self) -> bool {
        #[cfg(feature = "livekit")]
        if let Some(session) = &self.session {
            return session.others_speaking();
        }
        false
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let Some((_runtime, _hub, _code)) = &self.room else { return };
        #[cfg(feature = "livekit")]
        if let Some(session) = &mut self.session {
            if session.ui(ui) {
                self.session = None;
            }
        } else if crate::buttons::tonal(ui, Some(crate::icons::HEADSET_MIC), "Join voice chat").clicked() {
            self.session = Some(native::Session::start(_runtime, _hub.clone(), _code.clone()));
        }
        #[cfg(not(feature = "livekit"))]
        ui.weak("This build doesn't include voice chat.");
    }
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
}
