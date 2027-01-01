#!/usr/bin/env bash
# Run on the build host, including when cross-compiling the Intel archive.
set -euo pipefail
cd "$(dirname "$0")/.."
result=$(mktemp)
trap 'rm -f "$result"' EXIT
cargo test --locked --release --bin orbit-switch dockless::manager:: -- --format pretty | tee "$result"
# Cargo also exits successfully when a filter no longer matches any tests.
for check in signed_updates_preserve_only_the_expected_helper \
             claude_profile_survives_source_changes_only_for_its_verified_host \
             full_profiles_survive_updates_and_legacy_editors_but_respect_revocation \
             saved_input_requires_an_explicit_request_after_queue_or_transfer \
             saved_input_manual_pause_take_back_and_emergency_are_latched; do
    grep -Fq "::$check ... ok" "$result" || { echo "Missing successful profile test $check" >&2; exit 1; }
done
