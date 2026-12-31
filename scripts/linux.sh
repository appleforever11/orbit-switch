#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -s) == Linux && $(uname -m) == x86_64 ]] || { echo 'Run on x86-64 Linux.' >&2; exit 1; }
cargo build --locked --release --bin orbit-switch
version="$(awk -F'"' '/^version =/{print $2;exit}' Cargo.toml)"
dir=dist/Orbit-linux-x86_64
deb="$(mktemp -d)"
trap 'rm -rf "$deb"' EXIT
mkdir -p "$dir" "$deb/DEBIAN"
# Same offline helper pair as the signed macOS build. The desktop never
# installs them on a console without the user's explicit selection.
(cd packaging/console && sha256sum -c SHA256SUMS.txt)
for model in 1 2; do
  name="Orbit-Switch$model.nro"
  install -Dm644 "packaging/console/$name" "$dir/Orbit/$name"
  install -Dm644 "packaging/console/$name" "$deb/usr/share/orbit-switch/Orbit/$name"
done
install -m755 target/release/orbit-switch "$dir/orbit-switch"
cp assets/Orbit.png assets/*LICENSE.txt README.md "$dir/"
mkdir -p "$dir/docs/screenshots" "$dir/assets" "$dir/companion/licenses"
cp docs/{privacy,releasing,Orbit-2.0.1,Orbit-2.1.0,orbit-agent,capture-studio,usb-compatibility}.md "$dir/docs/"
cp assets/Orbit-192.png assets/*LICENSE.txt "$dir/assets/"
cp companion/licenses/*.txt "$dir/companion/licenses/"
cp docs/screenshots/*.jpg "$dir/docs/screenshots/"
(cd dist && zip -q -r -X -FS "Orbit-$version-linux-x86_64.zip" Orbit-linux-x86_64)
bash scripts/appimage.sh
install -Dm755 "$dir/orbit-switch" "$deb/usr/bin/orbit-switch"
install -Dm644 assets/Orbit.png "$deb/usr/share/icons/hicolor/1024x1024/apps/orbit-switch.png"
install -Dm644 assets/Orbit-192.png "$deb/usr/share/icons/hicolor/192x192/apps/orbit-switch.png"
install -Dm644 assets/Orbit.png "$deb/usr/share/pixmaps/orbit-switch.png"
install -Dm644 packaging/orbit-switch.desktop "$deb/usr/share/applications/orbit-switch.desktop"
install -Dm644 README.md "$deb/usr/share/doc/orbit-switch/README.md"
cp -R "$dir/assets" "$dir/docs" "$dir/companion" "$deb/usr/share/doc/orbit-switch/"
cat > "$deb/DEBIAN/control" <<CONTROL
Package: orbit-switch
Version: $version
Architecture: amd64
Maintainer: appleforever11 <125943047+appleforever11@users.noreply.github.com>
Section: utils
Priority: optional
Depends: ffmpeg, tesseract-ocr, tesseract-ocr-eng, xdg-utils, libc6 (>= 2.39), libgcc-s1, libxkbcommon0, libxkbcommon-x11-0, libvulkan1, libwayland-client0 | libx11-6
Recommends: xdg-desktop-portal, mesa-vulkan-drivers, gvfs-backends, gvfs-fuse, libglib2.0-bin
Description: Interactive gallery and USB homebrew companion for Switch and Switch 2
CONTROL
chmod 755 "$deb" "$deb/DEBIAN"
dpkg-deb --root-owner-group --build "$deb" "dist/orbit-switch_${version}_amd64.deb"
