#!/bin/bash
set -eu
cd "$(dirname "$0")/.."
export DEVKITPRO="${DEVKITPRO:-/opt/devkitpro}"
export PATH="$DEVKITPRO/devkitA64/bin:$DEVKITPRO/tools/bin:$PATH"
out="$PWD/target/companions"
mkdir -p "$out"
# GCC specs expand paths before tokenization. Use a space-free working dir.
work="$(mktemp -d /tmp/orbit-link.XXXXXX)"
trap 'rm -rf "$work"' EXIT
src="$PWD/companion/orbit.rs"
for model in 1 2; do
  cfg=(--cfg switch1)
  if [ "$model" = 1 ]; then
    sdk="${LIBNX:-$DEVKITPRO/libnx}"
    lib=nx
  else
    sdk="$DEVKITPRO/libounce"
    cfg=(--cfg switch2)
    lib=ounce
  fi
  name="OrbitLink-Switch$model"
  ln -s "$sdk" "$work/$lib"
  sed "s@%:getenv(DEVKITPRO /lib[^)]*/switch.ld)@$work/$lib/switch.ld@" "$sdk/switch.specs" > "$work/link.specs"
  rustup run stable rustc --edition=2024 --target=aarch64-unknown-none -C opt-level=s -C panic=abort -C relocation-model=pic --emit=obj "${cfg[@]}" "$src" -o "$work/link.o"
  aarch64-none-elf-gcc -march=armv8-a+crc+crypto -mtp=soft -fPIE -specs="$work/link.specs" "$work/link.o" -L"$sdk/lib" -Wl,--start-group -l"$lib" -lc -lm -lgcc -Wl,--end-group -o "$out/$name.elf"
  nacptool --create "Orbit Link - Switch $model" "Orbit" "0.2.1" "$work/app.nacp"
  icon="$sdk/default_icon.jpg"
  if test -f assets/Link.jpg; then icon=assets/Link.jpg; fi
  elf2nro "$out/$name.elf" "$out/$name.nro" --icon="$icon" --nacp="$work/app.nacp"
done
