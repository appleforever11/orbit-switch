# Privacy and support in Orbit

## Optional usage counts

The first time you open Orbit, choose **Don’t Share** or **Share**. Closing the question leaves sharing off and Orbit asks again next time. You can change your choice under **Help & feedback → Privacy**. All tools work either way. The update preference is independent.

If you opt in, Orbit sends an activity count when you open the app or first interact with it on a new UTC day. It also counts which supported tools you open. Each installation records at most one count of each kind per UTC day. A count contains only the platform (macOS or Linux) and a category. The categories are active, files, captures, homebrew, backups, studio, colors, link and releases.

There is no installation ID, user ID, account, console identifier, location field, timestamp, file or diagnostic text in these messages. Orbit keeps the consent choice and today's counted categories in a local file called `optional-usage.json` next to its settings. It skips missed counts instead of queuing them for later. Turning off sharing stops new counts. Counts already included in a total cannot be linked back to you.

The developer uses the totals to improve Orbit. The [collector](../services/google/Code.gs) adds counts to private daily totals, keeps 90 days of them and emails daily summaries to the developer. Aggregate emails can remain in the developer's mailbox. Active installations are an estimate among people who opt in. They cannot measure unique people or track anyone across days.

## Diagnostics and reports

Use **Help & feedback** or **F1**. A local log contains the app version, platform, processor architecture and up to 80 recent session events, with time relative to launch. It excludes file names, paths, USB identifiers, raw error messages, console nicknames, images and report text. Orbit holds events in memory until you clear them or close the app. **Save log** writes a text file to a location you select. **Copy log** sends that text to your system clipboard.

A private report is separate from usage sharing. It contains the category, title, message, app version, platform and only the log you explicitly include. **Review report** shows a snapshot. **Send privately** delivers it through Google Apps Script to the developer's private mailbox. It can be retained there to investigate the issue. No reply address is collected automatically. Do not include secrets, passwords or private files. Use a public GitHub issue for a discussion if appropriate.

**Copy report and open GitHub** copies your reviewed report to the clipboard and opens a template. It does not put your message or log in a URL or create an issue automatically. Review the content again before submitting. GitHub issues are public under your GitHub account. The developer receives a link by email when a new issue opens.

## Switch 2 local network

Pairing creates a random key on the computer and card. Keep both private. The optional service starts with kaiHEN and can receive pairing challenges even when Orbit is closed. On a trusted private LAN, Orbit can broadcast authenticated discovery requests, remember a selected address and carry encrypted video, audio, control reports and file data. The current service lets the paired computer list, download, create, move and update files under the same card rules as USB Combo 2. Version 4 wireless sessions still expose only direct files in /Orbit. File capabilities do not grant agent access. Existing consent, control and extended-write rules apply on both transports. Orbit retains an opaque local pairing identifier in memory to match pending queue items after a wireless reconnect. No interrupted transfer restarts automatically. The optional connection test uses a temporary file at the card root. See the [connection guide](Orbit-2.1.0.md) for ports and rollback.

Orbit stores non-ASCII filename hints locally per pairing so it can check missing directory entries against the card. Recovery records on the card include original paths, sizes, timestamps and hashes. Keep these records private.

## Finder and desktop volumes

Orbit’s WebDAV bridge listens only on 127.0.0.1 using a new port and random URL path per mount. It rejects foreign Host headers and browser Origin headers. File data may be staged temporarily on the computer. Other local apps running as you may access a mounted volume. Treat mount URLs, paths and file names as private. Eject the volume after copying. Switching paired sessions invalidates the old card token.

## Network services

