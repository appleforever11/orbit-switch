# Offline console helpers

Orbit for macOS and both Linux packages include the same two optional console apps. Run `scripts/build-companion.sh` with devkitA64, libnx, libounce and the Rust aarch64-unknown-none target to regenerate the pair in target/companions. After reviewing both outputs, replace the two files here together and regenerate SHA256SUMS.txt. Packaging checks both hashes. This folder is independent of the Orbit Link update feed.
