use super::*;
use crate::library::units;
use rfd::FileDialog;
use std::sync::atomic::Ordering;
pub const PROJECTS: [(&str, &str, &str); 6] = [
    (
        "Sphaira",
        "Homebrew menu and file manager",
        "NaGaa95/sphaira",
    ),
    ("JKSV", "Save manager for Switch", "J-D-K/JKSV"),
    (
        "Homebrew Menu",
        "Switch application launcher",
        "switchbrew/nx-hbmenu",
    ),
    ("ftpd", "Local network file server", "mtheall/ftpd"),
    (
        "Ounce Devkit",
        "Switch 2 homebrew development tools",
        "ouncebrew/ounce-devkit",
    ),
    (
        "libnx",
        "Switch homebrew development library",
        "switchbrew/libnx",
    ),
];

pub(super) fn primary(ui: &mut Ui, label: &str) -> bool {
    ui.add(
        Button::new(RichText::new(label).color(BG).font(bold(14.)))
            .fill(INK)
            .corner_radius(8),
    )
    .clicked()
}
pub(super) fn brief(s: &str, limit: usize) -> String {
    if s.chars().count() <= limit {
        s.to_owned()
    } else {
        format!("{}…", s.chars().take(limit - 1).collect::<String>())
    }
}
fn companion(model: Generation) -> Option<PathBuf> {
    let name = format!("OrbitLink-Switch{}.nro", model.index() + 1);
    let exe = std::env::current_exe().ok()?;
    let base = exe.parent()?.parent()?;
    [
        base.join("Resources/Orbit Link").join(&name),
        base.join("companions").join(&name),
        exe.parent()?.join("Orbit Link").join(&name),
        base.join("share/orbit-switch/Orbit Link").join(name),
    ]
    .into_iter()
    .find(|p| p.is_file())
}
fn version(repo: &str) -> anyhow::Result<String> {
    #[derive(serde::Deserialize)]
    struct Release {
        tag_name: String,
    }
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(9)))
            .build(),
    );
    let mut response = agent
        .get(format!(
            "https://api.github.com/repos/{repo}/releases/latest"
        ))
        .header("User-Agent", "Orbit-Switch")
        .call()?;
    let v: Release = response
        .body_mut()
        .with_config()
        .limit(2_000_000)
        .read_json()?;
    Ok(brief(&v.tag_name, 18))
}

