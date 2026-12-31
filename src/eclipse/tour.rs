//! An isolated first-run workspace. Only the renderer is shared with the
//! live session. Actions here have no receiver, catalog or filesystem handle.
use super::*;

const STEPS: [(&str, &str, [&str; 3]); 5] = [
    (
        "Welcome to Orbit",
        "YOUR SWITCH 2, ON YOUR DESKTOP",
        [
            "Watch on a larger screen, play with a controller and save your favourite moments.",
            "Already paired? Open Live Control to choose USB-C or Wi-Fi.",
            "Explore seven workspaces safely in the offline demo.",
        ],
    ),
    (
        "One helper. One pairing.",
        "01    /    PREPARE THE CARD",
        [
            "You need a compatible kaiHEN setup. Start USB file transfer in hbmenu on the bottom port, or mount the powered-off microSD in a reader.",
            "Choose Switch 2 setup → Check USB card or Choose mounted card. Review the detected card before selecting Prepare & pair.",
            "Orbit copies one Switch 2 helper and a private pairing. Never share the prepared folder. Already paired? Skip this step.",
        ],
    ),
    (
        "Start Orbit in hbmenu",
        "02    /    SWITCH 2",
        [
            "Exit file transfer or safely eject the card. Open Orbit. Press A to review, then release and press A to confirm.",
            "Save your game before your next normal kaiHEN startup. The helper never restarts the console.",
            "After startup, leave MTP and the helper closed for streaming. Y opens storage and themes when you need them.",
        ],
    ),
    (
        "Choose your picture",
        "03    /    LIVE CONTROL",
        [
            "Press 7. For USB-C, plug the bottom port into your computer and select USB-C.",
            "On a trusted LAN, select Wi-Fi → Find Switch → Connect. If discovery is unavailable, type the console’s private IPv4 address.",
            "Check a moving picture and sound. Stream adjusts quality, buffering and Auto switching. Touch enables local input.",
        ],
    ),
    (
        "Play and capture",
        "04    /    READY",
        [
            "Connect a controller to your computer. Enable forwarding in Stream, then use Touch or Control. Esc releases it.",
            "Record saves a movie. Replay saves recent action once enabled. Review clips in Library.",
            "Open Files over Wi-Fi or USB-C. Choose Queue to copy folders or verify a batch. Homebrew uses the same connection.",
        ],
    ),
];

