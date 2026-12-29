#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -s) == Darwin && $(uname -m) == arm64 ]] || { echo 'Build on an Apple silicon Mac.' >&2; exit 1; }
mode="${1:-development}"
[[ "$mode" == development || "$mode" == release ]] || { echo "Usage: $0 [development|release]" >&2; exit 1; }
version="$(awk -F'"' '/^version =/{print $2;exit}' Cargo.toml)"
export MACOSX_DEPLOYMENT_TARGET=13.0
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build"
cargo build --release --locked --bin orbit-switch
mkdir -p dist
# File providers can attach Finder metadata to bundles inside synced checkouts.
# Stage and verify outside the checkout, then export only the clean archive.
stage="$(mktemp -d "${TMPDIR:-/tmp}/orbit-package.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
icons="$stage/Orbit.iconset"
app="$stage/Orbit.app"
resources="$app/Contents/Resources"
mkdir -p "$resources/Orbit"
(cd packaging/console && shasum -a 256 -c SHA256SUMS.txt)
install -m644 packaging/console/Orbit-Switch{1,2}.nro "$resources/Orbit/"
source scripts/sparkle.sh
mkdir -p "$icons" "$resources/Notices" "$app/Contents/MacOS"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" assets/Orbit.png --out "$icons/icon_${size}x${size}.png" >/dev/null
  sips -z "$((size * 2))" "$((size * 2))" assets/Orbit.png --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$resources/Orbit.icns"
install -m755 target/release/orbit-switch "$app/Contents/MacOS/Orbit"
install -m644 companion/licenses/*.txt assets/*LICENSE.txt "$resources/Notices/"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleIdentifier</key><string>io.github.appleforever11.orbit-switch</string>
    <key>CFBundleName</key><string>Orbit</string>
    <key>CFBundleDisplayName</key><string>Orbit</string>
    <key>CFBundleExecutable</key><string>Orbit</string>
    <key>CFBundleIconFile</key><string>Orbit.icns</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
    <key>SUFeedURL</key><string>https://raw.githubusercontent.com/appleforever11/orbit-switch/main/docs/appcast.xml</string>
    <key>SUPublicEDKey</key><string>$public_key</string>
    <key>SUVerifyUpdateBeforeExtraction</key><true/>
    <key>SURequireSignedFeed</key><true/>
    <key>SURequireFeedBundleIdentifier</key><true/>
    <key>SUEnableAutomaticChecks</key><true/>
    <key>SUAutomaticallyUpdate</key><false/>
    <key>SUSendsSystemProfile</key><false/>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSPrincipalClass</key><string>NSApplication</string>
    <key>NSUSBUsageDescription</key><string>Orbit uses USB to find your console, copy files you choose, read controller colors, preview dockless video and send controller input when enabled.</string>
    <key>NSRemovableVolumesUsageDescription</key><string>Orbit looks for Switch SD cards and copies the files you choose.</string>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
embed_sparkle
source scripts/orbitfs.sh
embed_orbitfs
codesign "${sign_args[@]}" "$app"
codesign --verify --deep --strict --verbose=2 "$app"
"$app/Contents/MacOS/Orbit" --verify-updater
zip="dist/Orbit-$version-macOS-arm64.zip"
if [[ $mode == release ]]; then
  notarize
else
  zip="${ORBIT_DEVELOPMENT_OUTPUT:-dist}/Orbit-$version-macOS-arm64-development.zip"
  echo "Signed local development build. No notarization."
fi
ditto -c -k --norsrc --keepParent "$app" "$stage/final.zip"
ditto -x -k "$stage/final.zip" "$stage/export"
codesign --verify --deep --strict --verbose=2 "$stage/export/Orbit.app"
for model in 1 2; do
  name="Orbit-Switch$model.nro"
  cmp "$resources/Orbit/$name" "$stage/export/Orbit.app/Contents/Resources/Orbit/$name"
done
if [[ $mode == release ]]; then
  xcrun stapler validate "$stage/export/Orbit.app"
  spctl --assess -vv --type execute "$stage/export/Orbit.app"
fi
mv "$stage/final.zip" "$zip"
if [[ $mode == release && ${ORBIT_LOCAL_ONLY:-0} != 1 ]]; then
  make_feed
  scripts/clean-macos-packages.sh "$zip"
fi
echo "Created $zip"
