#!/usr/bin/env bash
# Exercise packaging in isolation, without the Switch SDK, a device or dist.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/scripts" "$work/target/companions"
cp scripts/{build-link,package-companion}.sh "$work/scripts/"
cd "$work"
cat > scripts/build-companion.sh <<'BUILDER'
#!/usr/bin/env bash
set -euo pipefail
cd target/companions
echo one > Orbit-Switch1.nro
case ${FIXTURE:-normal} in
  normal) echo two > Orbit-Switch2.nro ;;
  fail) exit 1 ;;
  missing) rm -f Orbit-Switch2.nro ;;
  empty) : > Orbit-Switch2.nro ;;
  symlink) ln -sf OrbitLink-Switch2.nro Orbit-Switch2.nro ;;
esac
BUILDER
chmod +x scripts/build-companion.sh
for name in OrbitLink-Switch2 OrbitStorage OrbitStorage-Switch1 Orbit-Switch1 Orbit-Switch2; do
  echo stale > "target/companions/$name.nro"
done
dest="Orbit.app/Contents/Resources/Orbit"
scripts/package-companion.sh "$dest"
files=("$dest"/*)
[[ ${#files[@]} == 2 ]]
[[ $(cat "$dest/Orbit-Switch1.nro") == one ]]
[[ $(cat "$dest/Orbit-Switch2.nro") == two ]]
if scripts/package-companion.sh "$dest" 2>/dev/null; then exit 1; fi
for fixture in fail missing empty symlink; do
  if FIXTURE=$fixture scripts/package-companion.sh "$fixture/Orbit" 2>/dev/null; then exit 1; fi
  [[ ! -e "$fixture/Orbit" ]]
done
rm target/companions/Orbit-Switch{1,2}.nro
scripts/build-link.sh offline
cmp target/companions/Orbit-Switch1.nro "$dest/Orbit-Switch1.nro"
cmp target/companions/Orbit-Switch2.nro "$dest/Orbit-Switch2.nro"
echo "Companion packaging tests passed"
