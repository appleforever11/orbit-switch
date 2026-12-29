#!/usr/bin/env bash
# Exercise the production AppKit bridge in a standalone, nonactivating process.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -s) == Darwin ]] || { echo 'Run this test in a macOS login session.' >&2; exit 1; }
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
xcrun --sdk macosx clang -fobjc-arc -fblocks -Wall -Wextra -Werror \
  -mmacosx-version-min=13.0 -framework Cocoa native/tests/Settings.m -o "$stage/OrbitSettingsTest"
HOME="$stage" CFFIXED_USER_HOME="$stage" "$stage/OrbitSettingsTest"
