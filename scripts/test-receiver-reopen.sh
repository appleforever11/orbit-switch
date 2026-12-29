#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -s) == Darwin ]] || { echo 'Run in a macOS login session.' >&2; exit 1; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
app="$tmp/OrbitReopenTest.app"
mkdir -p "$app/Contents/MacOS"
cat > "$app/Contents/Info.plist" <<PLIST
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>local.orbit.reopen-test-$$</string>
<key>CFBundleExecutable</key><string>OrbitReopenTest</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>LSUIElement</key><true/>
</dict></plist>
PLIST
xcrun clang -fobjc-arc -fblocks -Wall -Wextra -Werror -mmacosx-version-min=13.0 \
    -framework Cocoa -framework Security native/tests/ReceiverReopen.m -o "$app/Contents/MacOS/OrbitReopenTest"
HOME="$tmp" CFFIXED_USER_HOME="$tmp" "$app/Contents/MacOS/OrbitReopenTest"
