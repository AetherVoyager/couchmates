# Rust desktop port

Base [v0.8.4](https://github.com/AetherVoyager/couchmates/releases/tag/v0.8.4) at `5ef42a0`. Work on `rust-port`. The Windows release still builds the Flutter client. The Rust application is an early development build. Read [the UX and implementation research](rust-research.md) before extending it.

## Run

Use stable Rust 1.95 or newer and the platform build tools (including CMake for native dependencies). On Windows use an MSVC toolchain and copy the verified libmpv-2.dll from the [Rust preview package](rust-windows.md), beside the executable in target/debug. Linux development uses the system libmpv.so.2. Browsing does not require mpv.

```sh
cargo run --locked -p couchmates-desktop
cargo test --locked -p couchmates-desktop -p couchmates-core
cargo fmt -p couchmates-desktop --check
```

Use a test Hub account. Prefer HTTPS. A bare hostname defaults to HTTPS. Sign out before closing the app to revoke the device. Session tokens are memory-only. My list and Continue watching are stored per Hub and user under the local data directory. Signed media URLs stay in memory. The app does not import, edit or delete Flutter preferences.

## Checkpoint

| Area | Available on this branch | Remaining work |
| --- | --- | --- |
| Account | Login, config, logout, device revocation on 401, profile name and password, preview, upload and remove profile photos, sign out other devices | Secure session restoration, updater |
| Browse | Genre filters, paged catalogs, supported provider search, title metadata, cast, episode seasons, account-scoped lists and progress | Cross-catalog discovery, full credit lists, Flutter preference migration, accessibility testing |
| Playback | Embedded libmpv software frames up to 1080p, icon controls, fit/fill, zoom, sleep timer, playback stats, track selection, speed, pitch correction, downmix normalization, volume, chapter navigation, buffered timeline, seek preview, subtitle scale, position, speed and sync, Hub subtitle search, file matching, free OpenSubtitles fallback, local SRT/ASS drops, solo autoplay | Windows hardware decoding, HDR, refresh rate, header-dependent streams and media keys |
| Social | Requests, joining and withdrawal, WebSocket chat with polling fallback, presence, Open Watch Party WebSocket sync, optional LiveKit voice and ducking | Direct voice, gain sliders, request alerts and upcoming releases, live multi-device verification |
| Integration | Account-specific playback, language, poster and voice ducking settings, Trakt and Simkl linking and scrobbling, [Windows preview packaging](rust-windows.md) | Windows runner validation and hardware tests, detailed settings parity |

**Resume here.** Finish outstanding feature and device tests before replacing the Flutter release path. Keep port commits on rust-port. The optional LiveKit client needs a native WebRTC build. The default build leaves voice disabled. The preview workflow has no release step.

## Native smoke test

Generate a fixture in an empty temporary folder. From that folder run these commands and leave the loopback server running during the test.

```sh
ffmpeg -f lavfi -i sine=frequency=440:duration=5 test.wav
python3 -m http.server 19486 --bind 127.0.0.1
```

In the checkout run `cargo test -p couchmates-desktop --test playback -- --ignored`. This requires an audio output or a dummy device. On Windows place the DLL next to the test binary in target/debug/deps. Stop the server afterwards. The test covers real audio playback and a 404. It cannot verify the Windows video surface.

## Verification • 20 December 2026

The locked Linux debug build and formatting check passed. Six shared-core tests and seventeen desktop tests passed, including simulated Hub and catalog responses, password masking and cancellation. The separate loopback audio test passed with libmpv 0.40.0 and dummy audio. A Linux Xvfb smoke test opened the sign-in screen. A separate player harness opened a generated H.264 clip with software rendering, paused, sought, resumed and handled EOF and a missing file. No production account, Windows build of the Rust client, hardware video path or real two-person room was exercised.


## Verification • 21 December 2026

After the interrupted build resumed, the Linux locked test run passed 38 tests. The separate native audio and embedded video tests passed with libmpv 0.40.0. Local tests covered a relay handshake, status and exit, isolated account stores, invalidated devices and catalog pages. A private Xvfb display and fixture server exercised sign-in through Home and title details. No user account was used. The optional LiveKit Rust code was checked with native C++ compilation skipped. Actual microphone, WebRTC server behavior, Windows hardware and two-device synchronization remain unverified.

## Playback, chat and profile checkpoint • 21 December 2026

The Linux build, formatting, 45 regular tests and two additional libmpv tests passed. The local Hub fixture exercised login, catalog selection, stream resolution, embedded H.264 playback, scrobbling, return to details at EOF and progress storage. The player test also loaded an SRT. WebSocket authentication and message handling used a local test server. Photo preparation, cropping and metadata removal are covered locally. Live photo uploads and the Hub's external subtitle provider remain unverified.

To reproduce the embedded video check with libmpv installed, run `cargo test --locked -p couchmates-desktop --lib embedded_video_decodes_and_reports_changes -- --ignored`. The test supplies its own loopback video. Profile photo uploads require confirmation after preview. Settings apply per account, and autoplay stays off during shared playback.

## Subtitle matching checkpoint • 21 December 2026

For an IMDb lookup, the player requests two 64 KiB ranges from the media server using a separate client. The Hub gets the resulting OpenSubtitles fingerprint, never the stream URL. Servers that ignore ranges fall back to a normal lookup. When the Hub lacks an API key, the free Stremio add-on gets the IMDb ID and, for series, the season and episode. Custom title searches still need a Hub key.

The live [add-on manifest](https://opensubtitles-v3.strem.io/manifest.json) and a public movie lookup returned valid JSON. No subtitle was downloaded from a live account. The Flutter reference fixture, two-range loopback server, unsupported range handling and language filtering passed. The locked run now passes 49 regular tests and the two opt-in native playback checks. Windows rendering, live voice and two-person synchronization remain priority verification gaps.
