#!/usr/bin/env bash
# Publish only the explicit online edition to the online update channel.
set -euo pipefail
cd "$(dirname "$0")/.."
account=io.github.appleforever11.orbit-switch
tools="${SPARKLE_BIN:-$HOME/Library/Caches/$account/sparkle-2.11.0/bin}"
test "$("$tools/generate_keys" --account "$account" -p)" = "$(cat packaging/macos/sparkle.pub)"
stage=$(mktemp -d /tmp/orbit-feed.XXXXXXXX)
trap 'rm -rf "$stage"' EXIT
cargo build --locked --manifest-path companion/Cargo.toml --features online --example feed
feed=companion/target/debug/examples/feed
for model in 1 2; do
    dir="$stage/switch$model"
    mkdir "$dir"
    image="target/online/OrbitLink-Switch$model.nro"
    LC_ALL=C grep -aqF 'raw.githubusercontent.com' "$image" || { echo "Online binary required" >&2; exit 1; }
    cp "$image" "$dir/OrbitLink.nro"
    "$feed" prepare "$model" "$dir/OrbitLink.nro" "$stage/payload.bin"
    sig="$("$tools/sign_update" --account "$account" -p "$stage/payload.bin")"
    "$tools/sign_update" --account "$account" --verify "$stage/payload.bin" "$sig"
    cat "$stage/payload.bin" > "$dir/release.bin"
    printf '%s' "$sig" | base64 -D >> "$dir/release.bin"
    "$feed" verify "$model" "$dir/OrbitLink.nro" "$dir/release.bin"
done
for model in 1 2; do
    mkdir -p "docs/updates/switch$model"
    install -m644 "$stage/switch$model/"{OrbitLink.nro,release.bin} "docs/updates/switch$model/"
done
