# Orbit Files for Windows 11 x64 • Preview 1

This is an experimental file client for an already paired test Switch 2 running Orbit service 1.08. It uses Orbit's USB and authenticated Wi-Fi file protocols. It has been cross-compiled on an Apple silicon Mac. Physical Windows hardware validation is pending.

## Check Ultrahand without pairing

Choose **Check Ultrahand from card or folder** and select the root of an existing Switch 2 microSD copy. Orbit checks the loader, menu and reload helper against the Switch 2 Ultrahand 2.7.0 package. **Copy report** copies only diagnostic results and relative paths. See Ultrahand-Handoff.txt for details. You can also use **Check Ultrahand** during a paired session.

## Connect

1. Extract the ZIP into a new folder and open Orbit.exe. This preview is unsigned.
2. Close other Orbit receivers connected to this console. The Wi-Fi file connection also occupies the media session.
3. Choose your own existing 32-byte orbit-drive.key on the PC. Keep the key private. Orbit uses it in memory for the session. It never belongs in a bug report or public folder.
4. For Wi-Fi, use the console's private LAN IPv4 address. For USB-C, connect the bottom port directly and use a system where the Orbit file interface already has WinUSB. This preview does not install drivers. If the interface is unavailable, use Wi-Fi.
5. Select Connect, open a folder, then download to a new name or upload a new file. Prefer /Orbit for transfers. Wait for completion before disconnecting. A successful upload includes a SHA-256 comparison. If a transfer fails, check the destination before retrying.

Test card writes and reads a temporary 32-byte pattern and removes it. The client can store Unicode filename hints under LocalAppData/Orbit. Disconnect before returning to the Mac receiver.

## Scope

This build supports a single console, browsing, new files, downloads and the temporary card check. It does not include first-time pairing, video or audio playback, input, an agent receiver, Explorer mounting, overwrites, deletion or recovery management. It does not update the console. The Mac and Linux stable release remains 2.1.0.

## Build

Use the Rust stable x86_64-pc-windows-gnu target, the matching MinGW-w64 toolchain, CMake, NASM, ZIP and a Unix shell. Run scripts/windows.sh at the repository root. The executable is built with the windows-preview feature and orbit-windows binary target.
