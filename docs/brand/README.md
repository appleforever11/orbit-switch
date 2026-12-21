# Orbit

![Orbit desktop companion for Switch and Switch 2](Orbit.jpg)

The Orbit icon pairs a cyan and coral controller in the shape of an O, crossed by a silver ring. The full app name is **Orbit**. The console companion is **Orbit Link**.

| Asset | Purpose |
| --- | --- |
| [1024 px app icon](../../assets/Orbit.png) | Desktop packages and large placements |
| [192 px mark](../../assets/Orbit-192.png) | Window icon and wordmark |
| [256 px Orbit Link tile](../../assets/Link.jpg) | Console homebrew menu |
| [1280 × 640 cover](Orbit.jpg) | Project announcements and social previews |
| [Gallery screenshots](../screenshots) | Switch, Switch 2, rear view, detached controllers and colors |

The interface uses Inter for text and Lucide for symbols. The Graphite studio has a charcoal background (`#16181A`) and nearly white type (`#F4F5F7`). Cyan (`#59CEF9`) and coral (`#FF8667`) pick up the two controller colors. Green indicates a connection or a successful operation.

I rendered the cover using the desktop app’s meshes, lighting and reflection pass. Run `cargo run --locked --example cover -- Orbit-cover.png` to generate it. The screenshots in the media kit show the macOS window with native glass. Run `ORBIT_CAPTURE=gallery.png cargo run --locked` to capture the cross-platform shader version. This mode skips device discovery and uses the default preferences. Set `ORBIT_VIEW` to `lagoon`, `twilight`, `classic`, `rear`, `detached`, `studio` or `colors` for the other views.

Orbit is an independent project. Nintendo product names and marks belong to their respective owners.
