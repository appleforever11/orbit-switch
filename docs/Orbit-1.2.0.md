# Orbit 1.2.0 · Play, record and transfer over one USB-C cable

I built Orbit 1.2 so I could save the last 30 seconds of a game, send a file to my Switch 2 and ask an AI agent to check the screen without changing USB modes.

**For Apple silicon Macs with a compatible Switch 2 running Orbit Combo.** The Mac download and Orbit Link alone cannot enable gameplay capture on a stock console. The new capture and MCP features are Mac-only.

## A new live view

Open **Connect a console → Agent control · Dockless USB-C**. I put **USB file exchange** and **Browse microSD…** side by side above the preview so both stay within reach without scrolling past the game. Check the incoming resolution, picture rate, USB traffic and audio level while you play, or switch to full screen.

## Capture Studio with game audio and Instant Replay

- **Record gameplay** as an H.264 MP4 with optional 48 kHz stereo AAC audio directly from the console. Pause, resume or grab a full-resolution PNG.
- **Save a moment after it happens.** Turn on a 30, 60 or 120 second replay buffer before playing, then click **Save replay**. Saving starts a fresh buffer. The 256 MiB limit means busy scenes can shorten the available history.
- **Choose a profile.** I recommend 720p60 for gameplay with transfers. Choose 720p30 to reduce recording load or 1080p for more detail.

In Zelda, I saved a 30-second replay with 1,800 frames and zero reported encoder drops. I compared matching sounds and frames in the recording and replay. Their relative timing agreed to within 1 ms in that test.

## Connect Codex, Claude or ChatGPT with 25 MCP tools

Choose a client and click **Copy setup prompt**. Codex and Claude can launch Orbit’s built-in MCP server locally. ChatGPT needs a supported workspace and a separately authorized OpenAI Secure MCP Tunnel.

Start with this prompt once connected.

> Check Orbit’s status and tell me which permissions are enabled. If screen viewing is allowed, read the current menu. Leave the controller and files untouched.

Grant access separately for actions like viewing the screen, reading text, using the controller, recording video, capturing audio and transferring files. Permissions start off, apply to connected clients in the session and reset on disconnect. **Block all agents** revokes access.

## Simultaneous USB transfers during gameplay

I moved the character and camera while transferring files over the same USB-C connection. I verified the upload and download byte for byte and measured 480 picture updates in eight seconds at 720p.

**Use 720p60 for transfers.** At 1080p I measured about 35 updates per second in one sample and saw transfers stall. On Combo 1, gameplay transfers use the `/Orbit` folder. Card-wide browsing requires the SD Live helper or an existing paired Combo 2 setup. I haven’t verified card-wide gameplay transfers after a fresh Combo 2 startup.

[Capture Studio guide](capture-studio.md) · [AI setup and permissions](orbit-agent.md) · [Privacy](privacy.md)
