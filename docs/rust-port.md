# Rust desktop port

Base [v0.8.4](https://github.com/AetherVoyager/couchmates/releases/tag/v0.8.4) at `5ef42a0`. Work on `rust-port`. The Windows release still builds the Flutter client. The Rust application is an early development build. Read [the UX and implementation research](rust-research.md) before extending it.

## Run

Use stable Rust 1.95 or newer and the platform build tools (including CMake for native dependencies). On Windows use an MSVC toolchain and copy the verified libmpv-2.dll from the [Rust preview package](rust-windows.md) beside the executable in target/debug. Linux development uses the system libmpv.so.2. Browsing does not require mpv.

```sh
cargo run --locked -p couchmates-desktop
cargo test --locked -p couchmates-desktop -p couchmates-core
cargo fmt -p couchmates-desktop --check
```

Use a test Hub account. A bare hostname defaults to HTTPS. Windows users can opt into **Stay signed in on this PC** for an HTTPS Hub. The device token and address are stored together in Windows Credential Manager with local persistence. The app checks the saved session against Hub configuration on startup. Sign out to clear it and request device revocation. Other builds keep the session in memory.

My list, Continue watching, request status and preferences are local to each Hub and user. Signed media URLs stay in memory. The Windows settings importer only reads supported Flutter preferences when requested. It leaves the source file, login details, watch history and lists alone.

## Checkpoint

| Area | Available on this branch | Remaining work |
| --- | --- | --- |
| Account | Login, Windows session restoration, logout, device revocation, profile editing and photo preview, sign out other devices | Real Windows credential and live Hub tests |
| Browse | Paged catalogs, genre filters, cross-catalog search with Cinemeta, deduplication, cast and crew, trailers, air dates, season lists, saved items and progress | Accessibility and keyboard review, wider provider testing |
| Playback | Native-size OpenGL, automatic decoder selection, software fallback, icon controls, fit/fill, zoom, smooth motion, sleep timer, codec and decoder stats, audio output, track selection, speed, pitch, downmix normalization, chapters, seek preview, subtitle search and adjustment, solo autoplay, focused Windows media keys | Hardware and display validation, HDR output, refresh-rate switching, shader and ambient controls |
| Social | The Requests page with its title dialog and notices matching the Flutter app, the friends bubble (who is watching, asking to join, public and private chat with colour emoji) matching the Flutter app, public relay discovery, watch party drift correction and reconnect, optional direct WebRTC and LiveKit voice, microphone choice, push-to-talk, a volume for each person, muting and ducking | Real microphones and calls between two Windows PCs |
| Integration | Per-account preferences, Windows Flutter import, Trakt and Simkl scrobbling, [Windows preview packaging](rust-windows.md), opt-in stable Rust installer checks on Windows x64 | Test the release download path when a Rust release exists, installation UX, long-session resource checks |

**Resume here.** Finish outstanding feature and device tests before replacing the Flutter release path. Keep port commits on rust-port. The optional LiveKit client needs a native WebRTC build. The default build leaves voice disabled. Changing the version releases a [self-updating preview](rust-windows.md#updates-and-releases).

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

## Resumed integration checks • 21 December 2026

At `fdd74f6`, Linux passed 71 regular tests and the two opt-in native libmpv checks, including an HTTP request with the expected user agent. The app accepts validated User-Agent, Referer and Origin playback hints. Streams requiring cookie, authorization or arbitrary headers remain unavailable. The direct voice and LiveKit paths passed Rust type checking with the WebRTC native build skipped. Local relay tests exercised two peers, hold, seek, resume and relay restart. They do not establish public network or microphone performance.

OpenGL draws to a framebuffer sized in physical pixels. The Linux Xvfb test decoded a generated 3840×2160 H.264 pattern and retained alternating dark and light single-pixel columns after resizing the window to 3840×2160. The machine used software OpenGL and CPU decoding. This verifies spatial resolution only. Set `COUCHMATES_SOFTWARE_VIDEO=1` to force the older CPU renderer, capped at 1920×1080. Playback stats identify the rendering and decoding paths independently.

On Linux glibc the app now asks the allocator to release free pages after the video player and overlay are dropped. In two runs of the same 1080p fixture under software OpenGL, resident memory after four stop cycles went from 363 MiB before to 268 MiB after this change. The latter run still grew from 233 MiB after the first stop. Longer profiling on actual GPU drivers is pending.

## Windows LiveKit preview • 21 December 2026

[Windows x64 run 50886477835](https://github.com/AetherVoyager/couchmates/actions/runs/50886477835) built `3585edd` with native WebRTC and the direct microphone disconnect fix. All 71 regular tests and the additional bundled libmpv video test passed. The runner verified checksums, silently installed the preview, compared the portable files with installed copies, loaded the installed DLL and uninstalled the app.

The unsigned installer measured 56.67 MiB and the portable archive 53.10 MiB. The unpacked portable app measured 186.90 MiB, including 152.25 MiB for libmpv and 34.58 MiB for the client executable. These are disk sizes. Physical microphone capture, two-device calls, GPU playback and Windows memory usage still need hardware testing.

## Voice controls • 24 December 2026

Settings has the Flutter app's voice choices: microphone, everyone's volume, joining muted, push-to-talk and its key. The watch party sheet has a volume for each person, and the player has a mic button. Choices are in `src/voice/choices.rs`, the talk key in `src/voice/talk.rs` and the sheet in `src/voice/panel.rs`. LiveKit has no volume for each person, so [two of its crates are patched](../vendor/README.md).

Calls were measured on Linux with virtual microphones, over a local LiveKit server and over direct voice with a stand-in Hub. Volumes of 0, 50 and 200% played at 0, half and twice the level. Push-to-talk by key and by button opened and closed the microphone. Switching microphones and back to the system default worked mid-call. The test also found that in direct voice between two Rust apps only one side was heard, because the offer didn't ask to receive audio. That is fixed.

WebRTC closes the microphone when everything is muted, so after push-to-talk lets go the app opens it again at once. The first press after joining still waits for the device to open.

To build with voice on Ubuntu 24.04, install `clang-21` from apt.llvm.org and `libglib2.0-dev`, then run `CC=clang-21 CXX=clang++-21 cargo build -p couchmates-desktop --features livekit`.
