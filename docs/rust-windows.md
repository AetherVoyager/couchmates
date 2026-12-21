# Couchmates Rust Preview for Windows x64

This development build installs alongside the stable Flutter client. See [port status](rust-port.md) for current capabilities. Use a test Hub account and sign out when finished.

## Try the preview

Download the artifact from the relevant **Rust Windows preview** run and extract the outer ZIP. The builds are unsigned. Check the source of the artifact and compare the output of `Get-FileHash .\couchmates-rust-windows-*` in PowerShell with `SHA256SUMS.txt` to detect damaged downloads.

- **Installer** — Run `couchmates-rust-windows-setup.exe`. The per-user installation lives in `%LOCALAPPDATA%\Programs\Couchmates Rust Preview`. Open **Couchmates Rust Preview** from Start. Remove that entry through Windows Settings → Apps → Installed apps.
- **Portable** — Extract the entire `couchmates-rust-windows-x64-portable.7z` into a fresh folder and open `couchmates-desktop.exe`. Keep both DLLs beside the executable. If playback reports a missing player, extract the full archive again. Avoid mixing files from separate builds.
- Both editions use the same Windows account data location for local library storage, `%LOCALAPPDATA%\Couchmates\library`. Removing the preview leaves that data in place.

## Build locally on Windows

Use an x64 Visual Studio Developer PowerShell with the C++ desktop workload and Windows SDK, stable Rust MSVC, CMake, 64-bit Python 3.11+, GitHub CLI authenticated for read access to this repository, curl, 7-Zip (`7z` on PATH) and Inno Setup 6.3 or newer. From the repository root with the default Cargo target directory, run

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

The [preview workflow](../.github/workflows/rust-windows.yml) is manual only. [GitHub requires the workflow file on the default branch](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/manually-run-a-workflow) before it can be dispatched. Until then use the local commands. Once registered, open **Actions → Rust Windows preview → Run workflow**, select the branch and choose whether to compile the optional LiveKit feature. The workflow retains artifacts for seven days. It creates no tags or releases.

The packager validates SHA-256 for x64 libmpv from [the shared lockfile](../app/ui/mpv-build.lock.json) and the Vulkan loader pinned to the same version as [the Flutter build](../app/ui/windows/CMakeLists.txt). Update the loader version and digest together in both builds. The loader is a hard dependency even on machines without Vulkan drivers. Packaging loads both DLLs, checks libmpv API major 2 and the player entry points, includes native licenses and tests the portable archive. CI also installs the preview silently on the runner, checks every portable file against the installation, then tests uninstallation.

Before shipping, test both packages on a clean Windows machine. Exercise sign-in, library browsing, pause, seek, track changes, resizing, fullscreen and closing video. Verify playback on SDR and HDR displays and confirm that removing the preview leaves the stable installation usable. The [native loopback test](rust-port.md#native-smoke-test) runs separately on hosts with audio output.
