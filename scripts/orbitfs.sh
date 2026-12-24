#!/bin/bash
# Sourced by macos.sh after signing the nested Sparkle framework.
embed_orbitfs() {
  local team profile extension config
  extension="$app/Contents/Extensions/OrbitFS.appex"
  local -a settings
  if [[ $mode == release ]]; then
    team=$(codesign -dv "$app/Contents/Frameworks/Sparkle.framework" 2>&1 | sed -n 's/^TeamIdentifier=//p')
    profile="${ORBIT_FSKIT_PROFILE:?Set ORBIT_FSKIT_PROFILE to the extension Developer ID .provisionprofile path}"
    security cms -D -i "$profile" > "$stage/module-profile.plist"
    local check="$stage/module-profile.plist"
    test "$(plutil -extract ProvisionsAllDevices raw "$check")" = true
    test "$(/usr/libexec/PlistBuddy -c 'Print :Entitlements:com.apple.developer.fskit.fsmodule' "$check")" = true
    test "$(/usr/libexec/PlistBuddy -c 'Print :Entitlements:com.apple.application-identifier' "$check")" = "$team.$bundle_id.filesystem"
    config=Release
    settings=(CODE_SIGNING_ALLOWED=NO)
  else
    team="${ORBIT_DEVELOPMENT_TEAM:-}"
    if [[ -z "$team" ]]; then
      echo 'Development build without Finder integration. Set ORBIT_DEVELOPMENT_TEAM for FSKit.'
      return
    fi
    config=Debug
    settings=(CODE_SIGN_STYLE=Automatic)
    sign_args=(--force --options runtime --sign "${ORBIT_DEVELOPMENT_IDENTITY:-Apple Development}" --timestamp=none)
  fi
  command -v xcodegen >/dev/null || { echo 'Install XcodeGen to build OrbitFS.' >&2; return 1; }
  (cd native && xcodegen generate)
  env -u MACOSX_DEPLOYMENT_TARGET xcodebuild -quiet -project native/OrbitFS.xcodeproj \
    -scheme OrbitFS -configuration "$config" -destination 'generic/platform=macOS' \
    -derivedDataPath "$stage/OrbitFSBuild" "DEVELOPMENT_TEAM=$team" \
    "MARKETING_VERSION=$version" "${settings[@]}" build
  mkdir -p "$app/Contents/Extensions"
  ditto "$stage/OrbitFSBuild/Build/Products/$config/OrbitFS.appex" "$extension"
  if [[ $mode == release ]]; then
    cp "$profile" "$extension/Contents/embedded.provisionprofile"
    local ent="$stage/filesystem.entitlements"
    cp native/OrbitFS.entitlements "$ent"
    /usr/libexec/PlistBuddy -c "Add :com.apple.application-identifier string $team.$bundle_id.filesystem" "$ent"
    /usr/libexec/PlistBuddy -c "Add :com.apple.developer.team-identifier string $team" "$ent"
    codesign "${sign_args[@]}" --entitlements "$ent" "$extension"
  fi
  test -s "$extension/Contents/embedded.provisionprofile"
  codesign --verify --strict "$extension"
}
