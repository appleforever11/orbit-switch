#!/usr/bin/env bash
# Sourced by macos.sh after creation of its temporary staging directory.
sparkle_version=2.11.0
sparkle_hash=34940e60a4f8a0b1c3bcbb8a6ecc15a0708b55d0b667e9a3bfc732df354bb89e
bundle_id=io.github.appleforever11.orbit-switch
cache="$HOME/Library/Caches/$bundle_id/sparkle-$sparkle_version"
sparkle="$stage/sparkle"
mkdir -p "$cache" "$sparkle"
if ! test -s "$cache/distribution.tar.xz"; then
  curl -fsSL --retry 2 --proto '=https' --proto-redir '=https' \
    "https://github.com/sparkle-project/Sparkle/releases/download/$sparkle_version/Sparkle-$sparkle_version.tar.xz" \
    -o "$stage/distribution.tar.xz"
  mv "$stage/distribution.tar.xz" "$cache/distribution.tar.xz"
fi
cp "$cache/distribution.tar.xz" "$stage/sparkle.tar.xz"
(cd "$stage" && echo "$sparkle_hash  sparkle.tar.xz" | shasum -a 256 -c -)
tar -xf "$stage/sparkle.tar.xz" -C "$sparkle" Sparkle.framework LICENSE bin
public_key="$(cat packaging/macos/sparkle.pub)"
[[ "$public_key" =~ ^[A-Za-z0-9+/]{43}=$ ]] || { echo "Invalid Sparkle public key" >&2; exit 1; }
sign_args=(--force --options runtime)
if [[ $mode == release ]]; then
  : "${ORBIT_SIGN_IDENTITY:?Set a Developer ID Application name or fingerprint}"
  sign_args+=(--sign "$ORBIT_SIGN_IDENTITY" --timestamp)
  if [[ -n ${ORBIT_SIGN_KEYCHAIN:-} ]]; then
    sign_args+=(--keychain "$ORBIT_SIGN_KEYCHAIN")
  fi
  test "$("$sparkle/bin/generate_keys" -p --account "$bundle_id")" = "$public_key" || {
    echo "The Sparkle key in Keychain does not match this app." >&2; exit 1;
  }
else
  sign_args+=(--sign - --timestamp=none)
fi

embed_sparkle() {
  local fw="$app/Contents/Frameworks/Sparkle.framework"
  mkdir -p "$app/Contents/Frameworks"
  ditto --norsrc "$sparkle/Sparkle.framework" "$fw"
  install -m644 "$sparkle/LICENSE" "$resources/Notices/Sparkle-LICENSE.txt"
  # This is a hardened, unsandboxed application. Do not package unused
  # sandbox-only XPC services, Swift modules, or development headers.
  rm -rf "$fw"/{Headers,PrivateHeaders,Modules,XPCServices} \
         "$fw"/Versions/B/{Headers,PrivateHeaders,Modules,XPCServices}
  codesign "${sign_args[@]}" "$fw/Versions/B/Autoupdate"
  codesign "${sign_args[@]}" "$fw/Versions/B/Updater.app"
  codesign "${sign_args[@]}" "$fw"
}

notarize() {
  local auth=()
  if [[ -n ${ORBIT_NOTARY_KEY:-} ]]; then
    auth=(--key "$ORBIT_NOTARY_KEY" --key-id "${ORBIT_NOTARY_KEY_ID:?Missing key ID}")
    if [[ -n ${ORBIT_NOTARY_ISSUER:-} ]]; then auth+=(--issuer "$ORBIT_NOTARY_ISSUER"); fi
  else
    auth=(--keychain-profile "${ORBIT_NOTARY_PROFILE:-OrbitNotary}")
    if [[ -n ${ORBIT_NOTARY_KEYCHAIN:-} ]]; then auth+=(--keychain "$ORBIT_NOTARY_KEYCHAIN"); fi
  fi
  codesign -dv --verbose=4 "$app" 2>"$stage/identity.txt"
  grep -q '^Authority=Developer ID Application:' "$stage/identity.txt" || {
    echo "A Developer ID Application signature is required." >&2; exit 1;
  }
  grep -q '^Timestamp=' "$stage/identity.txt"
  ditto -c -k --norsrc --keepParent "$app" "$stage/submission.zip"
  xcrun notarytool submit "$stage/submission.zip" "${auth[@]}" --wait \
    --output-format json >"dist/notary-$version-$arch.json"
  plutil -p "dist/notary-$version-$arch.json"
  test "$(plutil -extract status raw "dist/notary-$version-$arch.json")" = Accepted
  xcrun stapler staple "$app"
  xcrun stapler validate "$app"
  spctl --assess -vv --type execute "$app"
}

make_feed() {
  # The archive must be byte-for-byte identical to the one uploaded to GitHub.
  local feed="$stage/updates" url="https://github.com/appleforever11/orbit-switch/releases/download/v$version/"
  mkdir "$feed"
  cp "$zip" "$feed/"
  "$sparkle/bin/generate_appcast" --account "$bundle_id" --download-url-prefix "$url" "$feed"
  local signature
  signature="$(xmllint --xpath 'string(//enclosure/@*[local-name()="edSignature"])' "$feed/appcast.xml")"
  test "$(xmllint --xpath 'string(//enclosure/@url)' "$feed/appcast.xml")" = "$url$(basename "$zip")"
  test "$(xmllint --xpath 'string(//*[local-name()="bundleIdentifier"])' "$feed/appcast.xml")" = "$bundle_id"
  "$sparkle/bin/sign_update" --account "$bundle_id" --verify "$zip" "$signature"
  "$sparkle/bin/sign_update" --account "$bundle_id" --verify "$feed/appcast.xml"
  cp "$feed/appcast.xml" "dist/$feed_name"
  shasum -a 256 "$zip"
  echo "Verify the published archive before advancing docs/$feed_name from dist/$feed_name."
}