#[derive(Default)]
pub(crate) struct Tour {
    pub(crate) first: bool,
    pub(super) step: usize,
    demo: bool,
    wireless: bool,
    found: bool,
    streaming: bool,
    preset: usize,
    buffer: u32,
    controller: bool,
    pub(super) tab: usize,
    angle: f32,
    apart: bool,
    time: f32,
    seq: u64,
    texture: Option<TextureHandle>,
    recording: Option<f32>,
    paused: bool,
    clips: Vec<(String, f32, f32)>,
    play: Option<usize>,
    update: f32,
    transfer: f32,
    cancelled: bool,
    uploaded: bool,
    owner: Option<usize>,
    granted: [bool; 2],
    log: Vec<String>,
    msg: String,
}
impl Tour {
    pub(crate) fn new(first: bool, demo: bool) -> Self {
        Self {
            first,
            demo,
            angle: -0.32,
            buffer: 100,
            preset: 1,
            clips: vec![("Sunset Ridge · Replay".into(), 12., 0.)],
            ..Default::default()
        }
    }
    fn advance(&mut self, dt: f32) {
        self.time += dt;
        if let Some(t) = &mut self.recording
            && !self.paused
        {
            *t += dt;
        }
        if self.update > 0. {
            self.update = (self.update + dt / 4.).min(1.);
        }
        if self.transfer > 0. && !self.cancelled {
            self.transfer = (self.transfer + dt / 7.).min(1.);
        }
    }
    fn capture(&mut self, kind: &str, seconds: f32) {
        self.clips.insert(
            0,
            (
                format!("{} · {:02}", kind, self.clips.len() + 1),
                seconds,
                self.time - seconds,
            ),
        );
        self.clips.truncate(24);
        self.play = Some(0);
        self.msg = "Saved in the demo Library".into();
    }
    fn claim(&mut self, id: usize) {
        let event = if !self.granted[id] {
            "Access required"
        } else if self.owner == Some(id) {
            self.owner = None;
            "Released control"
        } else if self.owner.is_some() {
            "Request blocked · busy"
        } else {
            self.owner = Some(id);
            "Acquired control"
        };
        self.log.insert(
            0,
            format!("{:02}s   Agent {}   ·   {event}", self.time as u32, id + 1),
        );
        self.log.truncate(6);
    }
    fn stop(&mut self) {
        self.owner = None;
        self.granted = [false; 2];
        self.log
            .insert(0, "Stopped · All demo grants cleared".into());
        self.log.truncate(6);
    }
    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        studio: &mut Studio,
        state: &mut State,
    ) -> Option<Option<Panel>> {
        let win = ui.max_rect();
        let (head, body, dock) = grid(win);
        state.backdrop(ui, win, 0, true, false);
        let p = head.left_center() + vec2(72., 0.);
        icon(ui.painter(), p, "orbit", 26., GOLD);
        left(ui, p + vec2(25., 0.), "Orbit", 22., INK, true);
        left(
            ui,
            p + vec2(104., 1.),
            if self.demo {
                "DEMO    /    Simulated data"
            } else {
                "ECLIPSE    /    Getting started"
            },
            13.,
            GOLD,
            true,
        );
        let escape = ui.input(|i| i.key_pressed(Key::Escape));
        let top = bx(head.right() - 138., head.center().y - 18., 138., 36.);
        if self.demo {
            if button(ui, top, "exit demo", "x", "Exit demo", Paint::Soft, true) || escape {
                studio.clear_eclipse_live();
                if self.first {
                    *self = Self::new(true, false);
                    return None;
                }
                return Some(None);
            }
            self.advance(ui.input(|i| i.stable_dt.min(0.2)));
            ui.ctx().request_repaint_after(Duration::from_millis(55));
            let slot = (dock.width() / 7.).min(154.);
            for (i, (_, sym, title)) in TABS.iter().enumerate() {
                let rect = bx(
                    dock.center().x + (i as f32 - 3.5) * slot + 2.,
                    dock.center().y - 22.,
                    slot - 4.,
                    44.,
                );
                if button(
                    ui,
                    rect,
                    title,
                    sym,
                    title,
                    if i == self.tab {
                        Paint::Gold
                    } else {
                        Paint::Soft
                    },
                    true,
                ) || ui.input(|v| {
                    v.key_pressed(
                        [
                            Key::Num1,
                            Key::Num2,
                            Key::Num3,
                            Key::Num4,
                            Key::Num5,
                            Key::Num6,
                            Key::Num7,
                        ][i],
                    )
                }) {
                    self.tab = i;
                    self.msg.clear();
                }
            }
        } else {
            if button(ui, top, "skip setup", "", "Skip setup", Paint::Soft, true) || escape {
                return Some(None);
            }
            for i in 0..STEPS.len() {
                ui.painter().rect_filled(
                    bx(
                        dock.center().x - 96. + i as f32 * 40.,
                        dock.center().y,
                        32.,
                        4.,
                    ),
                    2,
                    if i <= self.step { GOLD } else { BORDER },
                );
            }
        }
        let w = (body.width() * 0.39).clamp(340., 454.);
        let card = bx(body.right() - w, body.top(), w, body.height());
        let stage = body.with_max_x(card.left() - 22.);
        let tab = if self.demo { self.tab } else { 0 };
        let label = if self.demo { TABS[tab].2 } else { "Switch 2" };
        left(ui, stage.min + vec2(3., 25.), label, 30., INK, true);
        let scene = stage.shrink2(vec2(0., 57.));
        let preview = if self.demo && tab == 2 {
            self.clips.get(self.play.unwrap_or(0))
        } else {
            None
        };
        let time = match preview {
            Some((_, t, start)) if *t > 0. => start + self.time % t,
            Some((_, _, start)) => *start,
            None => self.time,
        };
        let frame = landscape(time);
        self.seq += 1;
        if matches!(tab, 1 | 2 | 6) {
            let tex = self.texture.get_or_insert_with(|| {
                ui.ctx()
                    .load_texture("Sunset Ridge", frame.clone(), TextureOptions::LINEAR)
            });
            tex.set(frame, TextureOptions::LINEAR);
            let width = scene.width().min(scene.height() * 16. / 9.);
            ui.painter().image(
                tex.id(),
                Rect::from_center_size(scene.center(), vec2(width, width * 9. / 16.)),
                uv(),
                Color32::WHITE,
            );
        } else {
            let drag = ui
                .interact(scene, ui.id().with("rotate demo"), Sense::drag())
                .on_hover_cursor(CursorIcon::Grab);
            if drag.dragged() {
                self.angle += drag.drag_delta().x * 0.009;
            }
            let view = View {
                model: Generation::Two,
                yaw: self.angle,
                tilt: 0.08,
                zoom: 1.07,
                gap: if self.apart { 26. } else { 0. },
                colors: DEFAULT_COLORS[1],
                buttons: None,
                lighting: 3,
                display: true,
                lid: false,
                expanded: true,
                inset: 0.,
                native: false,
                panes: [[0.; 4]; 6],
            };
            let id = studio.draw_eclipse(
                scene.size(),
                ui.ctx().pixels_per_point(),
                &view,
                Some((self.seq, &frame)),
            );
            ui.painter().image(id, scene, uv(), Color32::WHITE);
            if button(
                ui,
                bx(stage.left(), stage.bottom() - 42., 138., 36.),
                "detach demo",
                "gamepad-2",
                if self.apart { "Attach" } else { "Detach" },
                Paint::Soft,
                true,
            ) {
                self.apart = !self.apart;
                self.angle = 0.;
            }
        }
        if tab == 6 && !self.streaming {
            ui.painter()
                .rect_filled(scene, 12, Color32::from_black_alpha(182));
            ui.painter().text(
                scene.center(),
                Align2::CENTER_CENTER,
                "Connect the sample Switch",
                bold(18.),
                INK,
            );
        }
        let status = if tab == 6 && self.streaming {
            format!(
                "{} · {} · Simulated",
                if self.wireless { "Wi-Fi" } else { "USB-C" },
                ["Performance", "Balanced", "Quality"][self.preset]
            )
        } else if let Some(t) = self.recording {
            format!(
                "{}  ·  {:.0} s",
                if self.paused { "Paused" } else { "Recording" },
                t
            )
        } else if matches!(tab, 1 | 2 | 6) {
            "Sunset Ridge  ·  Sample video".into()
        } else {
            "Drag to rotate".into()
        };
        right(
            ui,
            stage.right_bottom() - vec2(6., 24.),
            &status,
            14.,
            INK,
            true,
        );
        glass(ui, card, 23);
        let inner = card.shrink2(vec2(23., 22.));
        let mut panel = ui.new_child(
            UiBuilder::new()
                .id_salt(("guide", self.demo, self.step, tab))
                .max_rect(inner)
                .layout(Layout::top_down(Align::Min)),
        );
        let mut exit = None;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(&mut panel, |u| {
                u.spacing_mut().item_spacing.y = 11.;
                if !self.demo {
                    let (heading, sub, steps) = STEPS[self.step];
                    u.label(RichText::new(sub).color(GOLD).strong());
                    u.label(RichText::new(heading).size(26.).strong());
                    u.add_space(5.);
                    for (idx, line) in steps.iter().enumerate() {
                        if self.step != 0 {
                            u.label(
                                RichText::new(format!("{}   {}", idx + 1, line))
                                    .size(15.)
                                    .color(INK),
                            );
                        } else {
                            u.label(RichText::new(*line).size(16.).color(INK));
                        }
                    }
                    u.add_space(9.);
                    if self.step == 0 {
                        if action(u, "Set up Switch 2", true) {
                            state.pairing.open=true;
                            exit=Some(Some(Panel::Live));
                        }
                        if action(u,"Read the setup guide",false){
                            self.step=1;
                        }
                        if action(u, "Already paired • Live Control", false) {
                            exit = Some(Some(Panel::Live));
                        }
                        if action(u, "Try demo", false) {
                            self.demo = true;
                        }
                    } else {
                        if self.step < STEPS.len() - 1 && action(u, "Next", true) {
                            self.step += 1;
                        } else if self.step == STEPS.len() - 1 && action(u, "Finish setup", true) {
                            exit = Some(None);
                        }
                        if action(
                            u,
                            if self.step < 3 {
                                "Switch 2 setup"
                            } else {
                                "Open Live Control"
                            },
                            false,
                        ) {
                            state.pairing.open = self.step < 3;
                            exit = Some(Some(Panel::Live));
                        }
                        if u.button("←  Back").clicked() {
                            self.step -= 1;
                        }
                    }
                } else {
                    self.actions(u, tab);
                    if !self.msg.is_empty() {
                        u.colored_label(JADE, &self.msg);
                    }
                    u.separator();
                    u.label(
                        RichText::new("Practice only. Nothing is sent or saved to disk.")
                            .color(DIM)
                            .small(),
                    );
                    if u.button("Reset demo").clicked() {
                        *self = Self::new(self.first, true);
                        studio.clear_eclipse_live();
                    }
                    if u.button("Set up a real console").clicked() {
                        *self = Self::new(self.first, false);
                        self.step = 1;
                        studio.clear_eclipse_live();
                    }
                }
            });
        exit
    }
    fn actions(&mut self, u: &mut Ui, tab: usize) {
        u.colored_label(GOLD, "DEMO  /  SWITCH 2");
        match tab {
            0 | 1 => {
                u.heading(if tab == 0 {
                    "Quick capture"
                } else {
                    "Capture Studio"
                });
                u.label("Practice capturing a moment. Open Library to review your demo clips and stills.");
                if self.recording.is_some() {
                    if action(u, if self.paused { "Resume" } else { "Pause" }, false) {
                        self.paused = !self.paused;
                    }
                    if action(u, "Stop and save clip", true) {
                        let t = self.recording.take().unwrap_or_default();
                        self.capture("Recording", t.max(0.1));
                        self.paused = false;
                    }
                } else if action(u, "Start recording", true) {
                    self.recording = Some(0.);
                    self.msg.clear();
                }
                if action(u, "Save replay", false) {
                    self.capture("Replay", 12.);
                }
                if action(u, "Take screenshot", false) {
                    self.capture("Still", 0.);
                }
                if action(
                    u,
                    if tab == 0 {
                        "Open Capture Studio"
                    } else {
                        "View Library"
                    },
                    false,
                ) {
                    self.tab += 1;
                }
            }
            2 => {
                u.heading("Recent captures");
                for (i, (title, seconds, _)) in self.clips.iter().enumerate() {
                    let duration = if *seconds == 0. {
                        "Image".into()
                    } else {
                        format!("{seconds:.1} s")
                    };
                    if u.selectable_label(
                        self.play.unwrap_or(0) == i,
                        format!("{title}   ·   {duration}"),
                    )
                    .clicked()
                    {
                        self.play = Some(i);
                    }
                }
                if action(u, "Back to Studio", false) {
                    self.tab = 1;
                }
            }
            3 => {
                u.heading("Homebrew updates");
                u.label("Trail Map   ·   Sample app");
                u.label(if self.update >= 1. {
                    "Version 1.1 installed"
                } else {
                    "Version 1.0 → 1.1"
                });
                if self.update == 0. {
                    if action(u, "Update", true) {
                        self.update = 0.001;
                    }
                } else {
                    u.add(ProgressBar::new(self.update).show_percentage());
                    u.label(match self.update {
                        v if v < 0.28 => "Backing up version 1.0…",
                        v if v < 0.75 => "Installing update…",
                        v if v < 1. => "Verifying…",
                        _ => "Verified. Backup available.",
                    });
                    if self.update >= 1. && action(u, "Restore version 1.0", false) {
                        self.update = 0.;
                    }
                }
            }
            4 => {
                u.heading("File transfer");
                u.label("Summit.mp4   ·   84 MB");
                u.label(if self.uploaded {
                    "Local files → microSD"
                } else {
                    "microSD → Local files"
                });
                if self.transfer > 0. {
                    u.add(ProgressBar::new(self.transfer).show_percentage());
                    u.label(format!("{:.1} of 84 MB", self.transfer * 84.));
                }
                if self.transfer == 0. || self.transfer >= 1. {
                    if self.transfer >= 1. {
                        u.colored_label(JADE, "Transfer complete");
                    }
                    for (i, t) in ["Download", "Upload to microSD"].iter().enumerate() {
                        if action(u, t, i == 0) {
                            self.uploaded = i == 1;
                            self.transfer = 0.001;
                            self.cancelled = false;
                        }
                    }
                } else {
                    if action(u, if self.cancelled { "Resume" } else { "Pause" }, true) {
                        self.cancelled = !self.cancelled;
                    }
                    if action(u, "Cancel transfer", false) {
                        self.transfer = 0.;
                    }
                }
            }
            6 => {
                u.heading("Live Control");
                u.label("Practice a connection. No network or controller access.");
                u.horizontal(|u| {
                    if u.selectable_value(&mut self.wireless, false, "USB-C")
                        .changed()
                        || u.selectable_value(&mut self.wireless, true, "Wi-Fi")
                            .changed()
                    {
                        self.streaming = false;
                        self.found = false;
                        self.msg.clear();
                    }
                });
                if self.wireless && !self.found && action(u, "Find Switch", true) {
                    self.found = true;
                    self.msg = "Sample Switch 2 found".into();
                }
                if (!self.wireless || self.found)
                    && action(
                        u,
                        if self.streaming {
                            "Disconnect"
                        } else {
                            "Connect"
                        },
                        true,
                    )
                {
                    self.streaming = !self.streaming;
                    self.msg = if self.streaming {
                        "Sample video connected"
                    } else {
                        "Preview stopped"
                    }
                    .into();
                }
                if self.streaming {
                    u.horizontal_wrapped(|u| {
                        for (i, label) in ["Performance", "Balanced", "Quality"].iter().enumerate()
                        {
                            u.selectable_value(&mut self.preset, i, *label);
                        }
                    });
                    u.add(
                        Slider::new(&mut self.buffer, 40..=220)
                            .suffix(" ms")
                            .text("Audio buffer"),
                    );
                    u.checkbox(&mut self.controller, "Controller forwarding");
                    if action(u, "Save sample replay", false) {
                        self.capture("Replay", 12.);
                    }
                }
            }
            _ => {
                u.heading("Controller access");
                u.label("Allow two sample agents, then try to take control with both.");
                for i in 0..2 {
                    u.horizontal(|u| {
                        if u.checkbox(&mut self.granted[i], format!("Agent {}", i + 1))
                            .changed()
                            && !self.granted[i]
                            && self.owner == Some(i)
                        {
                            self.owner = None;
                        }
                        if u.add_enabled(
                            self.granted[i],
                            Button::new(if self.owner == Some(i) {
                                "Release control"
                            } else {
                                "Request control"
                            }),
                        )
                        .clicked()
                        {
                            self.claim(i);
                        }
                    });
                }
                if u.add_sized(
                    [u.available_width(), 35.],
                    Button::new("Stop demo agents").fill(Color32::from_rgb(147, 43, 58)),
                )
                .clicked()
                {
                    self.stop();
                }
                for row in self.log.iter().take(3) {
                    u.small(row);
                }
            }
        }
    }
}
fn action(u: &mut Ui, label: &str, primary: bool) -> bool {
    let text = RichText::new(label)
        .strong()
        .color(if primary { NIGHT } else { INK });
    u.add_sized(
        [u.available_width(), 40.],
        Button::new(text).corner_radius(13).fill(if primary {
            HONEY
        } else {
            Color32::from_white_alpha(22)
        }),
    )
    .clicked()
}
// A small generated sunset keeps the demo independent of files and codecs.
fn landscape(time: f32) -> ColorImage {
    let mut im = ColorImage::filled([384, 216], Color32::BLACK);
    for x in 0..384 {
        let u = x as f32;
        let peaks = |scale: f32| {
            (u * 0.024 + time * scale).sin() * 18. + (u * 0.059 + time * scale * 2.).sin() * 7.
        };
        let far = 108. + peaks(0.16);
        let near = 128. + peaks(0.41);
        let sparkle = (time * 4. + u * 0.273).sin() * 6.;
        for y in 0..216 {
            let v = y as f32;
            let t = (v / 124.).min(1.);
            let c = if y > 149 {
                let w = (u - 249. + sparkle + (v * 1.8 + time * 3.).sin() * 12.).abs();
                if w < 38. - (v - 149.) * 0.36 && (v + sparkle * 0.2).rem_euclid(5.) < 2. {
                    [255, 162, 99]
                } else {
                    [55, (135. - (v - 150.) * 1.36) as u8, 166 - (y - 150) as u8]
                }
            } else if v > near {
                [27, 31, 77]
            } else if v > far {
                [103, 66, 146]
            } else if (u - 249.).hypot(v - 89.) < 38. {
                [255, 233, 159]
            } else {
                [
                    (43. + 211. * t) as u8,
                    (51. + 86. * t * t) as u8,
                    (143. + 54. * (t * 4.).sin()) as u8,
                ]
            };
            im.pixels[y * 384 + x] = Color32::from_rgb(c[0], c[1], c[2]);
        }
    }
    im
}
#[test]
fn demo_ownership_and_operations_are_ephemeral() {
    let mut t = Tour::new(true, true);
    t.granted = [true, true];
    t.claim(0);
    t.claim(1);
    assert_eq!(t.owner, Some(0));
    t.stop();
    assert_eq!(t.owner, None);
    assert_eq!(t.granted, [false, false]);
    t.transfer = 0.1;
    t.update = 0.01;
    t.cancelled = true;
    t.advance(5.);
    assert_eq!(t.transfer, 0.1);
    assert_eq!(t.update, 1.);
    t.cancelled = false;
    t.advance(8.);
    assert_eq!(t.transfer, 1.);
    t.capture("Still", 0.);
    assert_eq!(t.clips.len(), 2);
    assert_eq!(Tour::new(true, true).clips.len(), 1);
}
