#!/bin/bash
set -eu
cd "$(dirname "$0")/.."
export DEVKITPRO="${DEVKITPRO:-/opt/devkitpro}"
export PATH="$DEVKITPRO/devkitA64/bin:$DEVKITPRO/tools/bin:$PATH"
export RUSTC="$(rustup which --toolchain stable rustc)"
mode="${1:-offline}"
case "$mode" in
  offline) out="$PWD/target/companions"; models="1 2";;
  preview) out="$PWD/target/preview"; models=2;;
  online) out="$PWD/target/online"; models="1 2";;
  *) echo 'Usage: build-link.sh [offline|preview|online]' >&2; exit 1;;
esac
version=$(sed -n 's/^version = "\(.*\)"/\1/p' companion/Cargo.toml)
mkdir -p "$out"
# GCC specs expand paths before tokenization. Use a space-free working dir.
work="$(mktemp -d /tmp/orbit-link.XXXXXX)"
trap 'rm -rf "$work"' EXIT
for model in $models; do
  features=""
  if [ "$mode" != offline ]; then features="$mode"; fi
  if [ "$model" = 1 ]; then
    sdk="${LIBNX:-$DEVKITPRO/libnx}"
    lib=nx
  else
    sdk="$DEVKITPRO/libounce"
    features="${features:+$features,}switch2"
    lib=ounce
  fi
  name="OrbitLink-Switch$model"
  title="Orbit Link - Switch $model"
  if [ "$mode" = preview ]; then title="Orbit Link Preview"; fi
  # Check Rust FFI assumptions against each installed SDK without compiling
  # or linking any C application code.
  aarch64-none-elf-gcc -D__SWITCH__ -I"$sdk/include" -I"$sdk/external/bsd/include" -fsyntax-only -x c - <<'ABI'
#include <switch.h>
#include <fcntl.h>
_Static_assert(sizeof(Framebuffer)<=256 && _Alignof(Framebuffer)<=16, "fb storage");
_Static_assert(O_EXCL==0x800 && O_CREAT==0x200 && O_WRONLY==1,"open flags");
_Static_assert(sizeof(PadState)==56,"Pad");
#include <sys/socket.h>
#include <netinet/in.h>
#include <netdb.h>
_Static_assert(sizeof(SslContext)<=128 && _Alignof(SslContext)<=16 && sizeof(SslConnection)<=128 && _Alignof(SslConnection)<=16,"ssl");
_Static_assert(sizeof(struct hostent)==32 && sizeof(struct sockaddr_in)==16,"socket");
_Static_assert(sizeof(struct timeval)==16 && AF_INET==2 && SOCK_STREAM==1,"timeout");
_Static_assert(NifmInternetConnectionStatus_Connected==4 && SslVersion_TlsV12==32 && (SslVerifyOption_PeerCa|SslVerifyOption_HostName|SslVerifyOption_DateCheck)==7,"ssl opts");
ABI
  ln -s "$sdk" "$work/$lib"
  sed "s@%:getenv(DEVKITPRO /lib[^)]*/switch.ld)@$work/$lib/switch.ld@" "$sdk/switch.specs" > "$work/link.specs"
  CARGO_TARGET_AARCH64_UNKNOWN_NONE_RUSTFLAGS="-C relocation-model=pic --remap-path-prefix=$HOME=/build" rustup run stable cargo rustc --locked --release --manifest-path companion/Cargo.toml \
    --lib --target aarch64-unknown-none --features "$features" --target-dir "$PWD/target/link-build" -- -C relocation-model=pic
  cp target/link-build/aarch64-unknown-none/release/liborbit_link.a "$work/liborbit.a"
  aarch64-none-elf-gcc -march=armv8-a+crc+crypto -mtp=soft -fPIE -specs="$work/link.specs" \
    -L"$sdk/lib" -Wl,-u,main,--gc-sections,--start-group "$work/liborbit.a" -l"$lib" -lc -lm -lgcc -Wl,--end-group -o "$out/$name.elf"
  aarch64-none-elf-nm "$out/$name.elf" > "$work/symbols"
  if [ "$mode" != online ] && grep -Eq ' T (sslInitialize|socketInitialize|nifmInitialize|gethostbyname|connect)$' "$work/symbols"; then
    echo "Unexpected network code in $name" >&2
    exit 1
  fi
  nacptool --create "$title" "Orbit" "$version" "$work/app.nacp"
  icon="$sdk/default_icon.jpg"
  if test -f assets/Link.jpg; then icon=assets/Link.jpg; fi
  elf2nro "$out/$name.elf" "$out/$name.nro" --icon="$icon" --nacp="$work/app.nacp"
done
