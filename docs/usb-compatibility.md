# Switch and Switch 2 USB compatibility

Choose the USB mode for the task. Charging alone does not confirm a USB data connection. A homebrew menu can appear as a controller without exporting a card.

| Feature | Original Switch / OLED | Switch 2 |
| --- | --- | --- |
| Finder and direct USB file transfer | USB File Transfer (Haze) | Homebrew menu MTP or NS2xUSBDirect |
| Local homebrew | Add a compatible NRO in Manage | Add a compatible NRO in Manage |
| Store updates | Switch 2 packages excluded | Review compatibility before installing |
| Battery, Joy-Con colors, storage map and optional file exchange | `Orbit-Switch1.nro` | `Orbit-Switch2.nro` |
| SD application titles and artwork | When console services permit | Unavailable |

When both consoles are connected, pick the intended MTP device under **Connection and storage**. Eject any other Finder mount first. Orbit manages one Finder volume at a time. Both tested consoles reported the same MTP vendor and product IDs. Orbit uses separate USB locations for file operations and the product name to choose the model. Original Switch and OLED both appear as **Nintendo Switch**.

## One console helper

[Install or update Orbit](../companion/README.md#install-or-update) once on each console. New installs use `/switch/OrbitStorage/OrbitStorage.nro` for compatibility with existing storage helpers. A Link-only install keeps its old path. If both tiles are present, [review consolidation](../companion/README.md#existing-installations) to keep one verified Orbit tile and preserve the recognized same-model Link as a backup. Orbit 0.7.0 also folds in the standalone Switch 2 theme preview. The installer backs up and archives the known preview NRO, leaving the personal bitmap in its original location.

Finish file transfers, eject the volume, exit MTP and launch **Orbit** on one console. After the scan, the app offers three USB interfaces in the same session.

| Protocol | Data |
| --- | --- |
| `0x42` | Battery percentage and available handheld or paired Joy-Con colors |
| `0x53` | Launch-time storage snapshot with full-width file sizes |
| `0x46` | Optional file exchange and read-only artwork requests on supported models |

For general microSD access, press **+** to leave the helper and restart MTP. The Switch 2 dockless video trial uses a separate system service. The NRO does not install or activate that service.

## Read a storage map

Some MTP services truncate file sizes to 32 bits. This can hide multiples of 4 GiB per large file. For full sizes, launch the helper and open **Storage** on the computer. If the panel is already open, choose **Read Orbit snapshot**. Refresh retrieves the existing map. Launch Orbit again on the console for a new scan.

The scan measures folder totals, includes emuMMC and groups registered content, save and backup trees. It excludes keys, prodinfo and NAND directories. **Used outside map** includes anything skipped and filesystem overhead. The allocation estimate, when offered, models file sizes rounded to a possible filesystem block size. These figures do not identify space that can safely be cleared.

On original Switch and OLED, **Games** can show application and component IDs, version codes and measured SD bytes. Shared components count once. An absent base can mean only updates or DLC are present. Exports under `/nxdt_rw_poc/nsp` appear separately. Artwork requests use operation 4 on `0x46` for IDs in the current snapshot and work with file exchange off. Orbit bounds image decoding, requests up to 512 unique applications and keeps thumbnails in memory for the snapshot. A missing image falls back to an initial. No external artwork service is contacted.

## Exchange files

After the scan, press **X** on the console to allow the connected USB host to read and add files in `/Orbit`. In the snapshot, choose **Tools → USB file exchange → Refresh files**. Only direct, non-hidden files are eligible. The protocol allows 223 UTF-8 bytes per name, up to 1,128 listed files and uploads smaller than 4 GiB. Existing destinations are refused. A power failure can leave a hidden staging file. Press **X** again when finished. The helper also turns exchange off on USB disconnect.

## Read-only checks

Run these individually with the desktop app closed so only one reader owns each interface. The ignored suite also includes write tests. Use the command that matches the current mode.

| Console mode | Command |
| --- | --- |
| OLED USB File Transfer | `cargo test --locked library::inventory::connected_switch1 -- --ignored --exact --nocapture` |
| OLED with a helper installed, USB File Transfer running | `cargo test --locked mount::connected_oled_card -- --ignored --exact --nocapture` |
| OLED folder map via MTP | `cargo test --locked connected_oled_storage -- --ignored --nocapture` |
| OLED temporary settings backup and restore preview | `cargo test --locked connected_oled_settings -- --ignored --nocapture` |
| Switch 2 file access | `cargo test --locked connected_inventory -- --ignored --nocapture` |
| All three USB interfaces on a single updated console | `cargo test --locked link::connected_unified_interfaces -- --ignored --exact --nocapture` |
| One Orbit helper after scanning | `cargo test --locked connected_snapshot -- --ignored --nocapture` |
| OLED running Orbit | `cargo test --locked connected_switch1_link -- --ignored --nocapture` |

The OLED inventory check lists the root, reads homebrew metadata and hashes an existing app. The controller test accepts missing Joy-Con colors when the console reports no pair.

For hardware acceptance, check all three interfaces together and confirm disabled exchange refuses access. A separate write test needs permission to round-trip a disposable file across a packet boundary, compare hashes, verify same-name refusal and test unplug recovery. Keep games and saves out of these tests.
