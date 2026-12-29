#!/usr/bin/env bash
# Called from a fresh macOS or Linux staging directory. Never glob the
# developer's build tree: it can also contain legacy or experimental NROs.
set -euo pipefail
cd "$(dirname "$0")/.."
dest=${1:?Expected a new staging directory for the two Orbit NROs}
[[ ! -e "$dest" && ! -L "$dest" ]] || { echo "Use a fresh Orbit staging directory." >&2; exit 1; }
scripts/build-companion.sh
nros=(target/companions/Orbit-Switch{1,2}.nro)
for nro in "${nros[@]}"; do
  [[ -f "$nro" && -s "$nro" && ! -L "$nro" ]] || { echo "Invalid helper $nro" >&2; exit 1; }
done
mkdir -p "$dest"
install -m644 "${nros[@]}" "$dest/"
