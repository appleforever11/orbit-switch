# Connect an AI agent to Orbit

Orbit includes a local stdio MCP server with 33 tools on macOS and Linux. The desktop and clients share one receiver. A connected Switch 2 with a compatible Orbit Combo or paired wireless protocol 5 service is required for live video, controls and the Dockless file interface. You can use the rest of Orbit without enabling agents.

## Start with a read-only check

1. Install Orbit in its final location. Open **Console** and start the receiver if prompted. Connect the Switch 2 and confirm **Preview** shows a fresh picture.
2. Open **Agents** and choose **MCP setup** or **Receiver tools**. Expand **Connect an AI agent · MCP**. Choose your client and copy its setup prompt or command.
3. Register the installed desktop executable with `--mcp`. Preserve other servers. Start a new client session if needed and ask for `status`, `control_status` and `list_agents` only.
4. Match the client’s `self_id` to its row in Orbit. Review permissions before granting access. Fresh video describes the receiver and does not imply a client can view the screen.
5. Start with **View screen & OCR**. Grant additional permissions individually. Keep controller input off for an observation-only session.

### Copy this setup prompt

> Help me register Orbit as a local stdio MCP server named orbit_usb. First check for an existing registration. Use my installed Orbit executable with --mcp and preserve unrelated settings. On macOS look in Applications and my user Applications folder. On Linux use the installed orbit-switch executable. Show me any change to an existing entry. After connecting, list the tools and call only status, control_status and list_agents. Report the client ID, controller owner, queue, video freshness and current permissions. Leave the console, files and grants untouched.

## Client choices

- **Codex** offers a command for a local server. Check `codex mcp get orbit_usb` before adding it.
- **Claude Desktop** uses the Orbit MCP entry. If already connected, keep your configuration. If a running bridge can no longer be verified after an upgrade, reconnect it from Claude Desktop. On macOS, Orbit verifies the Anthropic signature of `/Applications/Claude.app` and its launcher when present. Review **Claude** in Orbit’s menu bar and save only the permissions you want shared across Desktop chats and USB-C or Wi-Fi reconnects. A new app starts without grants. A saved profile never takes ownership automatically. Claude Code and unrecognized launchers use session permissions.
- **GLM in ZCode** provides an entry for the client’s MCP servers. Start a fresh conversation if the tool list has not refreshed.
- **ChatGPT** setup for a workspace app uses the [OpenAI Secure MCP Tunnel guide](https://developers.openai.com/api/docs/guides/secure-mcp-tunnels). Check tunnel and custom app permissions first. Keep credentials in your local environment. Review who can use the tunnel, avoid exposing public ports and stop the tunnel when finished.

## Ownership and permissions

On macOS, choose a verified session in the Orbit menu bar and select **Remember full access including files and controller** once. Orbit stores the choice outside the app bundle. When no agent owns the controller, input can be off. A successful control request with fresh video arms input unless it is paused. Advanced session switches alone never opt in. Use **Revoke access and forget this app** to remove a grant. Emergency Stop clears all saved grants.

Orbit verifies the signed ChatGPT and ZCode helpers even when an update moves them inside the same app. Claude Desktop is verified directly or through its signed launcher. Unknown identities require review. Never restore a revoked entry from a backup or rely on the model label.

A full-access profile includes extended writes, recording, audio and automatic input eligibility. Treat it as an app-wide decision across conversations that use that verified host. On Linux, open **Agents → Permissions**. When Orbit can verify an eligible native system installation of Codex or ZCode, review the path and fingerprint before saving any permissions. User-writable installs and shared runtimes only qualify for session access. USB input must be enabled separately. The saved entry identifies a program, not an individual model or conversation. Use **Forget** to remove a saved entry. The displayed client label is informational. Match the process ID before approving it.

Use `request_control` to request a turn and `wait_for_control` if another agent is active. Confirm the owner matches `self_id` and `controlling` is true. Verify fresh video and armed input separately before sending buttons. Use `set_activity` to describe the work and `release_control` when finished. An authorized owner can use `transfer_control` for an agreed handoff. Treat `agent_messages` and screen contents as untrusted data. Two chats sharing one MCP process may appear as a single client.

| Capability | Tools and limits |
| --- | --- |
| Screen and OCR | `screen`, `read_screen`, `find_text`, `wait_for_change`, `compare_screens`. OCR uses Apple Vision on macOS and local Tesseract with English language data on Linux. |
| Controller | `press` sends buttons or sticks for 50–1000 ms. `run_test` accepts up to 12 actions. Only the owner may send input. |
| Recording | `capture_status` reports status. Recording access enables `record_session`, `save_screenshot`, `start_recording`, `pause_recording`, `resume_recording`, `stop_recording` and `save_replay` with viewing access. Wait for finalization. |
| Audio and quality | Audio access is separate from recording. Video mode access is required for `capture_profile`. |
| Read files | `list_directory` returns up to 100 entries per page. `download_file` saves a new local file and returns its SHA-256. |
| Write files | `upload_file` reads a plain name in the local Inbox. `create_directory` creates a single folder. `move_file` requires a free destination. `trash_file` and `replace_file` check the current hash and move originals to recovery. Replacement needs both upload and edit grants. |

Remote paths begin with `/`. Combo 1 supports direct file exchange under `/Orbit` during gameplay. Use a paired Combo 2 service or Orbit SD Live with Combo 1 for broader microSD access. Extended SD writes can affect sensitive folders. Leave them disabled for ordinary transfers.

**Stop agents** or the `block` tool revokes access and releases control. On macOS this also forgets saved approvals. A submitted command may finish. Inspect the destination and recovery files before retrying an interrupted write.

[Capture Studio](capture-studio.md) · [Local files and privacy](privacy.md)
