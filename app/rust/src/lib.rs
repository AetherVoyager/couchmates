pub mod art;
pub mod buttons;
pub mod cards;
pub mod catalog;
pub mod community;
pub mod dialog;
pub mod fields;
pub mod fonts;
pub mod form;
pub mod friends;
pub mod history;
pub mod hub;
pub mod icons;
mod languages;
pub mod motion;
pub mod owned;
pub mod palette;
mod photo;
pub mod player;
pub mod preferences;
pub mod requests;
pub mod room;
pub mod sheet;
pub mod storage;
pub mod subtitles;
pub mod toasts;
pub mod tracks;
pub mod transport;
pub mod updater;
pub mod voice;
pub mod work;

/// Choose the TLS backend for every connection. Voice chat brings a second one
/// into the build, and WebSockets panic when nothing says which to use.
pub fn choose_tls() {
    // It fails only when a choice was made before.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}
