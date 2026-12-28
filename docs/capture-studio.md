# Capture Studio for Mac

**Record a session, save the last few seconds, or have an agent check the result of a controller input.** With a compatible Switch 2 USB service, one cable carries the picture, console audio, controller input and file transfers.

## Get connected

1. Use an Apple silicon Mac, a USB data cable and a Switch 2 already running a compatible Orbit Combo service. Connect the bottom USB-C port directly to the Mac. Close any other USB video receiver. Stock USB and MTP alone do not provide capture. The bundled Orbit Link companion serves a different purpose.
2. Open **Connect a console → Agent control · Dockless USB-C → Connect over USB**. Builds with the separate **Agent control** panel put **Dockless USB-C** there.
3. Choose **720p60** for gameplay with file transfers. Give the stream a moment to change resolution. Watch the live dimensions, picture update rate, USB traffic and audio meter.
4. Click **Record**, then **Pause**, **Resume** or **Stop recording**. Wait for **Saved** before quitting. **Show captures** opens the private Captures folder. **Screenshot** saves a PNG at the current picture size. **Full screen** enlarges the live view. Use Escape to return.
5. For instant replay, open **Audio level and instant replay**, choose a duration before the event and then select **Save replay**. Saving starts a fresh buffer. Replay uses up to 256 MiB of compressed USB packets, so motion and resolution affect how much history fits. The tiled USB stream needs a complete picture to begin a replay. Turn replay off to clear its history.

| Profile | Choose it for | What to expect |
| --- | --- | --- |
| 720p60 | Motion and concurrent file transfers | In a timed gameplay test I received 480 updates in eight seconds during transfers. |
| 720p30 | Smaller recording workload | The Mac limits the recording rate. The incoming USB stream can run faster. |
| 1080p | More detail in screenshots and recordings | I measured about 35 updates per second in one 11-second gameplay sample. File transfers stalled in this mode during my tests. |

Orbit writes timestamped H.264 MP4s. The high bitrate option raises the encoder target from 12 to 24 Mb/s. Actual bitrate depends on the picture. Static menus can send very few updates. Game audio uses 48 kHz stereo AAC from the console. The level slider changes recorded audio. Orbit does not record your Mac microphone. **Silent** means the console is sending quiet samples. If the signal is missing, wait or turn off **Game audio** to record video alone.

## Transfer while you play

**USB file exchange** and **Browse microSD…** share a row above the preview. Exchange is the fastest way to work in /Orbit. It accepts new files and saves copies back to the Mac. On Combo 1 it works with direct children under 4 GiB. Use a unique filename. Keep each transfer running until it finishes.

For card-wide browsing, use an existing paired Combo 2 installation or keep Orbit SD Live open on Combo 1. Closing that helper to launch a game on Combo 1 leaves the /Orbit exchange available. Protect your pairing key. Orbit does not install a console loader, access internal NAND or provide a pairing key in the Mac download.

If a file transfer stalls, check the destination before retrying. Wait for the operation to finish or report an error. Switching to 720p60 and reconnecting the cable on another Mac port recovered the test connection. Keep a copy of important files.

## Ask an agent to capture a test

Follow the [MCP setup guide](orbit-agent.md). Enable only the grants needed for your test. You can paste this after setup.

> Check capture status. If I have allowed a mode change, select 720p60 and wait for fresh video. Record up to 30 seconds without audio. Ask me to reproduce the issue. Stop the recording, wait for the MP4 to finish and tell me where it was saved. Leave controller input and the microSD alone.

Agents cannot turn on replay buffering. An agent with recording access can save a replay you enabled locally, including earlier footage still in the buffer. Audio access is also required for a replay containing sound. Clear the buffer before granting access if you want to exclude earlier footage.
