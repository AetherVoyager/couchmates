#!/usr/bin/env bash
# Package the current Flutter release bundle for Debian 13 (amd64).
set -euo pipefail
cd "$(dirname "$0")/../.."
bundle=build/linux/x64/release/bundle
test -x "$bundle/couchmates" || { echo 'Run flutter build linux --release first.' >&2; exit 1; }
version=$(sed -nE 's/^version: *([^+ ]+).*/\1/p' pubspec.yaml)
stage=$(mktemp -d build/linux/deb.XXXXXX)
trap 'rm -rf -- "$stage"' EXIT
mkdir -p "$stage"/{DEBIAN,opt,usr/bin,usr/share/applications}
cp -a "$bundle" "$stage/opt/couchmates"
ln -s /opt/couchmates/couchmates "$stage/usr/bin/couchmates"
install -Dm644 assets/couchmates.png "$stage/usr/share/icons/hicolor/512x512/apps/app.couchmates.Couchmates.png"
install -Dm644 LICENSE "$stage/usr/share/doc/couchmates/copyright"
cat > "$stage/usr/share/applications/app.couchmates.Couchmates.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Couchmates
Comment=Watch together with voice chat
Exec=couchmates
Icon=app.couchmates.Couchmates
Categories=AudioVideo;Video;Player;
Terminal=false
DESKTOP
cat > "$stage/DEBIAN/control" <<CONTROL
Package: couchmates
Version: $version
Architecture: amd64
Section: video
Priority: optional
Maintainer: AetherVoyager <AetherVoyager@users.noreply.github.com>
Homepage: https://github.com/AetherVoyager/couchmates
Depends: libc6 (>= 2.41), libstdc++6, libgtk-3-0t64, libmpv2, libepoxy0, libegl1, libgbm1, libdrm2, libwayland-client0, libwayland-egl1, libpulse0, libasound2t64, ca-certificates
Description: Watch together with voice chat
 A Couchmates Hub client with synchronized playback. Video requires Wayland.
CONTROL
chmod -R u+rwX,go+rX,go-w "$stage"
dpkg-deb --root-owner-group -Zzstd -z9 --build "$stage" "build/linux/couchmates_${version}_amd64.deb"
