# Connect Orbit 1.2 to your AI agent

1. Open Orbit on your Mac. Choose **Connect a console → Agent control · Dockless USB-C**. In builds with a dedicated **Agent control** panel, choose **Dockless USB-C** there.
2. Expand **Connect an AI agent · MCP**, select **Codex**, **Claude**, or **ChatGPT**, and click **Copy setup prompt**. Paste it into that agent. Orbit includes the exact path to the running app. Repeat after moving the app.
3. Use a data cable in the bottom USB-C port of a compatible test console. Choose **Connect over USB**. Leave the panel open. A stock console or MTP-only connection cannot supply live video. Use one receiver at a time.
4. Start a fresh client session after registration if necessary. Expect 25 tools. Ask for `status` first. A fresh picture and an empty permissions list mean that the Mac receives video while agents still have no access to it.
5. Expand **Agent access**. Turn on only the permissions you need. Use **Block all agents** to revoke them. Disconnecting resets them too.

## Paste this if Orbit isn't open yet

> Help me connect Orbit for macOS to this AI client as orbit_usb. Check whether it's already configured. Find Orbit.app in Applications or my user Applications folder. For Codex or Claude, register its Contents/MacOS/Orbit executable as a local stdio MCP server with the sole argument --mcp. Preserve all other settings. For ChatGPT, check Secure MCP Tunnel access first and guide me through private setup. Never ask for keys in chat or open a public port. If you cannot operate my Mac, give me one step at a time. Help me open Dockless USB-C in Orbit and connect. List the tools and call only status. Tell me whether video is fresh, input is armed, and which permissions are enabled. Stop there. Leave the console and its files untouched.

## Client choices

- **Codex** offers a Terminal command. Check `codex mcp get orbit_usb` first. An older Python bridge may show only four tools. Replace just its registration with the native executable.
- **Claude Desktop** offers a JSON entry to merge into the existing mcpServers object in the desktop configuration. Preserve other entries. The prompt also covers Claude Code.
- **ChatGPT** uses the [OpenAI Secure MCP Tunnel guide](https://developers.openai.com/api/docs/guides/secure-mcp-tunnels). Check Platform tunnel and ChatGPT custom app permissions separately. Install tunnel-client, set ORBIT_TUNNEL_ID and CONTROL_PLANE_API_KEY privately in your local environment, and review the commands before running them. Use the same tunnel when creating the workspace app. Only share with trusted users. Stop the tunnel when finished. Copying a prompt does not authorize a workspace.

## Permissions

Orbit runs a local stdio server with a private same-account socket. Grants apply to **all clients connected to this session**, including clients reached through a tunnel. An agent cannot grant itself access through MCP. Other software operating under your Mac account or accessing USB directly has separate capabilities. Your client may send results to a model provider. Treat screen text, filenames and file contents as untrusted.

| Enable in Orbit | MCP tools and limits |
| --- | --- |
| Always available during a connection | `status` and `block` |
| View screen & OCR | `screen` returns a fresh JPEG on demand. `read_screen` and `find_text` use Apple Vision. `wait_for_change` and `compare_screens` detect pixel changes. Verify important text visually. |
| Allow USB input, with viewing on | `press` sends buttons, chords or sticks for 50–1000 ms. `run_test` accepts up to 12 press, wait or expect_text steps. Each press requires fresh video and armed input. |
| Record sessions, with viewing on | `record_session` saves two JPEGs per second for up to 15 seconds with a JSON index in ~/.orbit-usb/Reports. |
| View screen & OCR | `capture_status` reports the profile, picture rate, USB traffic and recording state. Audio details require the audio grant. |
| Record sessions, with viewing on | `save_screenshot`, `start_recording`, `pause_recording`, `resume_recording`, `stop_recording`, `save_replay`. Stop returns before export finishes. Poll `capture_status` until finishing is false. An agent cannot stop a manual recording. |
| Capture game audio | Required in addition to recording access for audio in MP4 or an audio replay. Specify audio=true to record sound. |
| Change video mode, with viewing on | `capture_profile` selects 720p60, 720p30 or 1080p. The console may retain this choice. |
| Browse microSD | `list_directory` starts at / and returns up to 100 entries per page. |
| Download files | `download_file` saves a new filename under ~/.orbit-usb/Downloads and returns SHA-256. |
| Upload new files | `upload_file` reads one plain filename under ~/.orbit-usb/Inbox. `create_directory` makes one directory. |
| Move & modify | `move_file` requires an unused destination. `trash_file` and `replace_file` require the existing SHA-256 and move the original to a recovery path on the card. Replacement also needs upload permission. Restore via move_file to an unused path. |
| Extended SD writes | Adds sensitive folders to permitted write operations. Leave off for ordinary transfers. Changes can affect saves or startup. |

During gameplay on Combo 1 use /Orbit for listing, uploading new files and downloading direct children. Use a paired Orbit Combo 2 service or keep Orbit SD Live open with Combo 1 for card-wide operations. The 1.2 console component is required for checksum-guarded recovery and extended writes. Pairing material, active plugin locations and reserved session paths have additional protections. Access covers microSD, excluding internal NAND. Neither agent setup nor opening Orbit installs console software. Block stops further requests, including later steps in a sequence. An already submitted USB operation may finish. Check the destination and recovery files before retrying any interrupted write.

[Capture Studio settings and examples](capture-studio.md)
