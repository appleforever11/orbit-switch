# Orbit

[![Linux build](https://github.com/appleforever11/orbit-switch/actions/workflows/linux.yml/badge.svg)](https://github.com/appleforever11/orbit-switch/actions/workflows/linux.yml)
[Download Orbit](https://github.com/appleforever11/orbit-switch/releases) · [Report a problem](https://github.com/appleforever11/orbit-switch/issues)

I built Orbit to put my Nintendo Switch and Switch 2 in a 3D studio and manage their homebrew files from the same window. The desktop app is written in Rust with egui and wgpu. The optional Orbit Link companion is Rust linked against libnx or libounce.

![Orbit on macOS showing Switch 2 in the Graphite studio](docs/screenshots/gallery.jpg)

## Explore the gallery

Choose a console from the menu at the top left. Drag to turn or tilt it, scroll to zoom, and double-click to return to the front. Use **Detach** to separate the Joy-Con, **Change view** to see the back and **Studio controls** to change the lighting, speed and screen artwork. You can explore either model without plugging in a console.

Press **Space** to pause, **R** to reset or **F** for a larger view. The power icon toggles the artwork on the virtual display. It never sends a power command to your console.

![Switch 2 rear with the U-shaped kickstand and trigger housings](docs/screenshots/rear.jpg)

## Connect over USB

1. Connect a data cable directly to the computer. Open an MTP service on a homebrew-enabled console for SD access. Some homebrew menus start this service automatically. For the stock capture album, use the console’s **Copy to a Computer via USB** option in Data Management.
2. Open **File Transfer** and select the available storage. You can also insert a card or open a folder on your computer. If the device is busy, close other USB file-transfer apps and select it again.
3. Use the download arrow to copy a file or folder. On writable storage, **Send file** accepts individual files up to 128 MB. Orbit checks the new copy by reading it back and refuses to replace existing files. A disconnected device can leave an incomplete upload. Inspect it before retrying.
4. Use **Homebrew** to add an NRO built for your console to a new folder under `/switch`. The header check cannot establish compatibility. **Save Backups** copies existing JKSV and Checkpoint exports. Export the saves on your console first.

## Read an attached pair

On a compatible homebrew setup, choose the matching Orbit Link NRO and put it in `/switch/OrbitLink/OrbitLink.nro`. Open Orbit on the computer, attach the controllers and start Orbit Link. Press **+** to leave the companion before returning to file transfers.

Orbit Link reports battery level and the system’s controller color fields. I tested it on Switch 2 with a charcoal pair. The console reported two identical gray shell colors and two identical button colors. It did not identify the cyan and orange ring accents. Use **Colors** to preview those separately or sample a front-facing photo locally. Shell swaps, lighting and reflections can affect the match.

## Build

Install a current stable Rust toolchain. Run `cargo run --locked --release` from the repository. Run `cargo test --locked` for the offline tests. The Linux workflow builds on Ubuntu 24.04 x86-64 with Vulkan, X11 and Wayland support. Linux uses the desktop portal for file selection. Your account needs permission to open the USB interface.

To build the optional companion, install devkitA64, libnx, libounce, elf2nro and nacptool. Run `rustup target add aarch64-unknown-none` for the stable toolchain and then `scripts/build-link.sh`. The outputs are in `target/companions`. You can set `DEVKITPRO` or `LIBNX` to point at existing kits.

## Scope and references

I verified the USB connection, new-file upload, byte-for-byte readback and Orbit Link battery and controller reports on an actual Switch 2 from an Apple Silicon Mac. Hardware support for the original Switch and the stock capture album remains unverified. Orbit assumes you already have compatible homebrew support where required. It does not modify firmware.

I used Nintendo’s [Switch specifications](https://www.nintendo.com/au/nintendo-switch-family/switch/), [Switch 2 product views](https://www.nintendo.com/sg/hardware/switch2/specs/index.html) and [Joy-Con 2 diagrams](https://en-americas-support.nintendo.com/app/answers/detail/a_id/68499) together with my own front and rear photos. The meshes are visual reconstructions. The dimensions of small details are estimates. The outline sampling example takes Nintendo’s 2220 by 1272 front view as local input.

Orbit is an independent project with no affiliation to Nintendo. Product names and marks belong to their respective owners. Font and icon notices are in [assets](assets). The companion library notices are in [companion/licenses](companion/licenses).
