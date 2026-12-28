<p align="center"><img src="assets/Orbit-192.png" width="112" height="112" alt="Orbit app icon"></p>
<h1 align="center">Orbit</h1>
<p align="center">A 3D console gallery, gameplay recorder and USB companion for Nintendo Switch and Switch 2</p>
<p align="center">
  <a href="https://github.com/appleforever11/orbit-switch/releases/latest"><strong>Download for macOS and Linux</strong></a> ·
  <a href="#twilight-gallery">Screenshots</a> ·
  <a href="#read-an-attached-pair">Orbit Link</a> ·
  <a href="https://github.com/appleforever11/orbit-switch/tree/main/docs/brand">Media kit</a> ·
  <a href="https://github.com/appleforever11/orbit-switch/issues">Report a problem</a>
</p>

![Orbit on macOS with a Switch 2 in the Twilight studio and the microSD card mounted in Finder](docs/screenshots/twilight-connected.jpg)

<p align="center"><em>Switch 2 connected over USB · Twilight lighting · macOS</em></p>

I built Orbit to put my Nintendo Switch and Switch 2 in a 3D studio and manage their homebrew files from the same window. The desktop app is written in Rust with egui and wgpu. The optional Orbit Link companion is Rust linked against libnx or libounce.

I used OpenAI Codex for AI assistance with writing and testing Orbit’s code.

## New in 1.2.0 · Play, record and transfer over one USB-C cable

**The new live view** puts USB file exchange and the microSD browser above the game. Watch the picture rate, USB traffic and game audio level while you play, or go full screen. Open **Connect a console → Agent control · Dockless USB-C** on an Apple silicon Mac to get started.

| Capture Studio | AI agents | USB file access |
| --- | --- | --- |
| Record MP4 with stereo game audio. Enable **Instant Replay** to save up to the last 30, 60 or 120 seconds. | Connect **25 built-in MCP tools** with a setup prompt for Codex, Claude or ChatGPT. Grant viewing, controller input, recording and file access separately. | Send a file or bring one back during 720p60 gameplay. Browse the card with a paired service. |

I saved a **30-second Zelda replay with 1,800 frames** and zero reported encoder drops. In a separate test, I verified uploads and downloads during 720p60 gameplay. I recommend 720p60 for concurrent transfers because I saw stalls at 1080p.

**Requirements** · Capture and MCP are Mac-only. Gameplay needs a compatible Switch 2 running Orbit Combo. Stock USB and Orbit Link alone cannot provide capture. Combo 1 uses `/Orbit` during gameplay. ChatGPT requires a supported workspace and authorized tunnel.

