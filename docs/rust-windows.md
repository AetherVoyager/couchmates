# Couchmates Rust Preview for Windows x64

This development build installs alongside the stable Flutter client. See [port status](rust-port.md) for current capabilities. Use a test Hub account and sign out when finished.

## Try the preview

Download the artifact from the relevant **Rust Windows preview** run and extract the outer ZIP. The builds are unsigned. Check the source of the artifact and compare the output of `Get-FileHash .\couchmates-rust-windows-*` in PowerShell with `SHA256SUMS.txt` to detect damaged downloads.

- **Installer** — Run `couchmates-rust-windows-setup.exe`. The per-user installation lives in `%LOCALAPPDATA%\Programs\Couchmates Rust Preview`. Open **Couchmates Rust Preview** from Start. Remove that entry through Windows Settings → Apps → Installed apps.
- **Portable** — Extract the entire `couchmates-rust-windows-x64-portable.7z` into a fresh folder and open `couchmates-desktop.exe`. Keep `libmpv-2.dll` beside the executable. If playback reports a missing player, extract the full archive again. Avoid mixing files from separate builds.
- Both editions use the same Windows account data location for local library storage, `%LOCALAPPDATA%\Couchmates\library`. Removing the preview leaves that data in place.

## Account and playback

- For HTTPS Hubs, **Stay signed in on this PC** saves one session for this Windows user. Sign out before uninstalling on a shared PC.
- Under Settings, **Import from Couchmates for Windows** copies compatible preferences into the current account. **Check now** looks for a Windows x64 Rust installer in the latest stable GitHub release. Automatic checks at sign-in are optional. The download button opens the official asset in the browser. It never starts an installer or offers the Flutter build.
- While the player has focus, the Windows media keys control play/pause, stop, restart and next episode. Automatic advance stays off in watch parties. Open the gear for audio output and motion controls. Under **More**, enable playback stats to check the renderer and actual decoder.

## Build locally on Windows

Use an x64 Visual Studio Developer PowerShell with the C++ desktop workload and Windows SDK, stable Rust MSVC, CMake, 64-bit Python 3.11+, curl, 7-Zip (`7z` on PATH) and Inno Setup 6.3 or newer. From the repository root with the default Cargo target directory, run

```powershell
$target = 'x86_64-pc-windows-msvc'
rustup target add $target
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-C target-feature=+crt-static'
$features = @()
# To test the optional LiveKit build, replace the preceding line with
# $features = @('--features=livekit')
cargo test --locked --target $target -p couchmates-core -p couchmates-desktop @features
if ($LASTEXITCODE) { throw "Tests failed" }
cargo build --locked --release --target $target -p couchmates-desktop @features
if ($LASTEXITCODE) { throw "Build failed" }
python app/rust/windows/package.py
```

The explicit target and static MSVC runtime match [LiveKit’s Windows configuration](https://github.com/livekit/rust-sdks/blob/main/.cargo/config.toml). The optional feature downloads native WebRTC dependencies. Rebuild with the same runtime settings if the linker reports a runtime-library mismatch. The [packager](../app/rust/windows/package.py) writes both packages and checksums under `target/windows-preview`. A subsequent build replaces those files.

## CI and checks

The [preview workflow](../.github/workflows/rust-windows.yml) is manual only. Open **Actions → Rust Windows preview → Run workflow**, select the branch and choose whether to compile the optional LiveKit feature. The workflow retains artifacts for seven days. It creates no tags or releases.

The Rust packager verifies the SHA-256 of the [official mpv 0.42.0 Windows x64 GPL archive](https://github.com/mpv-player/mpv/releases/tag/v0.42.0), includes the supplied license and checks API 2.6 and the player entry points before testing the portable archive. This DLL has no direct Vulkan loader import. The Flutter build retains its own dependencies. CI checks the archive digests, plays a loopback video with the packaged DLL, installs the preview silently, compares installed files with the portable archive, checks the installed DLL and tests uninstallation.

Before shipping, test both packages on a clean Windows machine. Exercise sign-in, library browsing, pause, seek, track changes, resizing, fullscreen and closing video. Verify playback on SDR and HDR displays and confirm that removing the preview leaves the stable installation usable. The [native loopback test](rust-port.md#native-smoke-test) runs separately on hosts with audio output.
