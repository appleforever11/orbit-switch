# Orbit 2.1.0 · Switch 2 quick start

Use one desktop app and one Switch 2 tile. The desktop app carries the NRO. There is no separate Combo installer to download. A compatible, working kaiHEN environment on your Switch 2 is required. Orbit does not install a loader. Back up the card and finish any active transfers before setup.

## First connection

1. Choose **Set up Switch 2** on the welcome screen. Answer the optional usage-count prompt. To come back later, choose **Live Control → Setup**.
2. In hbmenu, start USB file transfer using the bottom USB-C port, then choose **Check USB card**. Alternatively, power off, mount the microSD in a card reader and choose **Choose mounted card**. Use one card at a time.
3. Review the card and detected plugins. Select **Prepare & pair** and confirm. Wait for **Card verified**. The computer retains a private key. The card gets one NRO plus a pairing handoff and receipt. Never share the prepared folder, key or card backup.
4. Exit USB file transfer or eject the card safely and return it to the console. In hbmenu, open **Orbit**, press **A** to review, release it, then press **A** again to install. **B** cancels. The NRO installs the embedded service after confirmation. It does not restart the console.
5. Save your work. Start kaiHEN normally when ready. Close the helper and MTP for gameplay. Open **Live Control** on the computer. Check a moving picture and audible game sound separately.

## Choose your connection

| Goal | Where to go |
| --- | --- |
| Use the cable | **Live Control → USB-C**, bottom data port. |
| Stream wirelessly | Join the same trusted private network. Allow Local Network access if asked. Choose **Wi-Fi → Find Switch → Connect**. If discovery is blocked, enter the console’s private IPv4 address. |
| Browse the microSD | Keep Live Control connected, open **Files** and use the same two panes on USB-C and Wi-Fi. Choose **Advanced** for new folders and moves. |
| Copy many files | Open **Files → Queue**. Pick or drop files or folders for upload. Check card items for download. Review the destinations and choose **Start transfer**. |
| Manage homebrew | In **Homebrew** choose **Use Orbit Wi-Fi** or **Use Orbit USB-C**. Scan, review and install. Existing package and recovery rules apply. |
| Check the connection | Open **Live Control → Stream** for the active service revision, picture, audio meter and input support. The optional card test creates, verifies and removes its own 32-byte file. |
| Record or replay | Use Capture Studio. Confirm sound before recording. Stop transfers and recording before changing the source. |
| Open storage, themes and Link | Launch the same Orbit tile and press **Y**. These functions use the helper’s own USB mode. |

## Recovery

Choose **Files → Recovery** to inspect, verify, export and restore managed backups into unused paths. On USB revision 1.08 or Wi-Fi protocol 6 the default is to remove temporary card rollback copies after a verified replacement or completed Homebrew install. A failed check, lost connection or deliberate move to Recovery keeps the payload. You can keep successful rollback copies by disabling automatic cleanup. Older services keep their backups until updated. The Recovery screen requires confirmation for permanent removal. Independent Mac exports and service rollback files are separate.

Back up your microSD before updating. I tested two-file Homebrew installs, updates and rollback after an induced verification failure over both USB-C and Wi-Fi on a test Switch 2. Orbit checks known Unicode names against the connected card. For externally created files missing from the listing, see the lookup instructions below. Verify important copies independently.

## Copying and recovery

The full Wi-Fi browser requires **wireless protocol 5 or later**. An older protocol 4 receiver supports only the /Orbit exchange. Earlier paired video can work without files. The new service lets the paired computer browse the card and modify permitted paths. Core service and pairing files remain protected. Keep the pairing private. Review saved agent permissions before using a shared computer.

The queue copies visible descendants and refuses source links, unsafe names and existing destinations. Optional SHA-256 readback makes a second pass over the card and can take longer. Pause takes effect between items. Cancel stops pending operations and can interrupt the active stream. Check the destination after a connection loss. An upload may already have committed. Reconnecting with the same wireless pairing can offer pending paths for review while the app remains open. Retry starts an incomplete file from the beginning. Skip a completed item after verifying it.

