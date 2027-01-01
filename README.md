<p align="center"><img src="assets/Orbit-192.png" width="112" height="112" alt="Orbit app icon"></p>
<h1 align="center">Orbit 2.1.1 · Eclipse</h1>
<p align="center">Stream, record and manage Switch 2 over USB-C or Wi-Fi. Explore both Switch generations in 3D.</p>
<p align="center">
  <a href="https://github.com/appleforever11/orbit-switch/releases/tag/v2.1.1"><strong>Download stable 2.1.1</strong></a> ·
  <a href="#whats-new-in-211">Release notes</a> ·
  <a href="docs/capture-studio.md">Capture Studio</a> ·
  <a href="docs/orbit-agent.md">AI setup</a> ·
  <a href="https://github.com/appleforever11/orbit-switch/issues">Report a problem</a>
</p>

![Orbit Eclipse with Console selected and the 3D Switch 2 model](docs/screenshots/eclipse-console.jpg)

**New to Orbit?** Follow the [Switch 2 quick start](docs/Orbit-2.1.0.md). Choose **Set up Switch 2** for a new pairing or **Already paired** to reconnect. Explore the hardware, preview gameplay on the model’s display and double-click to expand into Capture Studio. The floating dock gives you seven workspaces. Recording, file progress and controller ownership stay visible while you move between them.

| Workspace | What you can do |
| --- | --- |
| **1 · Console** | Rotate the model, change lighting and check the active connection. |
| **2 · Capture Studio** | Record gameplay with game audio, take screenshots and save instant replays. |
| **3 · Library** | Browse local recordings, replays and screenshots with thumbnails. |
| **4 · Homebrew** | Browse apps, recognize installed icons and update compatible releases in one click. |
| **5 · Files** | Browse the microSD over paired Wi-Fi or USB-C. Queue folders and verify transfers. |
| **6 · Agents** | Connect MCP clients, review activity and coordinate exclusive controller access. |
| **7 · Live Control** | Pair a console, switch sources and control the live view. |

The gallery works offline. Gameplay requires a compatible Switch 2 running the paired service. Use **Set up Switch 2** first for a new installation. The desktop copies one NRO and pairing files. Confirm the installation in hbmenu.

## What's new in 2.1.1

Orbit for macOS remembers full access for verified ChatGPT, ZCode and Claude Desktop sessions. A successful control request can arm input automatically while that session owns the controller. Existing full-access approvals carry forward. Limited profiles stay limited. [Review permissions and revocation](docs/orbit-agent.md).

This is a desktop patch. The Switch helpers are unchanged from 2.1.0. If you're already paired, keep your existing setup.

## Orbit 2.1 features

- **Live Control** combines video, stereo audio, controller and touch forwarding. Enable **Auto switch** to prefer USB-C when a data cable is connected and return to paired Wi-Fi when unplugged.
- **Files** offers the same two panes on both connections. Drop in folders, queue copies, verify SHA-256 readbacks and mount the card in Finder with built-in WebDAV.
- **Recovery** keeps interrupted installs recoverable. Verified installs automatically remove temporary card rollback copies by default with the current service. Files deliberately moved to Recovery stay there until you remove them.
- **One Switch 2 tile** includes pairing, the background service and the previous storage, themes and Link tools. Start with an existing compatible kaiHEN installation. Back up the card before upgrading.

![Orbit Files with a simulated paired Wi-Fi connection and Mount in Finder](docs/screenshots/wireless-files.jpg)

## Install stable 2.1.1

