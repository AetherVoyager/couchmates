# Rust desktop port

Base [v0.8.4](https://github.com/AetherVoyager/couchmates/releases/tag/v0.8.4) at `5ef42a0`. Work on `rust-port`. The Windows release still builds the Flutter client. The Rust application is an early development build. Read [the UX and implementation research](rust-research.md) before extending it.

## Run

Use stable Rust 1.95 or newer and the platform build tools (including CMake for native dependencies). On Windows use an MSVC toolchain and copy the same trusted libmpv-2.dll used by the existing Windows build, plus its dependencies, beside the executable in target/debug. Linux development uses the system libmpv.so.2. Browsing does not require mpv.

```sh
cargo run --locked -p couchmates-desktop
cargo test --locked -p couchmates-desktop -p couchmates-core
cargo fmt -p couchmates-desktop --check
```

Use a test Hub account. Prefer HTTPS. A bare hostname defaults to HTTPS. Sign out before closing the app to revoke the device. Session tokens, My list and Continue watching are memory-only. The app does not import, edit or delete Flutter preferences.

## Checkpoint

| Area | Available on this branch | Remaining work |
| --- | --- | --- |
| Account | Login, config, device list, logout, typed Hub JSON requests using the shared API | Revocation handling, secure persistence and migration, profile editing, device actions, photos and updates |
| Browse | Home shelves across providers, supported catalog searches, bounded background artwork, title and episode selection, My list, Continue watching | Pagination, full metadata and cast, provider merging, global title search, requests and alerts, durable lists, accessibility and directional focus tests |
| Playback | Direct HTTP(S) versions, standalone libmpv window, pause, relative skips, scrubber and session resume | Embedded Windows video, v0.8.4 overlays and settings, tracks, chapters, subtitle search, header-dependent streams, media keys, autoplay, HDR and refresh switching |
| Social | Read requests and view devices. Hub client exposes JSON calls for social features | Chat UI and WebSocket, presence, friends, watch relay sync, LiveKit and direct voice, microphone and ducking controls |
| Integration | Rust workspace target alongside Flutter | Settings, Trakt and Simkl scrobbling, Windows packaging and CI, accessibility, performance and two-client parity tests |

**Resume here.** Verify the Windows video composition approach described in the research before committing to an embedded renderer. Keep playback commands independent of screen rendering. Exercise resize, multiple monitors, fullscreen exit, overlay focus, SDR and HDR with the shipped DLL. In parallel, migrate account-scoped progress and list storage with round-trip fixtures from the Dart implementation, and invalidate stale sessions on HTTP 401. Keep the current release path until parity is verified. Record each tested milestone here and commit only to the port branch.

## Native smoke test

Generate a fixture in an empty temporary folder. From that folder run these commands and leave the loopback server running during the test.

```sh
ffmpeg -f lavfi -i sine=frequency=440:duration=5 test.wav
python3 -m http.server 19486 --bind 127.0.0.1
```

In the checkout run `cargo test -p couchmates-desktop --test playback -- --ignored`. This requires an audio output or a dummy device. On Windows place the DLL next to the test binary in target/debug/deps. Stop the server afterwards. The test covers real audio playback and a 404. It cannot verify the Windows video surface.

## Verification • 20 December 2026

The locked Linux debug build and formatting check passed. Six shared-core tests and seventeen desktop tests passed, including simulated Hub and catalog responses, password masking and cancellation. The separate loopback audio test passed with libmpv 0.40.0 and dummy audio. A Linux Xvfb smoke test opened the sign-in screen. A separate player harness opened a generated H.264 clip with software rendering, paused, sought, resumed and handled EOF and a missing file. No production account, Windows build of the Rust client, hardware video path or real two-person room was exercised.
