#!/bin/bash
# Run from the project root only after the final archive has passed validation.
set -euo pipefail
keep=${1:?Expected the newly built archive}
[[ -d dist && ! -L dist && -f "$keep" && ! -L "$keep" ]] || exit 1
pattern='^dist/Orbit-([0-9]+\.[0-9]+\.[0-9]+)(-dev\.[0-9]+)?-macOS-arm64(-development)?\.zip$'
[[ "$keep" =~ $pattern ]] || exit 1
version=${BASH_REMATCH[1]}
development=${BASH_REMATCH[3]}
for archive in dist/Orbit-*-macOS-arm64*.zip; do
  [[ -f "$archive" && ! -L "$archive" && "$archive" != "$keep" ]] || continue
  [[ "$archive" =~ $pattern ]] || continue
  other=${BASH_REMATCH[1]}
  kind=${BASH_REMATCH[3]}
  # Development builds never remove release archives. Retain newer versions.
  if [[ -n "$development" && -z "$kind" ]]; then continue; fi
  if [[ "$other" == "$version" && -z "$kind" ]]; then continue; fi
  [[ $(printf '%s\n' "$version" "$other" | LC_ALL=C sort -V | tail -1) == "$version" ]] || continue
  rm -f "$archive"
done