**Stream settings** includes Low latency and Recording quality presets. Adaptive quality lowers the game bitrate target after sustained congestion, then recovers gradually up to the selected preset. Automatic source selection is separate. The optional audio delay estimate uses video decoding time. Adjust the manual delay if sound leads the picture. The chart shows network round trips and local preview skips, not input-to-screen latency.

## Mount in Finder

1. On macOS 15 or later, open Orbit. For paired USB-C or Wi-Fi, confirm a full-card service in **Live Control → Stream**. A USB Combo 2 or wireless protocol 5 or later session is required for the paired route. You can also mount a microSD exposed by hbmenu USB file transfer (MTP).
2. Open **Files**. Choose **Mount in Finder** above the two panes, or **Mount microSD in Finder** on the MTP card. The volume is named **Switch 2 microSD** on Switch 2. Choose **Finder** or **Open in Finder** if it is hidden in Locations.
3. Browse, copy out, create folders or copy in files with new names. For replacement, deletion, renaming, verified batches or updates, use the appropriate Orbit tools. Avoid editing a file in place. Keep enough free space on your Mac for temporary copies.
4. Wait for copies to finish. Choose **Eject** in Orbit or Finder before switching sources or closing Orbit. After a disconnect, reconnect the same card and mount again. Check any interrupted copy before retrying.

Orbit starts a temporary WebDAV service on this Mac's loopback interface. Entering a URL or opening a network port is unnecessary. The console connection stays with Orbit. WebDAV does not require OrbitFS. An enabled native OrbitFS extension can still serve MTP on supported Macs. Hidden entries, pairing credentials and files ending in .keys are excluded from WebDAV. The mount cannot make an exchange-only wireless service into a full-card service.

## Already paired or interrupted?

Choose **Already paired** on the original computer. Try the cable first. Older USB builds can keep using USB. Wi-Fi exchange requires the matching 2.1 service and an active wireless stream. Seeing video alone does not establish file support.

In setup, select **Inspect an existing setup or backup without pairing** to inventory the card. For an older paired service, back up the card and use the reviewed helper update flow. Open the new Orbit tile. Only proceed if it explicitly offers the matching update. It keeps the existing key and saves the recognized service as /kaihen/plugins/OrbitDrive.pre-210-auto.bak. When Orbit offers **X → Review restore**, confirm to put the previous service back while preserving the key. If blocked, preserve the files. The wizard does not adopt an unknown installation or replace someone else's pairing.

If a new installation is interrupted, check the same card from the same computer. For a matching new installation, use **X** in Orbit to review rollback and confirm, then rescan in desktop setup to finish cleanup. This removes that pairing. Use the separate restore option for a recognized older service. If a file transfer stops, refresh and check the destination before retrying. A completed write can outlive the connection.

Use only a trusted private network. Do not forward ports. Discovery uses UDP 9093, live media and input use TCP 9091, and file operations use TCP 9094 during the paired stream. Guest networks may isolate devices. For troubleshooting, disable automatic source selection and test each connection separately.

## Switching connections, filenames and permissions

In Live Control, select USB-C for a wired session or Wi-Fi to connect wirelessly. These manual choices disable Auto switch. Enable **Stream → Auto switch** to prefer a connected USB cable. A wireless session may expose a Nintendo controller instead of Orbit’s file interface. Orbit briefly releases Wi-Fi and waits for a single compatible Combo interface before starting USB. The controller itself is never opened as a file device. If enumeration fails, Orbit returns to paired Wi-Fi. A failed cable attempt is suppressed until the cable is removed or Auto switch is reset. Finish transfers, eject mounted volumes and release control before switching.

The console may omit a name from directory listings even when the exact file can be opened. Orbit uses successful local transfer history and private filename hints to check for missing entries in the folder you open. Names are shown only when verified on that connected card. For a file created outside Orbit, use **Files → Advanced → Browse microSD → Find a missing Unicode name** inside its parent folder. Enter the name, including its extension. Orbit checks composed and decomposed spellings and does not rename the file.

In the Orbit menu bar, individual choices are for this connection. Explicit saved profiles remain separate and are tied to the verified app executable path and signing team. Temporary switches do not save permanent access. An update that changes the path or signing team may require a new approval. Emergency Stop revokes saved access.
