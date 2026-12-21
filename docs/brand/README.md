# Orbit

![Orbit on macOS with a connected Nintendo Switch 2 in the Twilight studio](../screenshots/twilight-connected.jpg)

[Download the media kit](https://github.com/appleforever11/orbit-switch/releases/download/v0.1.0/Orbit-Media.zip) · [Browse the Twilight gallery](../../README.md#twilight-gallery)

The Orbit icon pairs a cyan and coral controller in the shape of an O, crossed by a silver ring. The full app name is **Orbit**. The console companion is **Orbit Link**.

| Asset | Purpose |
| --- | --- |
| [1024 px app icon](../../assets/Orbit.png) | Desktop packages and large placements |
| [192 px mark](../../assets/Orbit-192.png) | Window icon and wordmark |
| [256 px Orbit Link tile](../../assets/Link.jpg) | Console homebrew menu |
| [1280 × 640 cover](Orbit.jpg) | Project announcements and social previews |
| [Twilight on macOS](../screenshots/twilight-connected.jpg) | Connected Switch 2 with the microSD card mounted in Finder |
| [Gallery screenshots](../screenshots) | Both consoles, detached Joy-Con, rear view, studio controls and color picker |

The interface uses Inter for text and Lucide for symbols. The Graphite studio has a charcoal background (`#16181A`) and nearly white type (`#F4F5F7`). Cyan (`#59CEF9`) and coral (`#FF8667`) pick up the two controller colors. Green indicates a connection or a successful operation.

I included nine full-resolution PNG screenshots in the media kit. The lead image shows a connected console. The other eight show the macOS gallery with native glass and no device connected. To match the lead image, select **Studio controls → Twilight** and enable **Show screen artwork**.

![Orbit desktop companion for Switch and Switch 2](Orbit.jpg)

I rendered the cover using the desktop app’s meshes, lighting and reflection pass. Run `cargo run --locked --example cover -- Orbit-cover.png` to generate it. Run `ORBIT_CAPTURE=gallery.png ORBIT_VIEW=twilight cargo run --locked` to capture the cross-platform shader version of Twilight. This mode skips device discovery and uses the default preferences for other settings.

Orbit is an independent project. Nintendo product names and marks belong to their respective owners.
