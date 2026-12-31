#!/usr/bin/env bash
# Build one offline Orbit application for each supported SDK. The same Rust
# framebuffer and C transport run on both. No files are deployed by this script.
set -euo pipefail
cd "$(dirname "$0")/.."
export DEVKITPRO="${DEVKITPRO:-/opt/devkitpro}"
export PATH="$DEVKITPRO/devkitA64/bin:$DEVKITPRO/tools/bin:$PATH"
unset MACOSX_DEPLOYMENT_TARGET RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
export RUSTC="$(rustup which --toolchain stable rustc)"
version=$(cat companion/VERSION)
out="$PWD/target/companions"
mkdir -p "$out"
# GCC rewrites the linker specification before tokenization. Use space-free
# paths for the SDK and intermediate outputs even inside a spaced checkout.
work=$(mktemp -d /tmp/orbit-companion.XXXXXX)
trap 'rm -rf "$work"' EXIT
python3 scripts/embed-service.py "$work/payload.h"
for model in 1 2; do
  features=unified
  extra=()
  if [[ $model == 1 ]]; then
    sdk="${LIBNX:-$DEVKITPRO/libnx}"
    if [[ -z "${LIBNX:-}" && ! -d "$sdk" && -d .local/oled-libnx ]]; then
      sdk="$PWD/.local/oled-libnx"
    fi
    lib=nx
    extra=(-I"$DEVKITPRO/portlibs/switch/include" -L"$DEVKITPRO/portlibs/switch/lib" -lz)
  else
    sdk="$DEVKITPRO/libounce"
    lib=ounce
    features+=,switch2
    extra=(-D__SWITCH2__ companion/setup/menu.c -Icompanion/setup -I"$work")
  fi
  [[ -f "$sdk/lib/lib$lib.a" && -f "$sdk/switch.specs" ]] || {
    echo "Missing Switch $model SDK in $sdk" >&2
    exit 1
  }
  sdk=$(cd "$sdk" && pwd)
  ln -s "$sdk" "$work/$lib"
  sed "s@%:getenv(DEVKITPRO /lib[^)]*/switch.ld)@$work/$lib/switch.ld@" "$sdk/switch.specs" > "$work/link.specs"
  CARGO_TARGET_AARCH64_UNKNOWN_NONE_RUSTFLAGS="-C relocation-model=pic --remap-path-prefix=$HOME=/build" \
    rustup run stable cargo rustc --locked --release --manifest-path companion/Cargo.toml \
    --lib --target aarch64-unknown-none --features "$features" --target-dir "$PWD/target/companion-build" -- -C relocation-model=pic
  cp target/companion-build/aarch64-unknown-none/release/liborbit_link.a "$work/dashboard.a"
  aarch64-none-elf-gcc -DORBIT_MODEL="$model" -O2 -Wall -Wextra -Werror -D__SWITCH__ \
    -I"$sdk/include" -I"$sdk/external/bsd/include" -march=armv8-a+crc+crypto -mtp=soft \
    -fPIE -specs="$work/link.specs" -L"$sdk/lib" companion/storage.c \
    -Wl,--gc-sections,--start-group "$work/dashboard.a" -l"$lib" "${extra[@]}" \
    -lc -lm -lgcc -Wl,--end-group -o "$work/app.elf"
  aarch64-none-elf-nm "$work/app.elf" > "$work/symbols"
  if grep -Eq ' T (sslInitialize|socketInitialize|nifmInitialize|gethostbyname|connect|setsysSet.*|appletWriteThemeStorage)$' "$work/symbols"; then
    echo "Unexpected network or system theme write code in Orbit for Switch $model" >&2
    exit 1
  fi
  nacptool --create 'Orbit' "Orbit - Switch $model" "$version" "$work/app.nacp"
  elf2nro "$work/app.elf" "$work/Orbit-Switch$model.nro" --icon=assets/Link.jpg --nacp="$work/app.nacp"
done
# A failed second build must not silently replace half of an existing pair.
for model in 1 2; do
  install -m644 "$work/Orbit-Switch$model.nro" "$out/Orbit-Switch$model.nro"
done
