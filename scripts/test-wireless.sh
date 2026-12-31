#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p target
src=companion/dockless
python3 scripts/embed-service.py target/payload.h
# Add a synthetic previous build to the temporary host harness only.
python3 - <<'HARNESS'
from pathlib import Path
import hashlib
p=Path('target/payload.h')
p.write_text(p.read_text().replace('prior_builds[] = {','prior_builds[] = {\n{6,{'+','.join(map(str,hashlib.sha256(b"legacy").digest()))+'}},'))
HARNESS
cc -Wall -Wextra -Werror -Itarget -Icompanion/setup companion/tests/transaction.c -o target/transaction
result=$(target/transaction)
echo "$result"
[[ $result == "PASS /private/tmp/orbit-fixture-"?????? ]]
rm -r "${result#PASS }"
export ORBIT_SETUP_TEST_HARNESS="$PWD/target/transaction"
sed '/^#include <switch/d' "$src/wifi.h" >target/fixture-wifi.h
sed '/^#include <switch/d' "$src/exchange.h" >target/exchange.h
sed '/^#include <switch/d' "$src/wireless.c" >target/fixture-wireless.c
for name in fixture files; do
    out=target/fixture
    if [[ $name == files ]]; then out=target/fixture-files; fi
    cc -O2 -Wno-deprecated-declarations -Itarget -I"$src/vendor" -I"$src" companion/tests/"$name".c "$src/vendor/monocypher.c" -o "$out"
done
cargo test --locked --release --bin orbit-switch -- --ignored paired_video paired_files pairing::tests
