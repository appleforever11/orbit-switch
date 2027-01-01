# Shipping Orbit on macOS

Build from a clean checkout on Apple silicon with the Rust toolchain, Xcode tools and both companion files. The app is written in Rust. The macOS module uses Sparkle's Objective-C interface through objc2. Linux builds have no updater dependency.

1. Increase the numeric package version in Cargo.toml and refresh Cargo.lock. Build the offline helpers with `scripts/build-companion.sh`. Follow the [console packaging guide](../packaging/console/README.md) to refresh the reviewed helper pair shared by both desktop packages. Run `cargo test --locked`, `cargo clippy --locked --all-targets -- -D warnings` and `node --test services/google/test.cjs`.
2. Use `scripts/macos.sh` for local development. It pins the [Sparkle release](https://github.com/sparkle-project/Sparkle/releases/tag/2.11.0), verifies the archive checksum and packages a development ZIP. Never distribute that ZIP.
3. A release requires a Developer ID Application identity, the matching private key for `packaging/macos/sparkle.pub` in the signing Mac's Keychain under the account `io.github.appleforever11.orbit-switch`, and access to Apple's notary service. Keep secure backups outside the repository. Do not generate a replacement Sparkle key for an existing channel. See [Sparkle's publishing instructions](https://sparkle-project.org/documentation/publishing/) for key rotation.
4. Set `ORBIT_SIGN_IDENTITY` to the signing certificate fingerprint. For notarization set `ORBIT_NOTARY_PROFILE` to an existing notarytool Keychain profile (default `OrbitNotary`), or use `ORBIT_NOTARY_KEY` for a local key file path, `ORBIT_NOTARY_KEY_ID` and, for team keys, `ORBIT_NOTARY_ISSUER`. Optional custom keychains use `ORBIT_SIGN_KEYCHAIN` and `ORBIT_NOTARY_KEYCHAIN`.
5. Run `scripts/macos.sh release arm64` and `scripts/macos.sh release x86_64` separately. The Intel package uses its own feed and built-in WebDAV. It signs nested components first, checks updater startup, submits to Apple, requires acceptance, staples the ticket, checks Gatekeeper on the unpacked result, then creates and verifies the signed feed and enclosure. Only use artifacts from a successful run. Keep submission records private.
6. Launch the extracted app. Verify the native update command, first-run prompt and offline support tools. Publish the exact final ZIP at the versioned URL in each generated appcast (Apple silicon `dist/appcast.xml`, Intel `dist/appcast-intel.xml`). Compare its downloaded SHA-256 to the local artifact. Copy both verified feeds byte for byte into `docs/` on main **after** uploading the ZIP. Verify the public feed, then check for updates in the installed app. Never edit a signed feed by hand.

For a fork, use a new bundle ID, feed URL, signing key and private service deployment. Change both endpoint references and the issue workflow guard. The public key in this repository cannot sign releases.

## Bundled Switch 2 service

Follow the [console build instructions](../packaging/console/README.md). Verify both app resources against their checksums and the Switch 2 service against its embedded bytes before publishing. Keep Intel development archives out of the Apple silicon update feed.

## Orbit Link

1. Bump the three-part numeric version in `companion/Cargo.toml` and update its lockfile. Run `cargo test --locked --manifest-path companion/Cargo.toml --features online` and repeat with `--features preview`. All three version components must fit in one byte.
2. Run `scripts/build-link.sh offline` for the two default NROs in `target/companions`. After verification, refresh packaging/console and its checksums for desktop packaging. Run `scripts/build-link.sh preview` for a separately labeled Switch 2 offline test build. The preview cannot be compiled with the online feature.
3. Build the separate experimental channel with `scripts/build-link.sh online`. Run `scripts/sign-link.sh` on the signing Mac. It uses the existing Orbit release account through Sparkle’s sign_update utility, which keeps the private key in Keychain. The pinned public key is in `packaging/macos/sparkle.pub`. Keep source, SDK notices and the Inter license with the downloads.
4. Commit the verified NRO and release.bin together under each `docs/updates/switchN` directory. The client accepts only HTTPS from raw.githubusercontent.com, HTTP 200 with an exact content length, and no redirects. Download both files after publication and repeat `companion/target/debug/examples/feed verify MODEL IMAGE MANIFEST` for each model. A cache mismatch fails verification and leaves the existing installation intact.

The public release.bin is a fixed 116 bytes. The first 52 bytes are the ASCII domain `ORBIT-LINK-1`, a one-byte console model, three version bytes, the little-endian 32-bit NRO length and a 32-byte SHA-256 digest. The remaining 64 bytes are an Ed25519 signature of that prefix. The verifier uses [ed25519-dalek’s strict verification](https://docs.rs/ed25519-dalek/2.2.0/ed25519_dalek/struct.VerifyingKey.html#method.verify_strict). The two channels use different paths, binaries and signatures. Only the experimental channel uses the network.

## Built-in Finder fallback

On macOS run bash scripts/test-wireless.sh followed by bash scripts/test-finder-webdav.sh. These use a virtual MTP device and a local wireless fixture with temporary cards. Repeat on macOS 15 before release, including Finder-launched file copies, an occupied destination and external eject. Paired mounts use the system WebDAV client. The extension is optional for MTP.

## Native Finder volume

The host still targets macOS 13. The embedded Swift extension needs macOS 26 or later for FSGenericURLResource. Install Xcode 26 or later and XcodeGen. Generate the extension project with `(cd native && xcodegen generate)`. Open it in Xcode to provision the File System Extension capability for the extension bundle ID. Use the same team as Orbit.

For local Finder testing, export `ORBIT_DEVELOPMENT_TEAM` and optionally `ORBIT_DEVELOPMENT_IDENTITY` before running `scripts/macos.sh`. Without a team the ad hoc host uses built-in WebDAV for Finder. For distribution, install a Developer ID provisioning profile for the extension with the FSKit module entitlement. Set `ORBIT_FSKIT_PROFILE` to the absolute path of its .provisionprofile file. The release script signs the extension before the host and fails if the profile is missing.

Install the packaged app and enable Orbit in File System Extensions. Check the active registration with `pluginkit -m -vv -i io.github.appleforever11.orbit-switch.filesystem`. Run `cargo test --locked --bin orbit-switch mount::tests::mounted_ -- --ignored --test-threads=1` against temporary local folders. With one Switch 2 connected, `cargo test --locked --bin orbit-switch connected_card -- --ignored` compares Orbit Link through the mounted volume and direct USB. The separate connected_native_copy test requires write opt-in and verifies a new disposable file by checksum before removing it. Verify that the mount reports orbitfs and fskit, survives idle reads, and disappears after eject.
