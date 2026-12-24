# Patched libraries

`webrtc-sys` 0.4.1 and `libwebrtc` 0.5.1 from [livekit/rust-sdks](https://github.com/livekit/rust-sdks) (Apache-2.0),
as published on crates.io, without their tests, changelogs and build scripts for WebRTC itself. The root `Cargo.toml` uses them in
place of the published ones. They hold two additions, each marked "Couchmates patch":

- `RtcAudioTrack::set_volume`: how loud a remote track plays, for each person's volume in voice chat.
- Device index 65535 in `set_recording_device` and `set_playout_device`: back to the system's default device. On Windows
  that one isn't in the device list, so nothing else can select it again.

To move to a newer `livekit`, copy the versions of both crates it asks for from crates.io and make the same additions. If LiveKit has
gained both by then, delete this folder and the `[patch.crates-io]` section.
