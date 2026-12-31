#!/usr/bin/env bash
# Requires macOS and the local C fixture built by scripts/test-wireless.sh.
# Restrict this test to synthetic mounts. Never select the connected-card tests.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -s) == Darwin && -x target/fixture-files ]] || {
  echo 'Run bash scripts/test-wireless.sh on a Mac first.' >&2
  exit 1
}
cargo test --locked --release --bin orbit-switch mount::webdav::tests
cargo test --locked --release --bin orbit-switch -- --ignored --test-threads=1 \
  finder_usb_mount finder_wireless_mount mount::tests::mounted_fixture mount::tests::mounted_large_file
