# Orbit Desktop for Windows 11 x64 • Preview 2 (2.1.0 base)

This preview uses the same Rust desktop app and Eclipse interface as Orbit for Mac. It replaces the separate Windows Files app. It is unsigned. Keep the extracted folder in a permanent location, for example under your user profile. If Windows blocks a file, keep your protection settings enabled.

## Before connecting

- Open Orbit.exe for the gallery, onboarding and offline demo. For live video, audio, recording, replay and media thumbnails, install a Windows FFmpeg build with H.264, libx264 and AAC. Keep ffmpeg.exe, ffprobe.exe and ffplay.exe beside Orbit.exe or on PATH. The included optional Download Media Tools command retrieves a pinned Windows FFmpeg ZIP, verifies its SHA-256 and copies those three files locally.
- For OCR, install Tesseract with English data in the standard Program Files folder. A portable installation in the OCR directory beside Orbit.exe with tessdata/eng.traineddata also works.
- For Switch 2 use the matching Orbit service 1.08. Keep a card backup. Close other Orbit receivers before the PC connects. This preview has no automatic Windows update feed.

## First setup

1. Choose Set up Switch 2. A card reader with the actual FAT32 or exFAT microSD root is the preferred first setup. USB MTP needs a compatible file-transfer interface. If you already paired elsewhere, import your own original orbit-drive.key under Already paired on another computer. Never share a key in chat. Orbit uses Windows user-specific protection for local pairing data.
2. Review the detected card, conflicts and existing files. Choose Prepare & pair and confirm only if this is the intended card. A new setup writes the single Orbit helper and its pairing records. Existing pairings cannot be overwritten.
3. After verification, close MTP or safely eject the card. Open Orbit from hbmenu, review the installation on the console and follow the on-screen prompts. Save any work before starting kaiHEN normally.
4. Open Live Control and start the receiver. For Wi-Fi, use the same private network and enter the console IPv4 address or use discovery. For USB-C, connect directly to the bottom port. Use the device only in one OS at a time.
5. USB-C requires Windows drivers for both Orbit Combo 2 interfaces. If Device Manager shows Code 28, Windows has not bound the required drivers. Use Wi-Fi. This build does not install or replace drivers. In the Windows 11 ARM64 Parallels test, both USB interfaces had Code 28. The physical console was verified over Wi-Fi. In a VM, attach the device to the guest only when the host receiver is idle.

## Workspaces

Use Files for transfers, recovery and Explorer mounting. Windows WebClient must be available for Explorer. Eject through Orbit before changing connections. Use Homebrew for package management and Capture Studio for recordings. The media library, themes, backups, 3D gallery, live controls and agent settings use the shared desktop implementation. Some workflows remain under test on Windows.

## Codex and Claude

In Agents, open MCP setup and choose the client. Copy the Codex command for PowerShell or merge the Claude Desktop entry into the existing MCP settings. Preserve unrelated servers. Point both clients at this exact Orbit.exe with the single argument --mcp. Restart the client to reload its configuration.

Ask the client to call status and control_status. Check its process ID under Agents → Permissions before granting any access. Begin with View, Browse and Download for diagnosis. The Windows receiver can remember eligible direct native host executables by path and SHA-256. An update changes that fingerprint. Shell wrappers and shared runtimes use session access. Input requires a separate enable action. Do not approve an unfamiliar executable. Local transfer folders are under %LOCALAPPDATA%\.orbit-usb.

Use the included Ultrahand handoff only for an affected Switch 2. It is optional.
