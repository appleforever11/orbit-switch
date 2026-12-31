# Orbit for Switch and Switch 2

For new Switch 2 users, start with [desktop pairing and setup](../docs/Orbit-2.1.0.md). The Switch 2 tile includes the optional paired service. Press **Y** for the tools below.

One offline dashboard reports battery and Joy-Con colors, measures the microSD card, previews themes and offers optional USB file exchange. Use **one NRO per console**. Each model has its own binary because it uses a different console SDK.

| Console | File to install |
| --- | --- |
| Original Switch, Lite or OLED | `Orbit-Switch1.nro` |
| Switch 2 | `Orbit-Switch2.nro` |

Orbit needs a working homebrew environment. The desktop gallery, MTP file transfer and homebrew browser also work without the helper.

## Install or update

1. Close the console app. Start USB file transfer in the homebrew menu or use a card reader. For a local card, open **Gallery** in the sidebar and click the console name at the top of the detail area to select your model. For USB, Orbit identifies the model from the device. Confirm the destination card, then choose **Connect → Install or update Orbit…**. You can also use **Homebrew → Advanced**. Review the destination. Finish other transfers first. If the USB service cannot rename files, use a card reader for updates.
2. For a **manual** installation, choose **Connect → Show NRO in folder**. Back up your existing NRO before copying the matching file to `/switch/OrbitStorage/OrbitStorage.nro`. If you have only an old Orbit Link tile, replace its file at `/switch/OrbitLink/OrbitLink.nro` instead. The name shown in the homebrew menu comes from the new binary. If you already have both tiles, use the reviewed installer to consolidate them.
3. Eject the mounted card and exit MTP. Keep the USB data cable connected and launch **Orbit** from the homebrew menu. Allow the scan to complete. Open **Storage** on the desktop for the snapshot and **Connect → Joy-Con colors** for controller readings. Use one running helper at a time.

### Existing installations

The installer reuses a single Orbit Storage or Orbit Link path in place. If both older tiles are present, review the consolidation before proceeding. Orbit verifies the combined app at `/switch/OrbitStorage/OrbitStorage.nro` first. It then backs up a recognized, same-model Orbit Link to the computer and renames its card copy to `/switch/OrbitLink/OrbitLink.nro.bak`. Supporting files stay in place. If the model or app identity is uncertain or the USB service cannot rename files, the older Link tile remains. Use a card reader for a reviewed update when USB rename is unavailable.

Orbit 0.7.0 also includes the former **Orbit Themes** preview. On Switch 2, the reviewed installer recognizes the original standalone 0.1.0 build by its exact checksum. It backs up that NRO after verifying the new Orbit installation, then renames the old file to `/switch/OrbitThemes/OrbitThemes.nro.bak`. It leaves `Preview.bmp`, launcher themes and unknown builds in place.

The Mac app includes both files under `Contents/Resources/Orbit` inside the app bundle. Linux builds with the helpers enabled include them beside the portable executable in `Orbit/` or in `/usr/share/orbit-switch/Orbit` for the Debian package. For a source build, see [Build](../README.md#build). Updating the desktop alone leaves your card unchanged.

## Console controls

| Button | Action |
| --- | --- |
| **A** | Open the theme preview. **L / R** or Left / Right change designs. **Y** shows system information in this view. **B** closes details or returns to the dashboard. |
| **X** | After the scan, connect to a trusted USB host to enable or disable file exchange in `/Orbit` on the microSD. It starts off and turns off on disconnect. On the computer, open the snapshot's **Tools → USB file exchange → Refresh files**. |
| **Y** | From the dashboard, save a local image of the helper screen in an unused slot from `/switch/Orbit-00.bmp` to `/switch/Orbit-99.bmp`. |
| **+** | Exit Orbit. Finish transfers first. Start MTP again for regular card access. |

The scan reports folder names, counts and sizes. The original Switch can also provide SD title metadata and artwork. The storage map reflects launch time. Restart the helper for a new scan after changes. File exchange allows the connected USB host to read and add files directly inside `/Orbit`. Choose a trusted computer and turn exchange off when finished.

If the battery appears without colors, attach both Joy-Con or connect a paired set. Ring colors are illustrative. If the computer sees only charging, check the data cable, exit any other USB service and keep the helper open. For normal file browsing, exit the helper and start MTP instead.

See [USB compatibility](../docs/usb-compatibility.md), [privacy](../docs/privacy.md) and [release instructions](../docs/releasing.md). The old Orbit Link preview and experimental updater are separate developer builds. They are excluded from desktop packages.
