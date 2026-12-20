//! Opt-in smoke test with a locally generated PCM fixture and the actual native library.
use couchmates_desktop::player::Player;
use std::{
    thread::sleep,
    time::{Duration, Instant},
};

#[test]
#[ignore = "requires libmpv 2 and a loopback server hosting a 5-second test.wav"]
fn native_audio_transport() {
    let mut player = Player::open("http://127.0.0.1:19486/test.wav").unwrap();
    let mut position = 0_f64;
    let mut duration = 0_f64;
    let start = Instant::now();
    let mut paused = None;
    let mut sought = false;
    while !player.finished() {
        sleep(Duration::from_millis(50));
        position = position.max(player.position().unwrap_or_default());
        duration = duration.max(player.duration().unwrap_or_default());
        if !sought && position > 0.2 {
            if let Some(at) = paused {
                if Instant::now().duration_since(at) > Duration::from_millis(500) {
                    assert!(position < 1.5);
                    player.seek_to(2.);
                    player.toggle_pause();
                    sought = true;
                }
            } else {
                player.toggle_pause();
                paused = Some(Instant::now());
            }
        }
        assert!(start.elapsed() < Duration::from_secs(12));
    }
    assert!(!player.failed() && position > 4. && (duration - 5.).abs() < 0.1 && sought);
    drop(player);
    let mut missing = Player::open("http://127.0.0.1:19486/missing.wav").unwrap();
    while !missing.finished() {
        sleep(Duration::from_millis(20));
        assert!(start.elapsed() < Duration::from_secs(20));
    }
    assert!(missing.failed());
}
