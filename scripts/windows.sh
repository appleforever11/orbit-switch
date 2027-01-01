#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
export RUSTFLAGS="--remap-path-prefix=$HOME=/build"
export CFLAGS_x86_64_pc_windows_gnu="-ffile-prefix-map=$HOME=/build"
cargo build --locked --release --bin orbit-switch --target x86_64-pc-windows-gnu
exe=target/x86_64-pc-windows-gnu/release/orbit-switch.exe
if LC_ALL=C grep -aFq "$HOME/" "$exe"; then echo 'Private path in build' >&2; exit 1; fi
mkdir -p dist
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
cp "$exe" "$dir/Orbit.exe"
mkdir -p "$dir/Orbit" "$dir/licenses"
cp packaging/console/Orbit-Switch{1,2}.nro "$dir/Orbit/"
cp companion/licenses/*.txt "$dir/licenses/"
awk '{printf "%s\r\n", $0}' scripts/windows-media.cmd >"$dir/Download Media Tools.cmd"
cp docs/windows-preview.md "$dir/README.md"
cp docs/ultrahand-handoff.txt "$dir/Ultrahand-Handoff.txt"
cp assets/*LICENSE.txt "$dir/"
out="$PWD/dist/Orbit-Desktop-Windows-11-x64-preview.2.zip"
(cd "$dir" && zip -qr -X -FS "$out" ./*)
unzip -t "$out"
shasum -a 256 "$out"
