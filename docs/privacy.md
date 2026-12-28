# Privacy and support in Orbit

## Optional usage counts

The first time you open Orbit 0.2 or later, choose **Don’t Share** or **Share**. Closing the question leaves sharing off and Orbit asks again next time. You can change your choice under **Help & feedback → Privacy**. All tools work either way. The update preference is independent.

If you opt in, Orbit sends an activity count when you open the app or first interact with it on a new UTC day. It also counts which of eight tools you open. Each installation records at most one count of each kind per UTC day. A count contains only the platform (macOS or Linux) and a category. The categories are active, files, captures, homebrew, backups, studio, colors, link and releases.

There is no installation ID, user ID, account, console identifier, location field, timestamp, file or diagnostic text in these messages. Orbit keeps the consent choice and today's counted categories in a local file called `optional-usage.json` next to its settings. It skips missed counts instead of queuing them for later. Turning off sharing stops new counts. Counts already included in a total cannot be linked back to you.

The developer uses the totals to improve Orbit. The [collector](../services/google/Code.gs) adds counts to private daily totals, keeps 90 days of them and emails daily summaries to the developer. Aggregate emails can remain in the developer's mailbox. Active installations are an estimate among people who opt in. They cannot measure unique people or track anyone across days.

## Diagnostics and reports

Use **Help & feedback** or **F1**. A local log contains the app version, platform, processor architecture and up to 80 recent session events, with time relative to launch. It excludes file names, paths, USB identifiers, raw error messages, console nicknames, images and report text. Orbit holds events in memory until you clear them or close the app. **Save log** writes a text file to a location you select. **Copy log** sends that text to your system clipboard.

A private report is separate from usage sharing. It contains the category, title, message, app version, platform and only the log you explicitly include. **Review report** shows a snapshot. **Send privately** delivers it through Google Apps Script to the developer's private mailbox. It can be retained there to investigate the issue. No reply address is collected automatically. Do not include secrets, passwords or private files. Use a public GitHub issue for a discussion if appropriate.

**Copy report and open GitHub** copies your reviewed report to the clipboard and opens a template. It does not put your message or log in a URL or create an issue automatically. Review the content again before submitting. GitHub issues are public under your GitHub account. The developer receives a link by email when a new issue opens.

## Network services

Internet connections expose network information such as an IP address to the receiving provider. Google processes private report and count requests. The collector does not ask for or save IP addresses. Provider infrastructure may process request metadata under its own policies. See [Google's privacy policy](https://policies.google.com/privacy).

On macOS, Sparkle checks a signed feed hosted by GitHub. The system profile option is off. Automatic checks can be disabled in **About & updates**. GitHub also hosts downloads, public issues and the community release information requested in the app. See [GitHub's privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement). Linux updates are manual.

## Orbit Link on the console

Orbit Link sends battery and controller status and color fields over the USB cable. Saving a screen with **Y** stores a local image on the card. The desktop usage choice is independent of both features. The offline edition has no network updater.

The experimental online edition only contacts GitHub after **X** and an explicit confirmation. It requests a public file for the selected console generation, then a signed release’s NRO only if you choose to install it. GitHub receives ordinary request information such as your IP address, the model-specific path and an Orbit Link user agent. No controller readings, captures, account details, logs or serial numbers are included. Orbit Link does not enable networking or run background update checks.

## Homebrew Store and Manager

Opening Homebrew loads the bundled catalog and periodically refreshes public release metadata from Brewstore. As you browse, Orbit can request publisher artwork from GitHub or GitLab. Opening an app can request release notes and a README from GitHub and load preview images. Hosts receive the requested URLs and ordinary connection information. **Get** and **Queue for install** download the selected release on the computer.

Orbit saves favorites, queued release hashes, download records, first-seen dates and library scans in Store.json beside its preferences. Scans include app names, paths, versions, sizes and checksums. Use **Library → Edit saved library → Forget scan** while disconnected to remove a scan. Artwork and downloaded files are cached separately. On macOS, Orbit requests a temporary Finder Locations entry for its mounted card and removes its own entry on eject.

Orbit reads installed app metadata and icons locally. **Check for updates** requests the [public Brewstore catalog](https://github.com/HerXayah/brewstore-repo) and may fetch Sphaira’s ZIP to calculate its Switch 2 executable checksum. **Check ZIP**, saving an archive and confirming a catalog installation contact the selected publisher’s release host on GitHub or GitLab. These services and their download providers receive ordinary request information including your IP address and the requested asset. Orbit compares installed checksums locally. Your inventory, local paths and installed versions stay on your computer.

Optional daily checks request catalog metadata while Orbit is open. Package downloads and the latest catalog are cached locally. Clear cache removes downloads while retaining the catalog. Orbit stores local package receipts with destination paths and hashes, settings backup locations, and recovery records including originals when retained. Package review can download a requested release before you confirm any changes to the selected card. Card migration temporarily stages the selected data on the computer.

Storage scans and duplicate checks run locally. Exported reports can include relative paths and metadata hashes. Configuration backups may include private settings and credentials. Choose a private destination and review files before sharing. Finder metadata recovery copies remain in Orbit's application support folder until you remove them.

Orbit remembers up to five selected local folder paths in its preferences. Use **Recent folders → Clear recent folders** to remove them. Transfer history is in memory only. Homebrew backups contain the previous executable, its SD-relative path, version, timestamp and checksum. They are stored in **Homebrew Backups** beside the preferences. The backup checkbox starts on for updates. Clearing it discards temporary recovery files after success. An interrupted operation can leave recovery files on disk. Orbit never uploads these backups.

## Capture Studio and optional agents

Orbit receives console video and audio over USB. It uses the console audio stream, without requesting the Mac microphone. Movies, screenshots, session reports and file transfers stay in the current Mac account under ~/.orbit-usb. Use **Show captures** to review or delete recordings. Instant replay is off by default. Its bounded memory buffer clears on disconnect or when disabled. The selected console resolution can persist after disconnect.

The optional MCP bridge uses local stdio and a private same-account socket. Session grants apply to all clients with access to that socket. Other programs running as the same user may access local files or USB independently. Screen captures, OCR results, file names and tool responses may reach the AI provider you choose. An authorized tunnel can extend access to remote clients. Never share pairing keys, private captures or tunnel credentials in a bug report. Stop any tunnel after use.

Recording access permits saving the enabled replay history. Clear old footage before granting it. **Revoke access** cancels agent permissions. A USB operation already submitted can finish. Completed captures and downloaded files are retained.
