# Capture Studio on macOS and Linux

For wireless capture or a new installation, see [Switch 2 setup](Orbit-2.1.0.md). For wireless quality, network history, playback delay and the card test, use **Live Control → Stream**. Adaptive quality changes pause while recording. The following instructions cover USB-C. With a compatible Switch 2 already running Orbit Combo, one USB-C cable can carry gameplay, console audio, controller input and file transfers. A stock USB connection, Orbit Link or MTP alone cannot stream gameplay.

## Connect and preview

1. Connect the bottom USB-C port directly to the computer with a data cable. Close competing USB video receivers. Use one Orbit receiver for the desktop and MCP clients.
2. Choose **Start receiver** if it appears. Check the connection indicator. Select **Preview** on the Switch 2 model or **Gallery** for the artwork.
3. Double-click the model or choose **Capture Studio**, the second dock item. Check for a fresh moving picture and the game audio meter before recording.
4. Choose a capture profile while idle. **720p60** is the recommended starting point when copying files.

| Profile | Use | Considerations |
| --- | --- | --- |
| 720p60 | Gameplay and concurrent transfers | An earlier Mac test received 480 picture updates in eight seconds during transfers. |
| 720p30 | Lower recording workload | Incoming video can update faster than the recording. |
| 1080p | Detailed images | A previous 11-second Mac test averaged about 35 picture updates per second. Transfers stalled in this mode. |

These measurements describe previous tests. Delivered frame rate varies with the scene, hardware and USB workload. Static menus may send very few updates.

## Record and save

- Choose **Record** from Console or Studio. **Pause** and **Resume** control the recording. Choose **Stop** and wait until saving finishes before quitting or unplugging.
- Choose **Screenshot** to save a PNG. **Library** shows local recordings, replays and screenshots. Open a thumbnail to view the file. Use **Open folder** to locate the captures.
- Enable **Game audio** before recording and check the meter. The source is the console’s audio stream. A silent menu may show little or no activity.
- To keep a recent moment, choose **Instant replay** before the event and select 30, 60 or 120 seconds. Use the save button after the event. Finish an active recording first. Saving, changing the replay duration or switching audio clears the buffer. It holds up to 256 MiB of compressed packets, so the available history can be shorter than requested.
- On Linux install FFmpeg with H.264 support, including `ffprobe`, and `xdg-utils`. On macOS Orbit uses AVFoundation for local movie previews. Keep FFmpeg available for H.264 gameplay capture.

## Transfer while playing

Open **Files**. Combo 1 supports the direct contents of `/Orbit` during gameplay. Card-wide operations need an existing paired Combo 2 installation or Orbit SD Live running with Combo 1. The receiver serializes file work. Wait for a current operation to finish before starting another.

If video is live but files stall, let the operation finish or report an error. Inspect the destination and recovery copies before retrying. Switch to 720p60 when idle. If needed, reconnect the cable or try another computer port after recording and transfers have stopped.

## Ask an agent to capture a test

Follow the [MCP setup guide](orbit-agent.md) and grant only the access needed. Try this prompt after setup.

> Check Orbit status and controller ownership. If recording access is enabled and the controller is available, request a turn, verify ownership and record up to 30 seconds without audio. Wait for finalization and report the result. Release your turn. Do not press any buttons or transfer files.

Agents can save an enabled replay buffer with recording access, including footage from before the grant. Audio requires additional permission. Clear unwanted history before granting access.

[Console downloads from 1.2.0](https://github.com/appleforever11/orbit-switch/releases/tag/v1.2.0) · [Privacy](privacy.md)