impl App {
    pub(super) fn overlay(&mut self, ctx: &Context, panel: Panel) {
        let mut dismiss = false;
        let frame = egui::Frame::new()
            .fill(Color32::from_rgb(32, 35, 43))
            .stroke(Stroke::new(1.0_f32, Color32::from_white_alpha(59)))
            .corner_radius(27)
            .shadow(Shadow {
                offset: [0, 14],
                blur: 38,
                spread: 2,
                color: Color32::from_black_alpha(112),
            })
            .inner_margin(24);
        let modal = Modal::new(Id::new(("panel", panel.name())))
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(106))
            .show(ctx, |ui| {
                let w: f32 = match panel {
                    Panel::Apps => 960.,
                    Panel::Welcome | Panel::Link => 570.,
                    _ if panel.uses_files() => 680.,
                    _ => 511.,
                };
                ui.set_width(w.min(ctx.content_rect().width() - 86.));
                ui.horizontal(|ui| {
                    if panel == Panel::Apps {
                        self.store_nav(ui);
                    } else {
                        ui.heading(panel.name());
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if image_button(ui, "x", "Close") {
                            dismiss = true;
                        }
                    });
                });
                ui.separator();
                ScrollArea::vertical()
                    .id_salt((
                        "sheet",
                        panel.name(),
                        if panel == Panel::Apps {
                            self.store.scroll_key()
                        } else {
                            String::new()
                        },
                    ))
                    .max_height(ctx.content_rect().height() - 175.)
                    .min_scrolled_height(if panel.uses_files() {
                        (ctx.content_rect().height() - 180.).min(555.)
                    } else if matches!(panel, Panel::Welcome | Panel::Link) {
                        (ctx.content_rect().height() - 175.).min(530.)
                    } else {
                        355.
                    })
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        if panel.uses_files() {
                            ui.set_min_height((ctx.content_rect().height() - 190.).min(540.));
                        }
                        match panel {
                            Panel::Apps
                                if !self.store.manage
                                    && self.browser.waiting.is_none()
                                    && self.browser.verification.is_none() =>
                            {
                                self.store_page(ui)
                            }
                            Panel::Welcome => self.welcome(ui),
                            Panel::Privacy => self.privacy(ui),
                            Panel::Support => self.help(ui),
                            Panel::About => self.about(ui),
                            Panel::Model => self.models(ui),
                            Panel::Colors => self.joy_colors(ui),
                            Panel::Link => self.connect_help(ui),
                            Panel::Studio => self.options(ui),
                            Panel::Scene => self.scene(ui),
                            _ => self.files(ui, panel),
                        }
                        if !self.notice.is_empty() {
                            note(ui, self.notice.clone());
                        }
                    });
            });
        if (dismiss || modal.should_close()) && self.panel == Some(panel) {
            if panel == Panel::Privacy {
                self.finish_privacy();
                return;
            }
            self.panel = None;
            self.browser.waiting = None;
            self.sample = None;
            if self.shot.is_none()
                && let Err(e) = self.prefs.save()
            {
                eprintln!("Preferences: {e}");
            }
        }
    }
    fn about(&mut self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.image((self.logo.id(), Vec2::splat(76.)));
            ui.label(RichText::new("Orbit").font(bold(30.)));
            note(
                ui,
                format!(
                    "Version {}   ·   {}",
                    env!("CARGO_PKG_VERSION"),
                    if cfg!(target_os = "macos") {
                        "macOS"
                    } else {
                        "Linux"
                    }
                ),
            );
            ui.label("3D gallery and homebrew tools for Switch and Switch 2");
            ui.add_space(5.);
            #[cfg(target_os = "macos")]
            if let Some(updater) = self.updater.as_ref() {
                updater.controls(ui, self.browser.busy || self.browser.mounting);
            } else {
                note(ui, "Sparkle is available in the packaged Mac app.");
            }
            #[cfg(target_os = "linux")]
            note(ui, "Download Linux updates manually from GitHub.");
            ui.hyperlink_to(
                "Releases and downloads",
                concat!(env!("CARGO_PKG_REPOSITORY"), "/releases"),
            );
            if ui.button("Help & feedback").clicked() {
                self.open(Panel::Support);
            }
            if ui.button("Usage privacy").clicked() {
                self.open(Panel::Privacy);
            }
            note(ui, "Independent project. Unaffiliated with Nintendo.");
        });
    }
    fn models(&mut self, ui: &mut Ui) {
        for model in [Generation::Two, Generation::Switch] {
            let selected = model == self.prefs.model;
            let desc = if model == Generation::Two {
                "7.9-inch LCD   ·   Joy-Con 2"
            } else {
                "6.2-inch LCD   ·   Joy-Con"
            };
            let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 70.));
            if command(
                ui,
                rect,
                if selected {
                    "circle-check"
                } else {
                    "gamepad-2"
                },
                model.title(),
                desc,
            ) {
                self.prefs.model = model;
                self.angle = -0.31;
                self.tilt = 0.;
                self.zoom = 1.;
                self.apart = false;
                self.panel = None;
            }
        }
        ui.add_space(3.);
        ui.label(RichText::new("Console name").font(bold(15.)));
        let index = self.prefs.model.index();
        ui.add(
            TextEdit::singleline(&mut self.prefs.names[index])
                .char_limit(16)
                .desired_width(340.)
                .hint_text(self.prefs.model.title()),
        );
        note(
            ui,
            "Use the console menu to preview either generation. A new USB connection selects the detected model.",
        );
    }
    fn import_photo(&mut self, sample: bool) {
        let Some(path) = FileDialog::new()
            .add_filter("Image", &["png", "jpg", "jpeg"])
            .pick_file()
        else {
            return;
        };
        self.browser.loading = true;
        self.background(move || {
            let img = colors::load(&path);
            if sample {
                Message::Sample(
                    img.and_then(|im| colors::rings(&im))
                        .map_err(|e| e.to_string()),
                )
            } else {
                Message::Wallpaper(
                    img.map(|im| colors::wallpaper(&im))
                        .map_err(|e| e.to_string()),
                )
            }
        });
    }
    fn joy_colors(&mut self, ui: &mut Ui) {
        let live = self.active_live();
        if let Some(pct) = live.and_then(|r| r.battery) {
            ui.label(format!("Console battery  ·  {pct}%"));
        }
        let detected = live.and_then(|v| v.colors);
        let two = self.prefs.model == Generation::Two;
        if let Some(pair) = detected {
            ui.label(
                RichText::new("Attached pair  ·  Orbit Link")
                    .color(OK)
                    .font(bold(15.)),
            );
            ui.label(format!(
                "Shells     L  {}    R  {}",
                hex(pair[0]),
                hex(pair[1])
            ));
            if let Some(k) = live.and_then(|v| v.keys) {
                ui.label(format!("Buttons  L  {}    R  {}", hex(k[0]), hex(k[1])));
            }
            if two {
                note(
                    ui,
                    "Switch 2 reports shell and button colors. The stick rings use the preview colors below.",
                );
            } else {
                note(
                    ui,
                    "Live shell colors take priority until the controllers disconnect.",
                );
            }
        } else if live.is_some() {
            note(
                ui,
                "Orbit Link is connected. Attach both controllers for a live reading.",
            );
        } else {
            note(
                ui,
                "Preview colors only. Run Orbit Link on the console to read the attached pair.",
            );
        }
        ui.separator();
        ui.label(
            RichText::new(if two {
                "Stick ring preview"
            } else {
                "Shell preview"
            })
            .font(bold(16.)),
        );
        let idx = self.prefs.model.index();
        let colors = &mut self.prefs.colors[idx];
        for (i, label) in ["Left", "Right"].into_iter().enumerate() {
            ui.horizontal(|ui| {
                ui.add_sized([63., 32.], Label::new(label));
                ui.spacing_mut().interact_size = vec2(50., 27.);
                ui.color_edit_button_srgb(&mut colors[i]);
                ui.monospace(hex(colors[i]));
                ui.add_space(7.);
                for c in [
                    [72, 211, 244],
                    [255, 98, 63],
                    [163, 148, 246],
                    [173, 222, 131],
                    [241, 119, 171],
                    [78, 81, 88],
                    [236, 237, 237],
                ] {
                    let (r, button) = ui.allocate_exact_size(vec2(22., 26.), Sense::click());
                    let name = format!("{label} {}", hex(c));
                    button.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &name));
                    ui.painter().circle_filled(r.center(), 9., rgb(c));
                    if button.hovered() || button.has_focus() {
                        ui.painter()
                            .circle_stroke(r.center(), 10., Stroke::new(1.0_f32, INK));
                    }
                    if button
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(name)
                        .clicked()
                    {
                        colors[i] = c;
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            if ui.button("Swap sides").clicked() {
                colors.swap(0, 1);
            }
            if ui.button("Default colors").clicked() {
                *colors = DEFAULT_COLORS[idx];
            }
        });
        ui.separator();
        note(
            ui,
            "For a photo match, use a front view with the screen off and both controllers near the edges. Processing stays on this computer.",
        );
        if let Some(sample) = self.sample {
            ui.horizontal(|ui| {
                for (i, c) in sample.into_iter().enumerate() {
                    ui.colored_label(
                        rgb(c),
                        format!("●  {}  {}", if i == 0 { "L" } else { "R" }, hex(c)),
                    );
                }
                if primary(ui, "Use these colors") {
                    self.prefs.colors[idx] = sample;
                    self.sample = None;
                }
                if ui.button("Discard").clicked() {
                    self.sample = None;
                }
            });
        } else if self.browser.loading {
            ui.spinner();
        } else if ui.button("Match from photo…").clicked() {
            self.import_photo(true);
        }
    }
    fn options(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 3. * ui.spacing().item_spacing.x) / 4.;
            for (id, name, start, end) in [
                (3, "Graphite", [100, 113, 130], [29, 31, 39]),
                (0, "Twilight", [130, 125, 244], [139, 53, 103]),
                (1, "Lagoon", [40, 223, 204], [25, 73, 178]),
                (2, "Silver", [225, 231, 244], [112, 125, 146]),
            ] {
                let (_, rect) = ui.allocate_space(vec2(width, 86.));
                let response = hit(ui, rect, name);
                if response.clicked() {
                    self.prefs.lighting = id;
                }
                let selected = self.prefs.lighting == id;
                let p = ui.painter();
                p.rect(
                    rect,
                    18,
                    Color32::from_white_alpha(if selected {
                        24
                    } else if response.hovered() {
                        16
                    } else {
                        7
                    }),
                    Stroke::new(
                        1.4_f32,
                        if selected {
                            SKY
                        } else {
                            Color32::from_white_alpha(18)
                        },
                    ),
                    StrokeKind::Inside,
                );
                let center = rect.center() - vec2(0., 10.);
                for j in 0..22 {
                    let t = j as f32 / 22.;
                    p.circle_filled(
                        center - vec2(6., 9.) * t,
                        19. - j as f32 * 0.83,
                        rgb(end).lerp_to_gamma(rgb(start), t),
                    );
                }
                p.circle_stroke(
                    center,
                    19.,
                    Stroke::new(1.0_f32, Color32::from_white_alpha(74)),
                );
                txt(
                    p,
                    rect.center() + vec2(0., 24.),
                    Align2::CENTER_CENTER,
                    name,
                    13.,
                    if selected { INK } else { MUTED },
                    true,
                );
            }
        });
        ui.add_space(4.);
        switch_row(ui, "Show screen artwork", &mut self.prefs.display);
        if self.prefs.model == Generation::Two {
            switch_row(ui, "Raise game-card cover", &mut self.prefs.lid);
        }
        ui.horizontal(|ui| {
            if self.browser.loading {
                ui.spinner();
            } else if ui.button("Choose wallpaper…").clicked() {
                self.import_photo(false);
            }
            if ui.button("Reset wallpaper").clicked() {
                self.studio.wallpaper(None);
                self.notice.clear();
            }
        });
        ui.separator();
        note(
            ui,
            "Drag to rotate or tilt. Scroll to zoom. Double-click for a front view.",
        );
        note(
            ui,
            "Use the arrow keys to adjust the angle, F for the gallery and R to reset.",
        );
    }
    fn volume_controls(&mut self, ui: &mut Ui) {
        #[cfg(target_os = "macos")]
        if let Some(Drive {
            source: Source::Local(root),
            ..
        }) = self.browser.drives.get(self.browser.active)
            && root.starts_with("/Volumes")
        {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(OK, "Mounted volume · Direct access");
                if ui.button("Open in Finder").clicked()
                    && let Err(e) = std::process::Command::new("/usr/bin/open")
                        .arg(root)
                        .spawn()
                {
                    self.notice = e.to_string();
                }
            });
            return;
        }
        if self.browser.mounting {
            ui.horizontal(|ui| {
                ui.spinner();
                note(ui, format!("Mounting microSD in {}…", mount::MANAGER));
            });
            return;
        }
        if let Some(mount) = self.browser.mount.as_mut() {
            let mut eject = false;
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(OK, "microSD  ·  USB")
                    .on_hover_text(mount::EXPLANATION);
                if ui.button(format!("Open in {}", mount::MANAGER)).clicked() {
                    self.browser.mount_error = mount
                        .show()
                        .err()
                        .map(|e| e.to_string())
                        .unwrap_or_default();
                }
                if ui.button("Eject").clicked() {
                    match mount.unmount() {
                        Ok(()) => eject = true,
                        Err(e) => self.browser.mount_error = e.to_string(),
                    }
                }
            });
            if eject {
                self.browser.ejected = true;
                self.browser.mount = None;
                self.browser.mount_error.clear();
            }
        } else if let Some(sd) = self
            .browser
            .drives
            .iter()
            .find(|d| d.is_sd() && matches!(d.source, Source::Usb { .. }))
            .cloned()
            && ui
                .button(format!("Mount microSD in {}", mount::MANAGER))
                .clicked()
        {
            self.mount_card(sd, None);
        }
        #[cfg(target_os = "macos")]
        if self.browser.mount.is_none()
            && (!self.browser.mount_error.is_empty() || self.panel == Some(Panel::Link))
        {
            self.finder_setup(ui);
        }
        if !self.browser.mount_error.is_empty() {
            note(ui, self.browser.mount_error.clone());
        }
    }
    fn welcome(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.image((self.logo.id(), Vec2::splat(60.)));
            ui.vertical(|ui| {
                ui.label(RichText::new("Welcome to Orbit").font(bold(21.)));
                note(
                    ui,
                    "Orbit Link is optional. Start with what you want to do.",
                );
            });
        });
        #[cfg(target_os = "macos")]
        self.finder_setup(ui);
        ui.add_space(6.);
        for (heading, body, button, target) in [
            (
                "Explore the gallery",
                "Choose a console in the sidebar and drag to rotate. No hardware needed.",
                "Open gallery",
                None,
            ),
            (
                "Browse your microSD",
                "Use MTP and a USB data cable, or use a card reader. Leave Orbit Link closed.",
                "File transfer",
                Some(Panel::Transfer),
            ),
            (
                "Live battery and Joy-Con colors",
                "Install Orbit Link, attach both Joy-Con and launch it in handheld mode. USB works offline.",
                "Set up Orbit Link",
                Some(Panel::Link),
            ),
        ] {
            ui.separator();
            let start = ui
                .horizontal(|ui| {
                    let width = (ui.available_width() - 148.).max(140.);
                    ui.allocate_ui_with_layout(
                        vec2(width, 0.),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(width);
                            ui.label(RichText::new(heading).font(bold(16.)));
                            note(ui, body);
                        },
                    );
                    ui.add_sized([133., 36.], Button::new(button).corner_radius(18))
                        .clicked()
                })
                .inner;
            if start {
                if let Some(panel) = target {
                    self.open(panel);
                } else {
                    self.panel = None;
                }
            }
        }
        ui.add_space(5.);
        note(
            ui,
            "Reopen this guide from Help & feedback → Getting started.",
        );
    }
    fn connect_help(&mut self, ui: &mut Ui) {
        #[cfg(target_os = "macos")]
        {
            ui.heading("Agent control · Dockless USB-C");
            self.dockless.show(ui);
            ui.separator();
            if self.dockless.connected() { return; }
        }
        ui.label(RichText::new("USB file transfer").font(bold(16.)));
        note(
            ui,
            "Use a data cable and start MTP in the homebrew menu. For the stock album, choose System Settings → Data Management → Manage Screenshots and Videos → Copy to a Computer via USB.",
        );
        if !self.browser.busy
            && let Some(source) = self.browser.failed_probe.clone()
        {
            ui.label(&self.browser.status);
            if ui.button("Retry USB connection").clicked() {
                self.connect(source);
            }
        }
        if self.browser.sources.is_empty() {
            note(
                ui,
                "No storage detected. A mounted card or a folder on this computer also works.",
            );
        } else {
            for source in &self.browser.sources {
                ui.colored_label(OK, source.label());
            }
        }
        self.volume_controls(ui);
        if self.browser.mount.is_some() {
            note(ui, mount::EXPLANATION);
        }
        if ui.button("Open File Transfer").clicked() {
            self.open(Panel::Transfer);
        }
        ui.separator();
        ui.label(RichText::new("Orbit Link  ·  Optional").font(bold(16.)));
        if let Some(reading) = self.active_live() {
            ui.colored_label(
                OK,
                reading.battery.map_or_else(
                    || "Orbit Link connected".into(),
                    |level| format!("Orbit Link connected  ·  {level}% battery"),
                ),
            );
        }
        note(
            ui,
            "1. Select the right model. Choose Homebrew → Add Orbit Link or copy its NRO to /switch/OrbitLink/OrbitLink.nro. Back up any previous copy.",
        );
        note(
            ui,
            "2. Finish copying, eject the volume and stop MTP. Attach both Joy-Con and launch Orbit Link from the homebrew menu.",
        );
        note(
            ui,
            "3. Open Colors for live readings over USB. To browse files again, press + on the console and restart MTP.",
        );
        let m = self.prefs.model;
        if let Some(path) = companion(m) {
            ui.horizontal(|ui| {
                if ui.button("Show companion folder").clicked() {
                    #[cfg(target_os = "macos")]
                    let _ = std::process::Command::new("/usr/bin/open")
                        .arg("-R")
                        .arg(&path)
                        .spawn();
                    #[cfg(target_os = "linux")]
                    if let Some(parent) = path.parent() {
                        let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
                    }
                }
                if ui.button("Add to console…").clicked() {
                    self.open(Panel::Apps);
                }
            });
        } else {
            ui.hyperlink_to(
                "Download Orbit Link",
                concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest"),
            );
        }
        note(
            ui,
            format!(
                "Choose the companion for {}. Copy its NRO into a new folder in /switch on the card.",
                m.title()
            ),
        );
    }
    fn scene(&mut self, ui: &mut Ui) {
        note(
            ui,
            "Check public GitHub releases for community tools. Open a project to read its notes and device requirements.",
        );
        for (i, (name, info, repo)) in PROJECTS.iter().enumerate() {
            let (_, r) = ui.allocate_space(vec2(ui.available_width(), 59.));
            let row = hit(ui, r, name);
            let p = ui.painter();
            p.rect_filled(r, 9, if row.hovered() { LINE } else { CARD });
            txt(
                p,
                r.left_center() + vec2(14., -10.),
                Align2::LEFT_CENTER,
                name,
                15.,
                INK,
                true,
            );
            txt(
                p,
                r.left_center() + vec2(14., 11.),
                Align2::LEFT_CENTER,
                info,
                13.,
                MUTED,
                false,
            );
            txt(
                p,
                r.right_center() - vec2(43., 0.),
                Align2::RIGHT_CENTER,
                &self.releases[i],
                13.,
                SKY,
                false,
            );
            icon(
                p,
                r.right_center() - vec2(20., 0.),
                "arrow-up-right",
                17.,
                MUTED,
            );
            if row.clicked() {
                ui.ctx().open_url(OpenUrl::new_tab(format!(
                    "https://github.com/{repo}/releases"
                )));
            }
        }
        if self.releases.iter().any(|s| s == "Checking…") {
            ui.spinner();
        } else if primary(ui, "Check latest releases") {
            for (i, (_, _, repo)) in PROJECTS.iter().copied().enumerate() {
                self.releases[i] = "Checking…".into();
                self.background(move || {
                    Message::Release(i, version(repo).map_err(|e| e.to_string()))
                });
            }
        }
    }
    fn manager(&mut self, ui: &mut Ui) {
        use crate::library::manage::{self, Action, Change};
        let Some(list) = self.browser.listing.as_ref() else {
            return;
        };
        let Some(apps) = list.installed.as_ref() else {
            return;
        };
        let writable = list.drive.writable;
        let switch2 = match &list.drive.source {
            Source::Usb { product, .. } => product.contains("Switch 2"),
            Source::Local(_) => self.prefs.model == Generation::Two,
        };
        if !switch2 && matches!(self.browser.section, 1 | 2) {
            self.browser.section = 0
        }
        let mut files = false;
        let mut rescan = false;
        let mut check = false;
        let mut history = false;
        let mut changes = vec![];
        let mut job = None;
        let mut offline = false;
        let mut clear_cache = false;
        let mut install = None;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.browser.section, 0, "Installed");
            if switch2 {
                ui.selectable_value(&mut self.browser.section, 2, "Updates");
                ui.selectable_value(&mut self.browser.section, 1, "Discover");
            }
            if ui
                .selectable_value(&mut self.browser.section, 3, "Backups")
                .clicked()
            {
                history = true
            }
            files = ui.button("Browse files").clicked();
            rescan = ui.button("Rescan").clicked();
        });
        if self.store.cached.is_some() && ui.button("Show all releases").clicked() {
            self.store.cached = None;
        }
        let catalog = self
            .store
            .cached
            .as_ref()
            .or_else(|| self.browser.catalog.as_ref().and_then(|r| r.as_ref().ok()))
            .filter(|_| switch2)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut check_archive = None;
        let mut save_archive = None;
        let matching = |app: &homebrew::Installed| {
            let exact = catalog
                .iter()
                .find(|p| p.executable_sha256.is_some() && p.executable_sha256 == app.checksum);
            exact.or_else(|| {
                let mut candidates = catalog.iter().filter(|p| p.matches(app));
                let first = candidates.next()?;
                candidates.next().is_none().then_some(first)
            })
        };
        let automatic = |app: &homebrew::Installed| {
            matching(app).filter(|pkg| {
                !pkg.archive()
                    && (pkg.curated || pkg.destination().eq_ignore_ascii_case(&app.path))
                    && pkg.status(app) == "Update available"
                    && apps.iter().filter(|other| pkg.matches(other)).count() == 1
            })
        };
        let count = apps.iter().filter(|a| automatic(a).is_some()).count();
        ui.horizontal_wrapped(|ui|{
            if switch2{
                check=ui.add_enabled(!self.browser.fetching,Button::new("Check for updates")).on_hover_text("Fetch Brewstore metadata on this computer. Your installed list stays local.").clicked();
                if self.browser.fetching{ui.spinner();}
                if count>0 && writable && ui.button(format!("Update all ({count})…")).clicked(){
                    changes.extend(apps.iter().filter_map(|a|automatic(a).map(|p|Change{current:Some(a.clone()),action:Action::Release(p.clone())})));
                }
            }
            if writable && ui.button("Add NRO…").clicked(){install=FileDialog::new().add_filter("Homebrew",&["nro"]).pick_file();}
            if writable && let Some(path)=companion(self.prefs.model) && ui.button("Add Orbit Link…").clicked(){install=Some(path);}
        });
        if let Some(Err(err)) = &self.browser.catalog {
            note(ui, format!("Catalog unavailable. {err}"));
        }
        let compared = apps
            .iter()
            .filter(|a| {
                matching(a)
                    .is_some_and(|p| matches!(p.status(a), "Up to date" | "Update available"))
            })
            .count();
        if catalog.is_empty() {
            note(
                ui,
                format!(
                    "{} installed · Offline inventory · /switch and one level below",
                    apps.len()
                ),
            );
        } else {
            note(
                ui,
                format!(
                    "{} installed · {compared} comparable · {count} for Update all · {} catalog entries",
                    apps.len(),
                    catalog.len()
                ),
            );
        }
        ui.add(
            TextEdit::singleline(&mut self.browser.query)
                .hint_text("Search by title or path")
                .desired_width(ui.available_width()),
        );
        let query = self.browser.query.trim().to_lowercase();
        let section = self.browser.section;
        if section == 1 && !catalog.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for (i, label) in [
                    "All",
                    "Curated",
                    "Standalone NRO",
                    "ZIP",
                    "Manual",
                    "Components",
                ]
                .iter()
                .enumerate()
                {
                    ui.selectable_value(&mut self.browser.discover_filter, i as u8, *label);
                }
            });
            note(
                ui,
                format!(
                    "{} catalog entries · {} mapped packages · {} manual. Review ZIP contents before installation.",
                    catalog.len(),
                    catalog.iter().filter(|p| p.available()).count(),
                    catalog.iter().filter(|p| !p.available()).count()
                ),
            );
        }
        if switch2 {
            ui.horizontal_wrapped(|ui| {
                if self.browser.confirm_clear {
                    clear_cache = ui
                        .add_enabled(
                            !self.browser.fetching,
                            Button::new("Remove cached downloads"),
                        )
                        .clicked();
                    if clear_cache || ui.button("Cancel").clicked() {
                        self.browser.confirm_clear = false;
                    }
                } else if ui.button("Clear cache…").clicked() {
                    self.browser.confirm_clear = true;
                }
                offline = ui
                    .add_enabled(!self.browser.fetching, Button::new("Cached releases"))
                    .on_hover_text("Load the last saved catalog and downloaded packages locally.")
                    .clicked();
                if ui
                    .checkbox(&mut self.prefs.daily, "Check daily while Orbit is open")
                    .changed()
                    && let Err(e) = self.prefs.save()
                {
                    self.notice = e.to_string();
                }
            });
        }
        let filter = self.browser.discover_filter;
        let mut shown = 0;
        ScrollArea::vertical()
            .id_salt(("manager", section,filter,&query))
            .max_height((ui.ctx().content_rect().height() - 495.).clamp(170., 380.))
            .show(ui, |ui| {
                if section == 3 {
                    if writable{
                        job=package_ui::utilities(ui);
                        ui.collapsing("Settings backups",|ui|{
                            note(ui,"Settings are stored in the folders you selected. Use Restore settings to locate a moved backup.");
                            let index=config().with_file_name("Configuration Backups");
                            for entry in fs::read_dir(index).into_iter().flatten().flatten(){
                                if let Ok(bytes)=fs::read(entry.path()) && let Ok(path)=serde_json::from_slice::<PathBuf>(&bytes){
                                    ui.horizontal_wrapped(|ui|{
                                        if ui.button("Review restore…").clicked(){job=Some(library::package::Job::Settings(path.clone()));}
                                        note(ui,path.display().to_string());
                                    });
                                }
                            }
                        });
                        ui.collapsing("Package and migration recovery",|ui|{
                            note(ui,"Undo restores verified originals and removes newly added files only if they still match the applied version.");
                            let records=library::package::records();
                            if records.is_empty(){ui.label("No retained packages.");}
                            for path in records{
                                let title=fs::read_to_string(path.join("title.txt")).unwrap_or_default();
                                ui.horizontal_wrapped(|ui|{
                                    if ui.button("Review undo…").clicked(){job=Some(library::package::Job::Undo(path.clone()));}
                                    ui.label(title);note(ui,path.file_name().unwrap().to_string_lossy());
                                });
                            }
                        });
                    }
                    note(
                        ui,
                        format!(
                            "NRO backups on this computer · {}",
                            manage::vault().display()
                        ),
                    );
                    if let Some(Err(err)) = &self.browser.history {
                        note(ui, err);
                    }
                    if let Some(Ok(items)) = &self.browser.history {
                        for item in items
                            .iter()
                            .filter(|s| s.path.to_lowercase().contains(&query))
                        {
                            shown += 1;
                            let current = apps.iter().find(|a| a.path == item.path);
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(&item.path);
                                let ago = std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .unwrap_or_default()
                                    .as_secs()
                                    .saturating_sub(item.date);
                                ui.label(format!("{} · {} min ago", item.version, ago / 60));
                                if writable && ui.button("Restore here…").clicked() {
                                    changes.push(Change {
                                        current: current.cloned(),
                                        action: Action::Restore(item.clone()),
                                    });
                                }
                            });
                        }
                    }
                } else if section == 1 {
                    for pkg in catalog
                        .iter()
                        .filter(|pkg|match filter{1=>pkg.curated,2=>pkg.enabled()&&!pkg.archive(),3=>pkg.enabled()&&pkg.archive(),4=>!pkg.available(),5=>pkg.available()&&!pkg.components().is_empty(),_=>true})
                        .filter(|pkg|[pkg.title,pkg.repo,pkg.asset.author.as_str(),pkg.asset.asset.as_str(),pkg.asset.description.as_str()].iter().any(|s|s.to_lowercase().contains(&query)))
                    {
                        shown += 1;
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(pkg.title);
                            ui.label(&pkg.version);
                            if pkg.asset.size>0{ui.label(units(pkg.asset.size));}
                            if !pkg.components().is_empty() && pkg.available(){
                                if writable&&ui.button("Review component…").clicked(){job=Some(library::package::Job::Component(Box::new(pkg.clone())));}
                            }else if apps
                                .iter()
                                .any(|a| pkg.matches(a) || pkg.identity(&a.title))
                            {
                                ui.colored_label(SKY, "Detected");
                            } else if writable && pkg.enabled() && ui.button(if pkg.archive(){"Review package…"}else if pkg.curated{"Install…"}else{"Review NRO…"}).clicked() {
                                changes.push(Change {
                                    current: None,
                                    action: Action::Release(pkg.clone()),
                                });
                            }
                            ui.hyperlink_to(
                                "Publisher ↗",pkg.website(),
                            );
                        });
                        note(ui,format!("{} · {}",pkg.repo,pkg.details()));
                        ui.push_id(pkg.repo,|ui|{ui.collapsing("Details",|ui|{
                            ui.label(&pkg.asset.description);
                            note(ui,pkg.compatibility());
                            for (_,path) in pkg.components(){note(ui,format!("Shared target · /{path}"));}
                            if pkg.cached(){ui.label("Available in local cache");}
                            note(ui,format!("Author · {}",pkg.asset.author));
                            if pkg.enabled(){
                                note(ui,format!("Target · {}",pkg.destination()));
                                if pkg.archive(){
                                    note(ui,format!("ZIP member · {}",pkg.member()));
                                    if ui.add_enabled(!self.browser.fetching, Button::new("Save complete ZIP…")).on_hover_text("Save the verified archive on this computer for manual asset setup.").clicked()
                                        && let Some(path)=FileDialog::new().set_file_name(&pkg.asset.asset).save_file(){
                                        save_archive=Some((pkg.clone(),path));
                                    }
                                }
                            }
                            ui.label(format!("Release SHA-256 · {}",pkg.asset.sha256));
                        });});
                    }
                } else {
                    let mut rows = apps.iter().collect::<Vec<_>>();
                    if section == 2 {
                        rows.sort_by_key(|app| automatic(app).is_none());
                    }
                    for app in rows {
                        if !app.title.to_lowercase().contains(&query)
                            && !app.path.to_lowercase().contains(&query)
                        {
                            continue;
                        }
                        let package = matching(app);
                        let status = package.map_or(
                            if catalog.is_empty() {
                                "Unchecked"
                            } else {
                                "Unknown application"
                            },
                            |p| p.status(app),
                        );
                        if section == 2 && (package.is_none() || status == "Up to date") {
                            continue;
                        }
                        shown += 1;
                        ui.separator();
                        let mut pick = |action| {
                            changes.push(Change {
                                current: Some(app.clone()),
                                action,
                            })
                        };
                        ui.horizontal(|ui| {
                            if let Some(icon) = self.browser.icons.get(&app.path) {
                                ui.add(
                                    egui::Image::new((icon.id(), vec2(40., 40.))).corner_radius(8),
                                );
                            }
                            let width = (ui.available_width() - 93.).max(140.);
                            ui.allocate_ui_with_layout(
                                vec2(width, 0.),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(width);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.strong(brief(&app.title, 32)).on_hover_text(&app.title);
                                        ui.label(if app.version.is_empty() {
                                            "Unknown version"
                                        } else {
                                            &app.version
                                        });
                                        if !catalog.is_empty() {
                                            ui.colored_label(
                                                if status == "Up to date" { OK } else { SKY },
                                                status,
                                            );
                                        }
                                        if let Some(pkg) = package {
                                            ui.hyperlink_to(
                                                format!("{} ↗", pkg.version),
                                                pkg.website(),
                                            );
                                            if pkg.enabled() && pkg.archive() && pkg.executable_sha256.is_none() &&
                                                ui.add_enabled(!self.browser.fetching,Button::new("Check ZIP")).on_hover_text(format!("Download {} on this computer and compare the embedded executable.",units(pkg.asset.size))).clicked(){check_archive=Some(pkg.clone());}
                                            if writable && pkg.enabled()
                                                && (pkg.identity(&app.title)||!pkg.curated)
                                                && status != "Up to date"
                                                && ui
                                                    .button(if status == "Update available" {
                                                        "Update…"
                                                    } else {
                                                        "Review…"
                                                    })
                                                    .clicked()
                                            {
                                                pick(Action::Release(pkg.clone()));
                                            }
                                        }
                                    });
                                    note(ui, format!("{} · {}", app.path, units(app.size)));
                                },
                            );
                            ui.push_id(&app.path, |ui| {
                                ui.menu_button("Actions", |ui| {
                                    if ui.button("Back up NRO").clicked() {
                                        ui.close();
                                        pick(Action::Backup);
                                    }
                                    if let Some(pkg) = package
                                        && writable
                                        && pkg.enabled() && (pkg.identity(&app.title)||!pkg.curated)
                                        && ui.button("Install catalog release…").clicked()
                                    {
                                        ui.close();
                                        pick(Action::Release(pkg.clone()));
                                    }
                                    if writable && ui.button("Replace NRO…").clicked() {
                                        ui.close();
                                        if let Some(path) = FileDialog::new()
                                            .add_filter("Homebrew", &["nro"])
                                            .pick_file()
                                        {
                                            pick(Action::Replace(path));
                                        }
                                    }
                                    if writable && library::package::managed(&list.drive,&app.path) && ui.button("Remove managed files…").clicked(){
                                        ui.close();job=Some(library::package::Job::Uninstall(app.path.clone()));
                                    }
                                    if writable && ui.button("Remove NRO only…").clicked() {
                                        ui.close();
                                        pick(Action::Remove);
                                    }
                                });
                            });
                        });
                    }
                }
                if shown == 0 {
                    note(
                        ui,
                        match section {
                            3 => "No matching backups on this computer.",
                            1 | 2 if catalog.is_empty() => {
                                "Choose Check for updates to load the Switch 2 catalog."
                            }
                            2 => "No matching updates. Unrecognized applications are excluded.",
                            _ => "No matching homebrew found.",
                        },
                    );
                }
            });
        if clear_cache {
            self.browser.fetching = true;
            self.background(|| {
                Message::SavedArchive(homebrew::clear_cache().unwrap_or_else(|e| e.to_string()))
            });
            return;
        }
        if offline {
            self.browser.fetching = true;
            self.browser.section = 1;
            self.background(|| Message::Cached(homebrew::offline().map_err(|e| e.to_string())));
            return;
        }
        if changes.len() == 1 && matches!(&changes[0].action, Action::Release(pkg) if pkg.archive())
        {
            job = Some(library::package::Job::Release(Box::new(changes.remove(0))));
        }
        if let Some(job) = job {
            self.run(Task::Package(job));
            return;
        }
        if !changes.is_empty() {
            let destination = match &list.drive.source {
                Source::Local(p) => p.display().to_string(),
                _ => list.drive.title.clone(),
            };
            self.browser.waiting = Some((
                Task::Manage(changes, true, Default::default()),
                format!("Review changes · {destination}"),
            ));
        }
        if let Some(p) = install {
            self.browser.waiting = Some((
                Task::Install(p.clone()),
                format!("Install {} in /switch?", p.display()),
            ));
        }
        if files {
            self.run(Task::List(list.path.clone()));
        }
        if let Some((pkg, path)) = save_archive {
            self.browser.fetching = true;
            self.background(move || {
                let cancel = Default::default();
                let p = Progress {
                    cancel: &cancel,
                    update: &|_| {},
                };
                Message::SavedArchive(match pkg.save_archive(&path, &p) {
                    Ok(()) => format!("Verified ZIP saved to {}", path.display()),
                    Err(e) => format!("Could not save ZIP · {e:#}"),
                })
            });
        }
        if let Some(pkg) = check_archive {
            self.browser.fetching = true;
            self.background(move || {
                let cancel = Default::default();
                let p = Progress {
                    cancel: &cancel,
                    update: &|_| {},
                };
                let result = pkg
                    .download(&p)
                    .and_then(|file| manage::digest(file.path()))
                    .map_err(|e| format!("{e:#}"));
                Message::Archive(pkg.asset.sha256.clone(), pkg.member().to_owned(), result)
            });
        }
        if check {
            self.browser.fetching = true;
            self.browser.section = 2;
            self.background(|| Message::Catalog(homebrew::catalog().map_err(|e| e.to_string())));
        }
        if rescan {
            self.run(Task::Inventory(vec![]));
        }
        if history {
            self.refresh_backups();
        }
    }

    pub(super) fn refresh_backups(&self) {
        self.background(|| {
            Message::Backups(
                library::manage::history(&library::manage::vault()).map_err(|e| e.to_string()),
            )
        });
    }

    fn files(&mut self, ui: &mut Ui, panel: Panel) {
        if panel == Panel::Apps
            && let Some(report) = &self.browser.verification
        {
            let complete = report.problem.is_none() && report.rows.len() == report.verified;
            let warning = Color32::from_rgb(255, 183, 132);
            ui.heading(if complete {
                "Installation verified"
            } else {
                "Installation needs attention"
            });
            note(
                ui,
                format!(
                    "{} · {} of {} verified · {} unverified",
                    report.destination,
                    report.verified,
                    report.rows.len(),
                    report.rows.len() - report.verified
                ),
            );
            note(
                ui,
                "Orbit read each verified NRO from its final location and matched its SHA-256 to the installation file.",
            );
            for (index, row) in report.rows.iter().enumerate() {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if index < report.verified {
                        ui.colored_label(OK, "Verified");
                    } else {
                        ui.colored_label(warning, "Not verified");
                    }
                    ui.strong(row);
                });
            }
            ui.separator();
            note(
                ui,
                format!(
                    "Backups retained for verified changes · {}",
                    report.retained
                ),
            );
            if let Some(err) = &report.problem {
                ui.colored_label(warning, err);
            }
            let mut done = false;
            let mut backups = false;
            ui.horizontal_wrapped(|ui| {
                done = primary(ui, "Done");
                backups = ui.button("View backups").clicked();
            });
            if done || backups {
                self.browser.verification = None;
                if backups {
                    self.browser.section = 3;
                    self.browser.query.clear();
                    self.refresh_backups();
                    if !self.browser.busy {
                        self.run(Task::Inventory(vec![]));
                    }
                }
            }
            return;
        }
        if self.browser.busy {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                if let Some((_, Task::Queue(batch))) = &self.browser.active_job {
                    let paused = batch.pause.load(Ordering::Relaxed);
                    if ui
                        .button(if paused {
                            "Resume queue"
                        } else {
                            "Pause after file"
                        })
                        .clicked()
                    {
                        batch.pause.store(!paused, Ordering::Relaxed);
                    }
                }
                if self.browser.can_stop && ui.button("Stop").clicked() {
                    self.browser.stop.store(true, Ordering::Relaxed);
                }
            });
            ui.label(&self.browser.status);
            if let Some(percent) = self
                .browser
                .status
                .split_whitespace()
                .find_map(|t| t.strip_suffix('%')?.parse::<u8>().ok())
            {
                ui.add(
                    ProgressBar::new(percent as f32 / 100.)
                        .desired_height(5.)
                        .fill(SKY),
                );
            }
            if let Some((_, Task::Queue(batch))) = &self.browser.active_job {
                ui.collapsing("Transfer queue", |ui| {
                    for file in &batch.files {
                        note(ui, file.display().to_string());
                    }
                });
            }
        } else {
            if !self.browser.status.is_empty() {
                ui.colored_label(Color32::from_rgb(255, 183, 132), &self.browser.status);
                if let Some(source) = self.browser.failed_probe.clone()
                    && ui.button("Retry connection").clicked()
                {
                    self.connect(source);
                }
            }
            if self.browser.waiting.is_none()
                && let Some((drive, task)) = self.browser.retry.clone()
                && self
                    .browser
                    .drives
                    .get(self.browser.active)
                    .is_some_and(|d| {
                        d.source == drive.source
                            && d.id == drive.id
                            && d.capacity == drive.capacity
                            && d.title == drive.title
                    })
            {
                ui.horizontal_wrapped(|ui|{
                    if ui.button("Retry transfer").on_hover_text("Existing uploads are compared byte for byte. Conflicting files stay untouched.").clicked(){self.run(task);}
                    if ui.button("Dismiss retry").clicked(){self.browser.retry=None;}
                });
            }
        }
        if panel == Panel::Apps && self.browser.busy && self.browser.active_job.is_none() {
            return;
        }
        if !self.browser.recent.is_empty() {
            ui.collapsing(
                format!("History · {}", brief(&self.browser.recent[0], 62)),
                |ui| {
                    for entry in &self.browser.recent {
                        note(ui, entry);
                    }
                },
            );
        }
        if let Some((mut task, msg)) = self.browser.waiting.take() {
            ui.strong(&msg);
            if let Task::Package(library::package::Job::Apply(plan)) = &mut task {
                let enabled = package_ui::review(ui, plan);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(enabled, Button::new("Apply and verify"))
                        .clicked()
                    {
                        self.run(task);
                    } else if !ui.button("Cancel").clicked() {
                        self.browser.waiting = Some((task, msg));
                    }
                });
                return;
            }
            let mut label = "Send and verify";
            if let Task::Manage(changes, keep, ..) = &mut task {
                use library::manage::Action;
                label = if changes
                    .iter()
                    .all(|c| matches!(c.action, Action::Release(_)) && c.current.is_some())
                {
                    if changes.len() > 1 {
                        "Update selected apps"
                    } else {
                        "Install release"
                    }
                } else {
                    "Confirm changes"
                };
                for c in changes.iter() {
                    ui.label(c.label());
                    if let Action::Release(pkg) = &c.action {
                        ui.hyperlink_to(format!("{} · Publisher ↗", pkg.repo), pkg.website());
                        if !pkg.curated {
                            ui.colored_label(Color32::LIGHT_YELLOW,"Community release. Confirm compatibility and any extra requirements with the publisher.");
                        }
                        if pkg.archive() {
                            note(
                                ui,
                                format!(
                                    "Only {} will be installed. Other assets and plugins need separate setup.",
                                    pkg.member()
                                ),
                            );
                        }
                    }
                    if let Some(old) = &c.current {
                        note(
                            ui,
                            format!(
                                "Installed version · {}",
                                if old.version.is_empty() {
                                    "Unknown"
                                } else {
                                    &old.version
                                }
                            ),
                        );
                        if let Action::Release(pkg) = &c.action
                            && pkg.status(old) != "Update available"
                        {
                            ui.colored_label(Color32::LIGHT_YELLOW,"Review this release. It may replace a custom build or downgrade the installed version.");
                        }
                    }
                }
                note(
                    ui,
                    "Only the selected NRO files change. Settings, plugins and saves are left alone.",
                );
                if changes.iter().any(|c| {
                    c.current.is_some() && !matches!(c.action, Action::Remove | Action::Backup)
                }) {
                    ui.separator();
                    ui.checkbox(
                        keep,
                        if changes.len() == 1 {
                            "Keep a backup of the previous version on this computer"
                        } else {
                            "Keep a backup of each previous version on this computer"
                        },
                    );
                    if !*keep {
                        note(
                            ui,
                            "Temporary recovery copies are discarded after success. You will not be able to undo this update from Backups.",
                        );
                    }
                }
                if *keep && changes.iter().any(|c| c.current.is_some()) {
                    note(
                        ui,
                        format!("Backup location · {}", library::manage::vault().display()),
                    );
                }
                if changes
                    .iter()
                    .any(|c| matches!(c.action, Action::Release(_)))
                {
                    note(
                        ui,
                        "Orbit downloads the Switch 2 release from its publisher and checks the catalog SHA-256. Confirm your console and build are compatible.",
                    );
                }
            } else {
                if let Task::Storage(ref op) = task {
                    label = "Confirm";
                    if let library::storage::Request::Quarantine(items) = op {
                        note(
                            ui,
                            "Each selected file is backed up and checked before removal. Other hidden files stay untouched.",
                        );
                        for item in items {
                            ui.label(&item.path);
                        }
                    }
                } else {
                    note(
                        ui,
                        "Only new files are created. Orbit reads the copy back to check it.",
                    );
                }
            }
            ui.horizontal(|ui| {
                if primary(ui, label) {
                    self.run(task);
                } else if !ui.button("Cancel").clicked() {
                    self.browser.waiting = Some((task, msg));
                }
            });
            return;
        }
        ui.add_enabled_ui(!self.browser.busy,|ui|{
            ui.horizontal_wrapped(|ui|{
                for source in self.browser.sources.clone(){
                    let selected=self.browser.drives.first().is_some_and(|d|d.source==source);
                    if ui.selectable_label(selected,brief(&source.label(),31)).clicked(){self.connect(source);}
                }
                if ui.button("Open folder…").clicked()&&let Some(p)=FileDialog::new().pick_folder(){
                    self.prefs.folders.retain(|v|v!=&p);
                    self.prefs.folders.insert(0,p.clone());
                    self.prefs.folders.truncate(5);
                    self.connect(Source::Local(p));}
                if !self.prefs.folders.is_empty(){ui.menu_button("Recent folders",|ui|{
                    for path in self.prefs.folders.clone(){if ui.button(path.display().to_string()).clicked(){self.connect(Source::Local(path));ui.close();}}
                    if ui.button("Clear recent folders").clicked(){self.prefs.folders.clear();ui.close();}
                });}
                if panel==Panel::Transfer{ui.checkbox(&mut self.prefs.notifications,"Completion notifications");}
                if image_button(ui,"cable","Connection help"){self.open(Panel::Link);}
            });
            self.volume_controls(ui);
            if self.browser.drives.is_empty(){
                if !self.browser.busy{
                    ui.add_space(11.);
                    let text=if self.live.is_some(){"Exit Orbit Link with + to return to USB file access."}else{"Connect a Switch in USB transfer mode, insert an SD card, or choose a local folder."};
                    note(ui,text);
                    if primary(ui,"Connection options"){self.open(Panel::Link);}
                }
                return
            }
            if self.browser.drives.len()>1{
                ui.horizontal_wrapped(|ui|{
                    let old=self.browser.active;
                    for (i,d) in self.browser.drives.iter().enumerate(){ui.selectable_value(&mut self.browser.active,i,d.name());}
                    if old!=self.browser.active{self.load_panel();}
                });
            }
            let d=self.browser.drives[self.browser.active].clone();
            if let Source::Local(path)=&d.source{note(ui,format!("Local · {}",path.display()));}
            ui.horizontal(|ui|{
                let space=if d.capacity>0{format!("{} free of {}",units(d.free),units(d.capacity))}else{"Capacity unavailable".into()};
                note(ui,format!("{}    ·    {space}    ·    {}",brief(d.name(),24),if d.writable{"Read & write"}else{"Read only"}));
            });
            if d.capacity>0{ui.add(ProgressBar::new(1.-(d.free as f32/d.capacity as f32).clamp(0.,1.)).fill(SKY).desired_height(4.));}
            if panel==Panel::Storage{self.storage_panel(ui,&d);return;}
            if panel==Panel::Backups{note(ui,"Copy previously exported saves to this computer. Use JKSV or Checkpoint on the console to export them first.");}
            if panel==Panel::Apps {
                if self.browser.listing.as_ref().is_some_and(|f|f.installed.is_some()){
                    self.manager(ui);
                    return;
                }
                ui.horizontal_wrapped(|ui|{
                    if ui.button("Scan installed apps").clicked(){ self.browser.section=0;self.run(Task::Inventory(vec![])); }
                    if self.browser.listing.is_none() && d.writable && ui.button("Create /switch…").clicked(){
                        self.browser.waiting=Some((Task::CreateDir(vec![],"switch".into()),format!("Create /switch in {}?",d.title)));
                    }
                    note(ui,"Scan the card root or choose a switch folder directly.");
                });
            }
            if panel==Panel::Album{note(ui,"Open an album folder and choose the download arrow to save a screenshot, video or folder to this computer.");}
            let Some(current)=&self.browser.listing else{
                if !self.browser.busy&&ui.button("Open root folder").clicked(){self.run(Task::List(vec![]));}
                return
            };
            let path=current.path.clone();
            let mut next=None;
            let mut ask=None;
            ui.horizontal(|ui|{
                if !path.is_empty()&&image_button(ui,"arrow-left","Up one level"){
                    let mut parent=path.clone();parent.pop();next=Some(Task::List(parent));
                }
                let address=format!("/{}",path.join("/"));
                ui.label(RichText::new(brief(&address,32)).font(bold(15.))).on_hover_text(address);
                if image_button(ui,"refresh-cw","Refresh folder"){next=Some(Task::List(path.clone()));}
                ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                    ui.add(TextEdit::singleline(&mut self.browser.query).hint_text("Search folder").desired_width(152.));
                });
            });
            if d.writable && matches!(panel,Panel::Apps|Panel::Transfer){
                ui.horizontal(|ui|{
                    if panel==Panel::Apps{
                        if primary(ui,"Add homebrew…")&&let Some(p)=FileDialog::new().add_filter("Homebrew",&["nro"]).pick_file(){
                            ask=Some((Task::Install(p.clone()),format!("Add {} to /switch on {}?",p.file_name().unwrap_or_default().to_string_lossy(),d.title)));
                        }
                        if let Some(p)=companion(self.prefs.model)&&ui.button("Add Orbit Link…").clicked(){
                            ask=Some((Task::Install(p),format!("Add Orbit Link for {} to /switch/OrbitLink on {}?",self.prefs.model.title(),d.title)));
                        }
                    }else if primary(ui,"Send files…") && let Some(files)=FileDialog::new().pick_files() && !files.is_empty() {
                        let label=if files.len()==1 {
                            files[0].file_name().unwrap_or_default().to_string_lossy().into_owned()
                        } else {
                            format!("{} files",files.len())
                        };
                        ask=Some((Task::Queue(library::queue::Batch{path:path.clone(),files,..Default::default()}),format!("Send {label} to /{} on {}?",path.join("/"),d.title)));
                    }
                    if panel==Panel::Transfer && ui.button("Send folder…").clicked() && let Some(folder)=FileDialog::new().pick_folder(){
                        let msg=format!("Send {} to /{} on {}? Hidden files will be skipped.",folder.display(),path.join("/"),d.title);
                        ask=Some((Task::Queue(library::queue::Batch{path:path.clone(),files:vec![folder],..Default::default()}),msg));
                    }
                    note(ui,"Verified after copying");
                });
            }
            let query=self.browser.query.to_lowercase();
            let items:Vec<_>=current.entries.iter().filter(|e|{
                let name=e.name.to_lowercase();
                if !name.contains(&query){return false;}
                match panel{
                    Panel::Album=>e.folder||e.is_media(),
                    Panel::Apps=>e.folder||e.is_app(),
                    Panel::Backups if path.is_empty()=>e.folder&&(name=="jksv"||name=="switch"||name.contains("checkpoint")||name.starts_with("jksv-")),
                    Panel::Backups if path==["switch"]=>e.folder&&(name.contains("checkpoint")||name.starts_with("jksv")),
                    _=>true
                }
            }).collect();
            ui.separator();
            if items.is_empty(){note(ui,"No matching items here.");}
            ScrollArea::vertical().id_salt(("entries",&path)).max_height((ui.ctx().content_rect().height()-475.).clamp(156.,379.)).auto_shrink([false,true]).show_rows(ui,34.,items.len(),|ui,range|{
                for idx in range{
                    let entry=items[idx];
                    ui.push_id(&entry.name,|ui|{
                        let (_,rect)=ui.allocate_space(vec2(ui.available_width()-12.,34.));
                        let row=hit(ui,rect,&format!("Open {}",entry.name));
                        let p=ui.painter();
                        if row.hovered(){p.rect_filled(rect,8,CARD);}
                        let sym=if entry.folder{"folder"}else if entry.is_media(){"image"}else if entry.is_app(){"gamepad-2"}else{"file"};
                        icon(p,rect.left_center()+vec2(16.,0.),sym,18.,if entry.folder{SKY}else{MUTED});
                        txt(p,rect.left_center()+vec2(37.,0.),Align2::LEFT_CENTER,brief(&entry.name,46),14.,INK,false);
                        if !entry.folder{txt(p,rect.right_center()-vec2(53.,0.),Align2::RIGHT_CENTER,units(entry.size),13.,MUTED,false);}
                        let down=hit(ui,Rect::from_center_size(rect.right_center()-vec2(21.,0.),vec2(38.,34.)),"Download a copy").on_hover_text("Download a copy");
                        icon(p,down.rect.center(),"download",17.,if down.hovered(){INK}else{MUTED});
                        if down.clicked()||(!entry.folder&&row.clicked()){
                            if let Some(dest)=FileDialog::new().set_title("Choose a destination for the copy").pick_folder(){next=Some(Task::Export(path.clone(),entry.clone(),dest));}
                        }else if row.on_hover_text(&entry.name).clicked()&&entry.folder{
                            let mut to=path.clone();to.push(entry.name.clone());next=Some(Task::List(to));
                        }
                    });
                }
            });
            ui.horizontal(|ui|{
                note(ui,format!("{} items",items.len()));
                if let Some(last)=self.browser.recent.first(){ui.colored_label(OK,brief(last,60));}
            });
            if let Some(job)=next{self.run(job);}
            if ask.is_some(){self.browser.waiting=ask;}
        });
    }
}
#[test]
#[ignore = "Requires access to public GitHub release metadata"]
fn release_tags() {
    for &(_, _, repo) in &PROJECTS {
        assert!(version(repo).is_ok_and(|v| !v.is_empty()), "{repo}");
    }
}
