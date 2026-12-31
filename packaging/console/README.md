# Bundled helpers

Distribute one NRO per model. The Switch 2 NRO contains the service. OrbitDrive.nso is a build input and a byte-for-byte reference for the desktop card verifier. Do not distribute it as a separate setup step. No keys, card receipts or preconfigured pairing go in this directory.

Use devkitA64, libnx, libounce, elf2nro, nacptool and stable Rust with the aarch64-unknown-none target. The service builder expects the pinned Git checkouts calbeeb/OunceDVR, its calbeeb/kaihen-dvr dependency in kaihen-patched and rushinzz/OunceControl under ORBIT_SOURCES. See scripts/build-dockless.sh for exact revisions. Monocypher 4.0.2 is included with its license.

From the repository root, rebuild the service with bash scripts/build-dockless.sh. After review copy target/dockless/OrbitDrive.nso here, then run scripts/build-companion.sh. Copy both target/companions/Orbit-Switch*.nro files here. Regenerate SHA256SUMS.txt in this folder using shasum -a 256 Orbit-Switch1.nro Orbit-Switch2.nro OrbitDrive.nso. Run scripts/test-wireless.sh on macOS and verify the final package. The separate experimental Link feed is independent of these helpers.

Run python3 scripts/check-bundle.py dist/Orbit-2.1.0-macOS-*-development.zip after packaging. This also checks the copies used by the setup wizard, model markers, local network description, version and console resource names.