[What's new](docs/Orbit-1.2.0.md) · [Set up Capture Studio](docs/capture-studio.md) · [Copy an AI setup prompt](docs/orbit-agent.md)

## Install

| Platform | Download | How to run |
| --- | --- | --- |
| macOS 13 or later on Apple silicon | macOS arm64 ZIP | Unzip and copy Orbit to Applications. Public releases are Developer ID signed, notarized by Apple and stapled. |
| Ubuntu 24.04 on x86-64 | amd64 DEB | Install the local package with your software center. Open Orbit from the app launcher. |
| Linux x86-64 with glibc 2.39 or later | Linux tar.gz | Extract the folder and run `./orbit-switch` from inside it. Install a Vulkan driver, libxkbcommon and libxkbcommon-x11. |

I publish SHA-256 checksums alongside the downloads. **Orbit Link is optional.** The Mac app includes offline NROs for both models. Linux users can download [Orbit Link separately](companion/README.md).

## Getting started

On first launch, choose **Don’t Share** or **Share** for optional usage counts. Both choices open the same guide. Reopen it at any time from **Help & feedback → Getting started**.

| What you want to do | What to open on the console |
| --- | --- |
| Explore the 3D gallery | Nothing. You can start with just the desktop app. |
| Browse microSD files, transfer captures or add homebrew | Start USB file access (MTP) in your homebrew menu, or use a card reader. Keep Orbit Link closed. |
| View the battery and attached Joy-Con colors | Launch the matching Orbit Link NRO in handheld mode with the controllers attached. |

[![Getting started in Orbit](docs/screenshots/welcome.jpg)](docs/screenshots/welcome.jpg)

[See the privacy choices](docs/screenshots/privacy.jpg) · [Install Orbit Link](companion/README.md)

## Homebrew Store in 1.0.1

Open **Homebrew → Discover** with the Switch disconnected. Orbit includes 146 app listings. Search with **⌘F**, filter by category or installation type, and choose an app for its release file, developer, compatibility and favorite control. Artwork, screenshots and release notes depend on publisher availability and network access on the Mac. The Switch can stay offline.

- **Get** saves a checksum-verified download on this computer. **Queue for install** also saves the selected release for review. In **Downloads**, reconnect a writable Switch 2 card, review the files and approve each installation. If a release changes, review the new version first. Manual packages have no automatic installation.
- **Library** and **Updates** show the current scan or a dated copy when disconnected. USB profiles use the reported device, storage label and capacity. Choose **Keep a copy** before swapping similar cards. Reconnect and scan before applying changes.
- **Backups** lists recovery files on this computer. Open **Manage** for the connected-card tools, local folders, ZIP review and restore.

## Homebrew Manager

Open **Homebrew** with a console in MTP mode, a mounted card, a local SD backup, or the `switch` folder itself. Orbit reads names, icons and versions from `/switch` and one directory below. Scans work offline. Choose **Rescan** after changing files outside Orbit.

1. Select the Switch 2 model for local folders. Choose **Check for updates** to fetch public Brewstore metadata on the computer. The console can stay offline. Orbit streams matching NROs to check SHA-256 locally. An exact match counts as up to date even if the embedded version differs. Different builds with the same version need review.
2. **Discover** searches the [Brewstore catalog](https://github.com/HerXayah/brewstore-repo). The bundled index recognizes 146 entries. The checked catalog includes 81 standalone NROs, 52 ZIP applications, seven menu, library or plugin packages and two compressed bundles. Chlorine, kaiHEN, kaiHEN Libraries and okaiHEN link to their publishers for manual setup. Live availability depends on matching publisher and release metadata. Catalog recognition and file verification cannot establish runtime compatibility.
3. **Update all** includes unique, newer stable executable matches with recognized identities. Community apps need the expected installation path. Review ZIPs and shared components individually. Two menu options share the same destination. Choose one only after confirming compatibility.
4. **Check ZIP** compares the executable inside a verified archive with the installed file. **Discover → Details → Save complete ZIP** exports the verified archive. **Up to date** refers to the executable. Use **Actions → Install catalog release** to review missing or altered resources even when the NRO matches.
5. **Review package** stages Switch files on the computer. Orbit recognizes exact layouts and unambiguous wrapper folders. Files outside the selected layout appear under exclusions. Some software still needs external setup or user-provided data. **Components** covers shared libraries, plugins, menu alternatives and two compressed bundles. Use the card root for these. NX2Linux still needs a separately generated guest disk. Verify compatibility and network exposure before enabling plugins.
6. Review additions, replacements and skipped files before **Apply and verify**. Existing recognized settings and saves in ZIP updates are locked. Unrecognized conflicts require selection. The app rechecks destination hashes and backs up originals before writing. Keep recovery copies to enable later undo. Clearing the checkbox discards temporary originals after success. USB replacements require rename support. Do not edit the same files concurrently in Finder.
7. After a failed multi-file operation, Orbit attempts rollback. A disconnected device may require reconnecting and opening **Backups → Package and migration recovery**. Undo skips files that no longer match the applied version. **Remove managed files** uses a local installation receipt and checks for changed files. It covers known files under the switch folder for recognized ZIP installs. **Remove NRO only** leaves supporting files in place. Standalone updates retain the existing NRO backup and per-item verification workflow.
8. **Cached releases** reads the last saved catalog and available downloads on the Mac. Orbit verifies the hash on reuse. **Clear cache** removes cached downloads after confirmation. Optional daily checks fetch catalog metadata while Orbit is running. Update comparisons use the currently loaded inventory. Enable completion notifications for macOS alerts. The console can remain offline.

**File Transfer** accepts files and folders. A folder upload skips hidden entries and refuses links and protected names. Pause takes effect between files. Retry checks existing uploads byte for byte and stops at conflicts. If a USB disconnect leaves a partial file, inspect it before retrying. File counts, speed and time estimates are for the current queue and phase. History and pending retries last for the session. Completion notifications are optional.

## Storage and maintenance

Open **Storage** with an MTP microSD volume, mounted card or local backup. Select the root of the card for the broadest coverage. **Scan storage** reads visible files and groups their sizes. USB analysis skips the extracted KaiDump archive tree, which can stall MTP during directory enumeration. A card reader includes it. File transfers are unaffected. **Duplicates & dependencies** compares SHA-256 for files with matching sizes and checks NRO images for references to ten known shared library names when scanning the card root. A reference can be optional. Verify publisher requirements before adding libraries. Repeated files can be intentional. Orbit leaves them in place.

- **Findings** flags files of at least 100 MB, empty directories, app folders without an NRO, invalid NRO headers, possible interrupted transfers and selected missing resources from known package layouts. **Save report** exports a local JSON snapshot. These checks cannot measure physical flash wear.
- **Settings** exports recognized configuration files to a new folder with a verified SHA-256 manifest. Choose a private location outside the scanned folder.
- **Restore settings** verifies a configuration export against its SHA-256 manifest and opens a file review. **Homebrew → Backups** groups local NRO snapshots, settings backup locations and package recovery records.
- **Migrate from card** uses the currently selected volume as the destination. Choose a different mounted source card or local SD backup. Orbit stages visible homebrew files, recognized settings, supported save-export folders and selected application data on the computer. Existing conflicts start unchecked. This is a selective migration and excludes system storage. Allow sufficient temporary space on the Mac.
- **Mac metadata** previews recognized Finder and AppleDouble files on local storage. Select individual files and confirm to move them into Metadata Recovery in Orbit's application support folder. Orbit checks the recovery copies before removing originals. Hidden system directories are excluded.
- **Speed test** uses a temporary 32 MiB file on writable local storage. On MTP it measures read and checksum throughput using an existing NRO. Results include caching and processing time. Close open files before ejecting a mounted card.

## Updates

**Coming from 0.1.0 on Mac?** Download the latest Mac ZIP once, quit Orbit and replace the app. From 0.2.0 onward, Sparkle checks for signed releases and asks before installation. Use **Orbit → Check for Updates…** or **Help & feedback → About & updates**. You can turn automatic checks off there. Linux users can download a new DEB or tarball from [Releases](https://github.com/appleforever11/orbit-switch/releases).

## Help, reports and privacy

Select the information icon beside the settings gear or press **F1** on macOS or Linux. Choose **Bug report**, **Feature request** or **Feedback**. **Generate local log** lets you inspect, save or copy a session log. Including it is optional and off by default. **Review report** shows what will be shared. Send privately to the developer or copy the report and finish a public issue on GitHub.

On first launch Orbit asks whether to share anonymous daily activity and tool counts. All tools work with sharing off. You can change the choice in **Help & feedback → Privacy**. [Read what Orbit sends and stores](docs/privacy.md).

## Explore the gallery

Choose a console from the menu at the top left. The gallery opens still. Drag to turn or tilt the model and release to hold that exact angle. Scroll to zoom or double-click to return to the front. Use **Detach** to separate the Joy-Con, **Change view** to see the back and **Studio controls** to change the lighting and screen artwork. You can explore either model without plugging in a console.

Use the **arrow keys** for small adjustments or **Turn 90°** for a single quarter turn. Press **R** to reset or **F** for a larger view. The power icon toggles the artwork on the virtual display. It never sends a power command to your console.

I used Rust bindings to AppKit for the floating sidebar and control groups on macOS 26 and later. The glass sits above a native color gradient matched to the selected studio. Text, icons and input stay in egui. On Linux and older Macs, a wgpu shader samples the studio lighting and reflection. Dialogs use a solid dark surface for readability.

### Twilight gallery

To get this look, open **Studio controls**, select **Twilight** and turn on **Show screen artwork**. The blue and pink lighting extends behind the sidebar and across the reflection beneath the console.

| Original Switch | Switch 2 with detached Joy-Con |
| --- | --- |
| ![Switch with neon blue and red Joy-Con in Twilight](docs/screenshots/classic.jpg) | ![Switch 2 with the Joy-Con separated from the display in Twilight](docs/screenshots/detached.jpg) |
| **Switch 2 rear view** | **Studio controls** |
| ![Back of Switch 2 with the U-shaped kickstand and raised game-card cover](docs/screenshots/rear.jpg) | ![Studio controls with Twilight selected and screen artwork enabled](docs/screenshots/studio.jpg) |

<details>
<summary>Joy-Con colors and other lighting presets</summary>

| Twilight in gallery mode | Joy-Con colors |
| --- | --- |
| ![Switch 2 in Twilight without a USB connection](docs/screenshots/twilight.jpg) | ![Independent stick ring colors and photo matching in Twilight](docs/screenshots/colors.jpg) |

| Graphite | Lagoon |
| --- | --- |
| ![Switch 2 under neutral Graphite lighting](docs/screenshots/gallery.jpg) | ![Switch 2 in the blue and teal Lagoon studio](docs/screenshots/lagoon.jpg) |

</details>

[Download all nine full-resolution screenshots and Orbit artwork](https://github.com/appleforever11/orbit-switch/releases/download/v0.1.0/Orbit-Media.zip)

## Dockless agent control on macOS

Choose **Connect a console → Agent control · Dockless USB-C → Connect an AI agent · MCP**. Select **Codex**, **Claude** or **ChatGPT**, click **Copy setup prompt** and paste it into your agent. Start with a status check. [Copy a universal setup prompt and review permissions](docs/orbit-agent.md).

## Connect over USB

Orbit automatically mounts a recognized microSD storage from a single Nintendo USB file service. Look for **Switch 2 microSD** in Finder or use **Open in Files** on a Linux desktop with GIO and GVfs. The Ubuntu packages are `libglib2.0-bin`, `gvfs-backends` and `gvfs-fuse`. Use **Eject** before disconnecting. The in-app browser works independently of a desktop mount.

If macOS has already mounted a card, choose its volume in Orbit to use the filesystem directly. **Open in Finder** opens that volume. The Homebrew Menu on some Switch 2 setups provides MTP automatically. [NS2xUSBDirect](https://github.com/blueshockz47/NS2xUSBDirect) also exposes the card as an MTP device. Orbit can connect directly to either service for its own file operations.

On macOS 26 or newer, choose **Open System Settings…** in the welcome guide and enable **OrbitFS** (sometimes labeled **Orbit**) in **System Settings → General → Login Items & Extensions → File System Extensions** once. Orbit checks for approval automatically. You can reopen the instructions in **Help & feedback → Getting started**. Orbit mounts a native FSKit volume called **Switch 2 microSD**. Look under **Locations** in the Finder sidebar. If it’s hidden, choose **Open in Finder** in Orbit. Eject before unplugging. A private local connection carries file requests to Orbit’s USB session. No WebDAV server or third-party filesystem driver is needed on Mac. Earlier macOS versions can use the in-app browser. Linux retains its GVfs WebDAV backend. Keep Orbit open while copying. Finder and Files stage a temporary copy on your computer, so allow room for the file there too. Use **File Transfer** directly if local disk space is tight. The mount accepts new, non-empty files. Existing files cannot be replaced, renamed or deleted through the mount. Hidden files and key files are excluded. Other storages appear in Orbit only when the console exposes them. My Switch 2 homebrew menu exported the SD card alone.

**Large transfers.** Orbit streams uploads and verifies each file in chunks. There is no Orbit file-size or batch-size cap. Available space, the destination filesystem and the console’s USB service still determine what fits. A regular FAT32 file must be smaller than 4 GiB. For larger files use storage and a USB service that support them. Orbit does not silently split a file. Upgrade from 0.2.1 or earlier to remove the 128 MiB upload limit.

1. Connect a data cable directly to the computer. Open an MTP service on a homebrew-enabled console for SD access. Some homebrew menus start this service automatically. For the stock capture album, use the console’s **Copy to a Computer via USB** option in Data Management.
2. Open **File Transfer** and select the available storage. You can also insert a card or open a folder on your computer. If USB is busy, quit other transfer apps and select the console again. On macOS, close Photos and Image Capture before retrying. When only the macOS camera service holds the Switch 2 MTP interface, Orbit can briefly reconnect the USB device once during initial discovery. This keeps the console running and leaves camera services enabled. Orbit never retries a file transfer as part of this recovery.
3. Use the download arrow to copy a file or folder. On writable storage, choose **Send files…** and select one or more files. Orbit checks for name conflicts, copies each file and reads it back for byte-for-byte verification. **Stop copy** keeps completed files. A stopped or disconnected USB transfer can leave a partial or unverified file on the card. Inspect it before retrying.
4. Use **Homebrew** to add an NRO built for your console to a new folder under `/switch`. The header check cannot establish compatibility. **Save Backups** copies existing JKSV and Checkpoint exports. Export the saves on your console first.

## Read an attached pair

Open **Homebrew → Add Orbit Link** on Mac or follow the [installation and update guide](companion/README.md). Exit file transfer mode, attach the controllers and open Orbit Link. Press **Y** to save an image of the companion screen, then **+** to return to the homebrew menu. The standard edition works entirely offline. The separate online edition offers experimental, user-initiated signed updates.

![Live Switch 2 screen captured from the Orbit Link offline preview](docs/screenshots/orbit-link-switch2.png)

*Saved on the Switch 2 with Y during a USB session with the Mac app.*

Orbit Link reports battery level and the system’s controller color fields. I tested it on Switch 2 with a charcoal pair. The console reported two identical gray shell colors and two identical button colors. It did not identify the cyan and orange ring accents. Use **Colors** to preview those separately or sample a front-facing photo locally. Shell swaps, lighting and reflections can affect the match.

## Build

[![Linux build](https://github.com/appleforever11/orbit-switch/actions/workflows/linux.yml/badge.svg)](https://github.com/appleforever11/orbit-switch/actions/workflows/linux.yml)

Install a current stable Rust toolchain. Run `cargo run --locked --release` from the repository. Run `cargo test --locked` for the offline tests. The Linux workflow builds on Ubuntu 24.04 x86-64 with Vulkan, X11 and Wayland support. Linux uses the desktop portal for file selection. Your account needs permission to open the USB interface.

To build the optional companion, install devkitA64, libnx, libounce, elf2nro and nacptool. Run `rustup target add aarch64-unknown-none` for the stable toolchain and then `scripts/build-link.sh`. The outputs are in `target/companions`. You can set `DEVKITPRO` or `LIBNX` to point at existing kits.

Run `scripts/macos.sh` on Apple silicon after building the companions, or `scripts/linux.sh` on Ubuntu x86-64. Both scripts write to `dist`. The default macOS script creates an ad hoc development build. See [the signed release process](docs/releasing.md) for distribution. The Linux workflow starts the packaged app on a virtual X11 display using Mesa and captures a frame.

## Scope and references

I verified USB file transfer, byte-for-byte readback and Orbit Link battery and controller reports on a Switch 2 from an Apple silicon Mac. I read the same file through the Finder volume and through Orbit. The new upload code sent and verified a single 4,294,979,641-byte file on the Switch 2 microSD over USB. A separate FSKit test copied the same size using a temporary Mac folder. A 134,230,073-byte FSKit upload to the physical Switch 2 was verified by SHA-256 over direct USB. I tested desktop writes using temporary data on macOS and in a Linux GVfs session. Physical Linux USB access, the original Switch and the stock capture album remain unverified. Orbit assumes you already have compatible homebrew support where required. It does not modify firmware.

I used Nintendo’s [Switch specifications](https://www.nintendo.com/au/nintendo-switch-family/switch/), [Switch 2 product views](https://www.nintendo.com/sg/hardware/switch2/specs/index.html) and [Joy-Con 2 diagrams](https://en-americas-support.nintendo.com/app/answers/detail/a_id/68499) together with my own front and rear photos. The meshes are visual reconstructions. The dimensions of small details are estimates. The outline sampling example takes Nintendo’s 2220 by 1272 front view as local input.

Orbit is an independent project with no affiliation to Nintendo. Product names and marks belong to their respective owners. Font and icon notices are in [assets](assets). The companion library notices are in [companion/licenses](companion/licenses).
