# Orbit Link 0.3.0

Orbit Link is an optional USB companion for [Orbit](../README.md). Install it if you want to see your console battery and attached Joy-Con colors on a Mac or Linux PC. You can use the gallery, browse a card, copy captures and manage homebrew without it.

![Orbit Link on a Switch 2 showing live battery, both Joy-Con colors and the Y and plus shortcuts](../docs/screenshots/orbit-link-switch2.png)

This is a 1280 × 720 capture saved with **Y** on a Switch 2 running the offline preview. The released offline build uses the same layout and omits the preview label.

## Choose an edition

| [Download from Releases](https://github.com/appleforever11/orbit-switch/releases/latest) | Update method |
| --- | --- |
| **Orbit-Link-0.3.0-Offline.zip** | Recommended. No network client. Update via a computer. The Mac app includes these two NROs. |
| **Orbit-Link-0.3.0-Online-Experimental.zip** | For owners who already use an internet connection on the console. Checks for a signed update only when you request one. |

Each ZIP has separate **switch-1** and **switch-2** folders. Use only the one made for your console. A working homebrew environment is required to run an NRO. Orbit Link does not install homebrew support or change firmware.

## First connection

1. Choose your console in Orbit. For a new installation on Mac, open the homebrew menu’s USB file service (MTP), then choose **Homebrew → Add Orbit Link**. For manual installation, extract the matching folder and copy its NRO to `/switch/OrbitLink/OrbitLink.nro` on the microSD. Make a backup before replacing an existing file.
2. Finish all transfers and eject the volume. Exit MTP. Keep the USB data cable connected to the computer, attach both Joy-Con and open **Orbit Link** in handheld mode.
3. Look for **Sending over USB** on the console. Open **Colors** on the computer to check the battery, shell and button readings. Stick ring colors are illustrative. Two charcoal Joy-Con can report identical values.
4. Press **+** to return to the homebrew menu. Restart MTP to browse the microSD again. Charging alone does not confirm a USB data connection.

**Save the screen** with **Y**. The release writes a numbered 24-bit BMP under `/switch` and keeps existing images. The preview writes to `/switch/OrbitLinkPreview`. Up to 100 numbered files fit in each location. Only the Orbit Link screen is captured. Nothing is uploaded. Exit with **+**, resume MTP and copy the file from the card.

## Updates

On an offline console, stay offline. Download the latest offline ZIP on your computer, close Orbit Link, back up the old NRO, then replace it with the matching file. Sparkle updates the Mac app and the copies inside it. It never replaces an NRO on your card automatically.

In the experimental online edition, **X** opens a confirmation and **A** checks GitHub. An available release shows its version. Press **A** again to download and install, or **B** to cancel. Leave power and the card connected until completion. Press **+** and reopen Orbit Link after a successful installation. This edition expects the exact installation path above. Some homebrew launchers use other paths or restrict network services. Use the manual method if a check fails.

An update must match this console model, have a newer version and pass signature and file checks. Orbit Link writes a temporary file, closes it and reads it back before moving the installed NRO to a versioned .bak file in the same folder. It attempts to restore that file if the final rename fails. If power fails between renames, use a computer to restore the .bak file as OrbitLink.nro. Keep a separate backup. Inspect any existing .bak or .download file before retrying.

**Test coverage** includes live offline USB and screen capture on Switch 2 with macOS, builds for both consoles, signed feed verification on a computer, and simulated update failure and rollback cases. The original Switch and on-console internet updates still need hardware testing. See [privacy](../docs/privacy.md) and [release instructions](../docs/releasing.md).
