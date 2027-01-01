#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
export RUSTFLAGS="--remap-path-prefix=$HOME=/build"
export CFLAGS_x86_64_pc_windows_gnu="-ffile-prefix-map=$HOME=/build"
cargo build --locked --release --features windows-preview --bin orbit-windows --target x86_64-pc-windows-gnu
exe=target/x86_64-pc-windows-gnu/release/orbit-windows.exe
if LC_ALL=C grep -aFq "$HOME/" "$exe"; then echo 'Private path in build' >&2; exit 1; fi
mkdir -p dist
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
cp "$exe" "$dir/Orbit.exe"
cp docs/windows-preview.md "$dir/README.md"
cp docs/ultrahand-handoff.txt "$dir/Ultrahand-Handoff.txt"
cp assets/*LICENSE.txt "$dir/"
out="$PWD/dist/Orbit-Windows-11-x64-files-preview.1.zip"
(cd "$dir" && zip -q -X -FS "$out" ./*)
unzip -t "$out"
shasum -a 256 "$out"
