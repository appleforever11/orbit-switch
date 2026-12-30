# Orbit 2.0.1 · Joy-Con 2 details and Linux downloads

**New to Orbit?** Choose **Set up Orbit** to walk through USB connection, loading the optional helper and granting your first agent access. Choose **Try demo** to explore all six tabs without hardware. Practice recording, reviewing clips, transferring files, restoring a sample update and stopping competing agents. Demo actions use in-memory data. Reopen either option from the sliders menu.

![The new user guide](screenshots/eclipse-welcome.jpg)

Choose **Console → Detached** to see the colored attachment rails. The left and right controllers turn inward to reveal the SL and SR keys, optical windows, connector contacts and player indicators. Rotate the model for a closer look at the shoulder buttons. See the [geometry reference](https://github.com/appleforever11/orbit-switch/blob/v2.0.1/docs/controller-reference.md).

![Detached Joy-Con 2 in Orbit](screenshots/joy-detached.jpg)

The shared 3D model also has lower thumbstick caps with softly domed centers, finer face-button legends, revised button spacing and reshaped L, R, ZL and ZR controls. The kickstand now wraps around the rounded lower shell beside the vent grilles and recessed USB-C port. These changes affect the desktop preview only. No console update is required.

## Downloads

- [Linux AppImage](https://github.com/appleforever11/orbit-switch/releases/download/v2.0.1/Orbit-2.0.1-x86_64.AppImage) — make it executable with `chmod +x Orbit-2.0.1-x86_64.AppImage`, then launch it. Without FUSE, use `APPIMAGE_EXTRACT_AND_RUN=1 ./Orbit-2.0.1-x86_64.AppImage`.
- [Linux binary ZIP](https://github.com/appleforever11/orbit-switch/releases/download/v2.0.1/Orbit-2.0.1-linux-x86_64.zip) — extract the complete folder and run `./orbit-switch`. The ZIP replaces the tarball for this release.
- [Ubuntu AMD64 DEB](https://github.com/appleforever11/orbit-switch/releases/download/v2.0.1/orbit-switch_2.0.1_amd64.deb) — install with your software center or apt.
- [macOS Apple silicon ZIP](https://github.com/appleforever11/orbit-switch/releases/download/v2.0.1/Orbit-2.0.1-macOS-arm64.zip) — signed and notarized.
- [SHA-256 checksums](https://github.com/appleforever11/orbit-switch/releases/download/v2.0.1/SHA256SUMS.txt)

Linux builds target x86-64 with glibc 2.39 or newer. The portable packages use system graphics libraries, FFmpeg 5.1 or newer for video, Tesseract with English data for OCR, and xdg-utils to open files. The AppImage caches the verified executable and helpers in the user cache so separate launches can share one USB receiver.

Finish transfers and recordings before updating. Quit the old app and receiver and restart MCP clients with the same installation.