Internet connections expose network information such as an IP address to the receiving provider. Google processes private report and count requests. The collector does not ask for or save IP addresses. Provider infrastructure may process request metadata under its own policies. See [Google's privacy policy](https://policies.google.com/privacy).

On macOS, Sparkle checks a signed feed hosted by GitHub. The system profile option is off. Automatic checks can be disabled in **About & updates**. GitHub also hosts downloads, public issues and the community release information requested in the app. See [GitHub's privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement). Linux updates are manual.

## Console helper

The unified offline Orbit helper sends device, battery, controller and storage information over USB. Optional file exchange reads and writes the selected card. Keep the card and exported diagnostics private. The earlier [Orbit Link release](https://github.com/appleforever11/orbit-switch/releases/tag/v1.2.0) includes a separate experimental edition with manually requested online updates. Orbit 2.0.0 is a desktop update.

## Homebrew Store and Manager

Opening Homebrew loads the bundled catalog and periodically refreshes public release metadata from Brewstore. As you browse, Orbit can request publisher artwork from GitHub or GitLab. Opening an app can request release notes and a README from GitHub and load preview images. Hosts receive the requested URLs and ordinary connection information. Installing, updating or saving a local copy can download a release on the computer.

Orbit saves favorites, release hashes from older queues, download records, first-seen dates and library scans in Store.json beside its preferences. Scans include app names, paths, versions, sizes, checksums and small icon thumbnails. Use **Installed → Edit saved library → Forget scan** while disconnected to remove a scan. Artwork and downloaded files are cached separately. On macOS, Orbit requests a temporary Finder Locations entry for its mounted card and removes its own entry on eject.

Orbit reads installed app metadata and icons locally. Refreshing releases requests the [public Brewstore catalog](https://github.com/HerXayah/brewstore-repo) and may fetch Sphaira’s ZIP to calculate its Switch 2 executable checksum. **Check ZIP**, saving an archive and confirming a catalog installation contact the selected publisher’s release host on GitHub or GitLab. These services and their download providers receive ordinary request information including your IP address and the requested asset. Orbit compares installed checksums locally. Your inventory, local paths and installed versions stay on your computer.

Optional daily checks request catalog metadata while Orbit is open. Package downloads and the latest catalog are cached locally. Clear cache removes downloads while retaining the catalog. Orbit stores local package receipts with destination paths and hashes, settings backup locations, and recovery records including originals when retained. Package review can download a requested release before you confirm any changes to the selected card. Card migration temporarily stages the selected data on the computer.

Storage scans and duplicate checks run locally. Exported reports can include relative paths and metadata hashes. Configuration backups may include private settings and credentials. Choose a private destination and review files before sharing. Finder metadata recovery copies remain in Orbit's application support folder until you remove them.

Orbit remembers up to five selected local folder paths in its preferences. Use **Recent folders → Clear recent folders** to remove them. The transfer queue is kept in memory. Selected activity details can also appear in the local audit log. Homebrew backups contain the previous executable, its SD-relative path, version, timestamp and checksum. They are stored in **Homebrew Backups** beside the preferences. One-click updates retain a backup automatically. Shared USB-C updates can also retain previous copies on the card. An interrupted operation can leave recovery files on disk. Orbit never uploads these backups.

## Capture Studio and optional agents

Orbit receives console video and game audio over USB or paired Wi-Fi. It does not need your computer’s microphone. A replay buffer keeps recent compressed video and audio in memory when enabled. Clear sensitive footage before granting an agent recording access.

The local receiver stores captures under `~/.orbit-usb/Captures`. Session reports use `Reports`, uploads use `Inbox`, and downloads use `Downloads` under the same directory. Orbit uses Apple Vision on macOS and local Tesseract on Linux for screen recognition. FFmpeg and FFprobe can process local video on Linux.

The MCP server communicates through local stdio and a private same-account socket. Permissions apply per client. Conversations that share a process can share access. A model provider may receive data your client requests, including screenshots and file contents. A tunnel can extend access to additional users. Other programs running as your account can access files independently of Orbit.

On macOS, optional saved permissions are tied to verified apps. Full access includes recording, extended microSD writes and controller eligibility. On Linux, access normally expires with the session. Eligible system-installed native clients can be remembered by path and executable fingerprint. Shared runtimes and user-writable installs remain session-only. **Stop agents** releases control and revokes grants, including remembered access on both platforms. Operations already submitted may finish.

The receiver keeps a local activity log under `~/.orbit-usb/activity.jsonl` and one previous file. Entries can include timestamps, agent labels, operations, file paths, button presses and outcomes. Treat these files as private. They are separate from optional usage counts. Review any evidence before sharing it.

[Agent setup and permissions](orbit-agent.md)