| Platform | Package | Installation |
| --- | --- | --- |
| Apple silicon, macOS 13 or later | [Orbit-2.1.1-macOS-arm64.zip](https://github.com/appleforever11/orbit-switch/releases/download/v2.1.1/Orbit-2.1.1-macOS-arm64.zip) | Unzip and copy Orbit to Applications. |
| Intel Mac, macOS 15 or later | [Orbit-2.1.1-macOS-x86_64.zip](https://github.com/appleforever11/orbit-switch/releases/download/v2.1.1/Orbit-2.1.1-macOS-x86_64.zip) | Unzip and copy Orbit to Applications. |
| Ubuntu 24.04, AMD64 | [orbit-switch_2.1.1_amd64.deb](https://github.com/appleforever11/orbit-switch/releases/download/v2.1.1/orbit-switch_2.1.1_amd64.deb) | Install with your software center or run the command below from the download folder. |
| Linux x86-64, AppImage | [Orbit-2.1.1-x86_64.AppImage](https://github.com/appleforever11/orbit-switch/releases/download/v2.1.1/Orbit-2.1.1-x86_64.AppImage) | Make executable with `chmod +x Orbit-2.1.1-x86_64.AppImage` and run it. |
| Linux x86-64, glibc 2.39 or later | [Orbit-2.1.1-linux-x86_64.zip](https://github.com/appleforever11/orbit-switch/releases/download/v2.1.1/Orbit-2.1.1-linux-x86_64.zip) | Extract the entire folder and run `./orbit-switch` from inside it. |

```sh
sudo apt install ./orbit-switch_2.1.1_amd64.deb
```

For Linux, install a working graphics driver and the X11 or Wayland libraries. FFmpeg supplies video tools, Tesseract with English language data supplies OCR, and `xdg-utils` opens local files. The AppImage and ZIP target glibc 2.39 or newer. Without FUSE, launch with `APPIMAGE_EXTRACT_AND_RUN=1 ./Orbit-2.1.1-x86_64.AppImage`. The AppImage caches a verified copy in `$XDG_CACHE_HOME/orbit-switch/appimage` (default `~/.cache/orbit-switch/appimage`) so the receiver and desktop share an executable. For either portable package on Ubuntu, install the runtime tools with `sudo apt install ffmpeg tesseract-ocr tesseract-ocr-eng xdg-utils libxkbcommon0 libxkbcommon-x11-0 libvulkan1`. Desktop mounting also uses GVfs. Keep the desktop, receiver and MCP registrations on the same installed build.

Both Mac downloads are Developer ID signed and notarized. Each architecture has its own signed Sparkle feed. Choose **Orbit → Check for Updates…** for future releases. If you installed an Intel preview or the standalone 2.0.1 Intel build, install the stable Intel ZIP once to join that feed. Automatic checks respect your preference.

[Verify downloads with SHA-256](https://github.com/appleforever11/orbit-switch/releases/download/v2.1.1/SHA256SUMS.txt) · [Switch 2 setup and migration](docs/Orbit-2.1.0.md) · [Privacy](docs/privacy.md)

## Getting started

Choose **Set up Switch 2**, **Try demo** or **Skip setup** at launch. The demo simulates all seven workspaces without a Switch or an AI account. Reopen the guide or demo from the sliders menu. Entering the real workspace for the first time prompts you about optional usage counts. After setup, use **1–7** to switch workspaces. Use **F** for focus mode and **Esc** to return.

| Goal | Connection |
| --- | --- |
| Explore the gallery | No console required. |
| Browse the card or install homebrew | Start MTP in the homebrew menu or open a mounted card. Paired Combo 2 and wireless protocol 5 or later users can work directly in Files. |
| Read battery and controller colors | Launch the matching [offline Orbit helper](#console-helper) in handheld mode. |
| Capture a game | Choose Wi-Fi in Live Control or connect the bottom USB-C port and choose **Start receiver** if needed. See the [capture guide](docs/capture-studio.md). |
| Connect an AI client | Open **Agents** and follow the [client setup guide](docs/orbit-agent.md). |

## Homebrew

**Open Homebrew → Updates and select Update beside an app.** Orbit downloads the release, saves the original, installs the matching executable and verifies the new file. **Update all** appears when multiple apps qualify. A ZIP update replaces the matching Switch 2 executable only. Settings, plugins and other assets stay in place.

- **Discover** lets you search the [Brewstore catalog](https://github.com/HerXayah/brewstore-repo). Open an app and select **Install…** to review a new installation. Saving a separate download is optional.
- **Installed** and **Updates** use the current card or a dated read-only scan. Choose **Open microSD…** for local storage or **Use Orbit USB-C** or **Use Orbit Wi-Fi** for a paired full-card session.
- Orbit checks the installed app, version, destination and checksum. Custom builds, ambiguous matches and shared components can require manual review. A verified file alone cannot establish runtime compatibility.
- **Backups** lists local recovery files. Use a mounted card or MTP for advanced package review and restore. Combo 2 also retains previous files in `/Orbit/Orbit-Recovery` or the card root. These copies use card space.
- After an interruption, inspect the destination and recovery copies before trying again. Orbit verifies each completed item separately.

## Storage and maintenance

Open **Storage** with an MTP microSD volume, mounted card or local backup. Select the root of the card for the broadest coverage. **Scan storage** reads visible files and groups their sizes. USB analysis skips the extracted KaiDump archive tree, which can stall MTP during directory enumeration. A card reader includes it. File transfers are unaffected. **Duplicates & dependencies** compares SHA-256 for files with matching sizes and checks NRO images for references to ten known shared library names when scanning the card root. A reference can be optional. Verify publisher requirements before adding libraries. Repeated files can be intentional. Orbit leaves them in place.

- **Findings** flags files of at least 100 MB, empty directories, app folders without an NRO, invalid NRO headers, possible interrupted transfers and selected missing resources from known package layouts. **Save report** exports a local JSON snapshot. These checks cannot measure physical flash wear.
- **Settings** exports recognized configuration files to a new folder with a verified SHA-256 manifest. Choose a private location outside the scanned folder.
- **Restore settings** verifies a configuration export against its SHA-256 manifest and opens a file review. **Homebrew → Backups** groups local NRO snapshots, settings backup locations and package recovery records.
- **Migrate from card** uses the currently selected volume as the destination. Choose a different mounted source card or local SD backup. Orbit stages visible homebrew files, recognized settings, supported save-export folders and selected application data on the computer. Existing conflicts start unchecked. This is a selective migration and excludes system storage. Allow sufficient temporary space on the Mac.
- **Mac metadata** previews recognized Finder and AppleDouble files on local storage. Select individual files and confirm to move them into Metadata Recovery in Orbit's application support folder. Orbit checks the recovery copies before removing originals. Hidden system directories are excluded.
- **Speed test** uses a temporary 32 MiB file on writable local storage. On MTP it measures read and checksum throughput using an existing NRO. Results include caching and processing time. Close open files before ejecting a mounted card.

## Updates

On macOS, Sparkle checks for signed releases and asks before installation. Use **Orbit → Check for Updates…** or **Help & feedback → About & updates**. You can turn automatic checks off there. Linux users can download a new DEB or tarball from [Releases](https://github.com/appleforever11/orbit-switch/releases).

## Help, reports and privacy

Open **Help & feedback** from workspace settings or press **F1**. Choose **Bug report**, **Feature request** or **Feedback**. **Generate local log** lets you inspect, save or copy a session log. Including it is optional and off by default. **Review report** shows what will be shared. Send privately to the developer or copy the report and finish a public issue on GitHub.

Before opening the real workspace Orbit asks whether to share anonymous daily activity and tool counts. All tools work with sharing off. You can change the choice in **Help & feedback → Privacy**. [Read what Orbit sends and stores](docs/privacy.md).

## Eclipse gallery

![Rear view of the console in Orbit Eclipse](docs/screenshots/eclipse-rear.jpg)

Open **Console** and drag the model to rotate it. Choose **Gallery** for artwork or **Preview** for the live Switch 2 feed. Double-click the model to open **Capture Studio**. Use the workspace settings button for the console model, colors, themes, reduced motion, storage and help.

## Agent control

Open **Agents** to check which client holds the controller, who is waiting and what each session can do. See [MCP setup and permissions](docs/orbit-agent.md) before enabling access. You can use Orbit without an AI client.

## Connect over USB

When automatic mounting is enabled, Orbit can mount a recognized microSD from a single Nintendo MTP service. Look for **Switch 2 microSD** in Finder or use **Open in Files** on a Linux desktop with GIO and GVfs. The Ubuntu packages are `libglib2.0-bin`, `gvfs-backends` and `gvfs-fuse`. Use **Eject** before disconnecting. The in-app browser works independently of a desktop mount.

If macOS has already mounted a card, choose its volume in Orbit to use the filesystem directly. **Open in Finder** opens that volume. The Homebrew Menu on some Switch 2 setups provides MTP automatically. [NS2xUSBDirect](https://github.com/blueshockz47/NS2xUSBDirect) also exposes the card as an MTP device. Orbit can connect directly to either service for its own file operations.

**Finder on macOS 15 and later.** Connect a full-card Orbit USB-C or Wi-Fi session, then select **Files → Mount in Finder**. Choose **Finder** to open the volume. With an MTP card use **Mount microSD in Finder**. Orbit uses the WebDAV client built into macOS. No extra software, server address or account is required. If an enabled OrbitFS extension is available on macOS 26 or newer, Orbit tries that first for MTP and falls back to WebDAV. A paired session uses WebDAV directly. Linux uses GVfs.

Browse and copy files, and create new folders. The bridge stages files on the Mac and refuses to overwrite existing files. Use Orbit for renames, moves and updates. Keep Orbit open and choose **Eject** before changing connections, disconnecting or quitting. See the [Finder instructions](docs/Orbit-2.1.0.md#mount-in-finder) for limitations.

**Large transfers.** Orbit streams uploads and verifies each file in chunks. There is no Orbit file-size or batch-size cap. Available space, the destination filesystem and the console’s USB service still determine what fits. A regular FAT32 file must be smaller than 4 GiB. For larger files use storage and a USB service that support them. Orbit does not silently split a file. Upgrade from 0.2.1 or earlier to remove the 128 MiB upload limit.

1. Connect a data cable directly to the computer. Open an MTP service on a homebrew-enabled console for SD access. Some homebrew menus start this service automatically. For the stock capture album, use the console’s **Copy to a Computer via USB** option in Data Management.
2. Open **Files** and select the available storage. You can also insert a card or open a folder on your computer. If USB is busy, quit other transfer apps and select the console again. On macOS, close Photos and Image Capture before retrying. When only the macOS camera service holds the Switch 2 MTP interface, Orbit can briefly reconnect the USB device once during initial discovery. This keeps the console running and leaves camera services enabled. Orbit never retries a file transfer as part of this recovery.
3. Use the download arrow to copy a file or folder. On writable storage, choose **Send files…** and select one or more files. Orbit checks for name conflicts, copies each file and reads it back for byte-for-byte verification. **Stop copy** keeps completed files. A stopped or disconnected USB transfer can leave a partial or unverified file on the card. Inspect it before retrying.
4. Use **Homebrew** to add an NRO built for your console to a new folder under `/switch`. The header check cannot establish compatibility. **Save Backups** copies existing JKSV and Checkpoint exports. Export the saves on your console first.

## Console helper

Every desktop package includes both helpers. New Switch 2 users should start with **Set up Switch 2** to create their private pairing. For storage tools alone, use the regular installer. Choose the model on **Console** first, then open **Connect → Install or update Orbit…** with a writable MTP card or mounted folder. Review the destination and make a backup before replacing any file. Install only the binary for your console.

| Console | Optional manual download |
| --- | --- |
| Original Switch, Lite or OLED | [Orbit-Switch1.nro](https://github.com/appleforever11/orbit-switch/releases/download/v2.1.1/Orbit-Switch1.nro) |
| Switch 2 | [Orbit-Switch2.nro](https://github.com/appleforever11/orbit-switch/releases/download/v2.1.1/Orbit-Switch2.nro) |

See [console installation and migration](companion/README.md). Existing [Orbit Link and Combo downloads](https://github.com/appleforever11/orbit-switch/releases/tag/v1.2.0) remain available. Full Wi-Fi card access requires the matching service in the Switch 2 helper.

The helper can report battery and controller information, measure storage, preview themes and exchange files. Reported controller colors may differ from the visible accents. The helper and Dockless gameplay capture use different USB modes.

## Build

[![Linux build](https://github.com/appleforever11/orbit-switch/actions/workflows/linux.yml/badge.svg)](https://github.com/appleforever11/orbit-switch/actions/workflows/linux.yml)

Install a current stable Rust toolchain. Run `cargo run --locked --release` from the repository. Run `cargo test --locked` for the offline tests. The Linux workflow builds on Ubuntu 24.04 x86-64 with Vulkan, X11 and Wayland support. Linux uses the desktop portal for file selection. Your account needs permission to open the USB interface.

To build the optional companion, install devkitA64, libnx, libounce, elf2nro and nacptool. Run `rustup target add aarch64-unknown-none` for the stable toolchain and then `scripts/build-companion.sh`. The outputs are in `target/companions`. You can set `DEVKITPRO` or `LIBNX` to point at existing kits.

Run `scripts/macos.sh` on Apple silicon after building the companions, or `scripts/linux.sh` on Ubuntu x86-64. Both scripts write to `dist`. The default macOS script creates an ad hoc development build. See [the signed release process](docs/releasing.md) for distribution. The Linux workflow starts the packaged app on a virtual X11 display using Mesa and captures a frame.

## Scope and references

Hardware tests of USB transfer, gameplay capture and controller handoffs were performed on an Apple silicon Mac. Linux builds require separate hardware validation for your desktop, USB service and graphics driver.

I used Nintendo’s [Switch specifications](https://www.nintendo.com/au/nintendo-switch-family/switch/), [Switch 2 product views](https://www.nintendo.com/sg/hardware/switch2/specs/index.html) and [Joy-Con 2 diagrams](https://en-americas-support.nintendo.com/app/answers/detail/a_id/68499) together with my own front and rear photos. The meshes are visual reconstructions. The dimensions of small details are estimates. The outline sampling example takes Nintendo’s 2220 by 1272 front view as local input.

Orbit is an independent project with no affiliation to Nintendo. Product names and marks belong to their respective owners. Font and icon notices are in [assets](assets). The companion library notices are in [companion/licenses](companion/licenses).
