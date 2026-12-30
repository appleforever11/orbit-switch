#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(awk -F'"' '/^version =/{print $2;exit}' Cargo.toml)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
root="$work/Orbit.AppDir"
mkdir -p "$root/usr/lib/orbit/Orbit" "$root/usr/bin"
install -m755 packaging/AppRun "$root/AppRun"
install -m644 packaging/orbit-switch.desktop "$root/"
install -m644 assets/Orbit.png "$root/orbit-switch.png"
ln -s orbit-switch.png "$root/.DirIcon"
ln -s ../../AppRun "$root/usr/bin/orbit-switch"
cp -R dist/Orbit-linux-x86_64/. "$root/usr/lib/orbit/"
(cd "$root/usr/lib/orbit" && sha256sum orbit-switch Orbit/*.nro >manifest.sha256)
# Official static Type 2 runtime. Fail closed if upstream replaces the asset.
curl --proto '=https' --proto-redir '=https' -fLsS --retry 3 https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64 -o "$work/runtime"
echo "617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46  $work/runtime" | sha256sum -c -
mksquashfs "$root" "$work/payload" -noappend -all-root -comp gzip -no-progress
out="dist/Orbit-$version-x86_64.AppImage"
cat "$work/runtime" "$work/payload" >"$out"
chmod 755 "$out"
