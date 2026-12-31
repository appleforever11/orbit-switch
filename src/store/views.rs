use super::actions::Offer;
use super::*;
use crate::library::units;
const CATEGORIES: [&str; 12] = [
    "All categories",
    "Utilities",
    "Save Management",
    "File Management",
    "Games",
    "Emulation",
    "Customization",
    "Media",
    "Networking",
    "Plugins",
    "Development",
    "Apps",
];
const SORT: [&str; 4] = ["Recently updated", "New to Orbit", "Name", "Smallest first"];
const FILTER: [&str; 7] = [
    "All apps",
    "Favorites",
    "Downloaded",
    "Standalone",
    "Packages",
    "Components",
    "Manual",
];
const BLUE: Color32 = Color32::from_rgb(105, 183, 255);
fn category(p: &Package) -> usize {
    match p.id() {
        "checkpoint"
        | "jksv-ns2"
        | "nhse"
        | "pkforge"
        | "pkforge-console"
        | "pksm"
        | "seedsow-save-updater" => 2,
        "brewstore" | "ns2xusbdirect" | "ouncemtp" | "sw2transfer" | "sphaira"
        | "hozon-switch2" | "kaidump" | "romm2nx" => 3,
        "cemu" | "eden-switch2" | "gba-kaihen" | "melonds-nx2" | "melonds-switch2"
        | "ppsspp-nx2" | "ppsspp-nx2-xitrix" | "retroarch" | "scummvm-s2" | "sw2nes" | "sw2ps2"
        | "sw2snes" | "vita3k-nx" | "sw2rpgmgl" | "touncehle" => 5,
        "kai-menu-music" | "ounce-avatar-tool" | "kaijisho" | "hbmenu" | "hbmenu-official" => 6,
        "kaiphotos" | "kairadio" | "kaiplayer" | "kaivideo" | "kaitube" | "milkytrackernx2"
        | "nxgallery" | "kodi-ns2" | "nx-torrent-player" | "switch2iptv" | "switchfin"
        | "wiliwili-plus" | "kaireader" => 7,
        "ns2-fwftp" | "akira" | "moonlight-nx2" | "ouncecord" | "sharebridge"
        | "switch2-display" | "chromium-nx" | "firefox-ounce" | "netsurf-switch2" => 8,
        "ftpd-plugin" | "ouncerpc" | "okaihen" | "kaicheat" => 9,
        "sdl3" | "drako3d" | "kaihen-libs" | "nx2linux" | "engstrom" | "sw2-nro-forwarder" => 10,
        _ => match p.asset.category.as_str() {
            "game" => 4,
            "uti" | "sys" => 1,
            _ => 11,
        },
    }
}
fn publisher(p: &Package) -> &str {
    if p.asset.author.is_empty() {
        p.repo.split('/').next().unwrap_or(p.repo)
    } else {
        &p.asset.author
    }
}
fn initial(title: &str) -> String {
    let letters: String = title
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .take(2)
        .collect();
    if letters.is_empty() {
        "?".into()
    } else {
        letters
    }
}
fn paint_app_icon(ui: &Ui, rect: Rect, title: &str, key: &str, handle: Option<&TextureHandle>) {
    let radius = (rect.width() * 0.23) as u8;
    if let Some(texture) = handle {
        Image::new(texture).corner_radius(radius).paint_at(ui, rect);
    } else {
        let palette = [
            0x4666bc, 0x14756c, 0xaa456e, 0x7950ad, 0x3069a0, 0xa65234, 0x31677c,
        ];
        let color = palette[key.bytes().map(usize::from).sum::<usize>() % palette.len()];
        ui.painter().rect_filled(
            rect,
            radius,
            Color32::from_rgb((color >> 16) as u8, (color >> 8) as u8, color as u8),
        );
        txt(
            ui.painter(),
            rect.center(),
            Align2::CENTER_CENTER,
            initial(title),
            rect.width() * 0.35,
            Color32::WHITE,
            true,
        );
    }
    ui.painter().rect_stroke(
        rect,
        radius,
        Stroke::new(1_f32, Color32::from_white_alpha(34)),
        StrokeKind::Inside,
    );
}
fn pill(ui: &mut Ui, title: &str, on: bool) -> bool {
    ui.add(
        Button::new(RichText::new(title).font(bold(13.)).color(if on {
            Color32::WHITE
        } else {
            MUTED
        }))
        .fill(if on {
            Color32::from_rgb(39, 111, 215)
        } else {
            Color32::TRANSPARENT
        })
        .stroke(Stroke::NONE)
        .corner_radius(14),
    )
    .clicked()
}
impl Store {
    pub(crate) fn show_usb_backups(&mut self) {
        self.manage = false;
        self.detail = None;
        self.page = Page::Backups;
    }
    pub(crate) fn scroll_key(&self) -> String {
        format!(
            "{:?}-{:?}-{}-{}-{}-{}-{}",
            self.page,
            self.detail,
            self.author.as_deref().unwrap_or_default(),
            self.category,
            self.filter,
            self.sort,
            self.manage
        )
    }
    fn filters(&mut self) {
        self.query.clear();
        self.filter = 0;
        self.category = 0;
        self.sort = 0;
        self.author = None;
    }
    fn matches(&self, p: &Package, q: &str) -> bool {
        if self.author.as_ref().is_some_and(|a| a != publisher(p))
            || (self.category != 0 && self.category != category(p))
        {
            return false;
        }
        let ok = match self.filter {
            1 => self.data.stars.contains(p.id()),
            2 => p.cached(),
            3 => p.enabled() && !p.archive() && p.components().is_empty(),
            4 => p.archive(),
            5 => !p.components().is_empty(),
            6 => !p.available(),
            _ => true,
        };
        ok && (q.is_empty()
            || [
                p.title,
                p.repo,
                p.id(),
                publisher(p),
                &p.asset.description,
                &p.asset.asset,
                CATEGORIES[category(p)],
            ]
            .iter()
            .any(|text| text.to_lowercase().contains(q)))
    }
}
impl App {
    pub(crate) fn store_nav(&mut self, ui: &mut Ui) {
        let narrow = ui.available_width() < 745.;
        if !narrow {
            ui.heading("Homebrew");
            ui.add_space(6.);
        }

        if self.browser.verification.is_some() {
            ui.label("Update results");
            return;
        }
        if self.homebrew_busy() {
            ui.label("Activity");
            return;
        }
        let pending = self.browser.waiting.is_some();
        if !self.browser.busy && !pending {
            self.store.reviewing = None;
        }
        if pending {
            ui.label("Review changes");
            return;
        }
        let count = self.update_count();
        let mut selected = None;
        ui.spacing_mut().item_spacing.x = 3.;
        let available = ui.available_width() - 44.;
        ui.allocate_ui_with_layout(
            vec2(available, 32.),
            Layout::left_to_right(Align::Center).with_main_wrap(true),
            |ui| {
                for (tab, label) in [
                    (Page::Discover, "Discover"),
                    (Page::Library, "Installed"),
                    (Page::Updates, "Updates"),
                    (Page::Downloads, "Downloads"),
                    (Page::Backups, "Backups"),
                ] {
                    let label = if tab == Page::Updates && count > 0 {
                        format!("{label}  {count}")
                    } else {
                        label.to_owned()
                    };
                    if pill(ui, &label, self.store.page == tab && !self.store.manage) {
                        selected = Some(tab);
                    }
                }
                if !self.orbit_card()
                    && !self.orbit_scan_busy()
                    && pill(ui, "Advanced", self.store.manage)
                {
                    self.store.manage = true;
                    self.store.reviewing = None;
                    self.browser.section = 0;
                    if !self.browser.busy
                        && !self.browser.drives.is_empty()
                        && self.live().is_none()
                    {
                        self.load_panel();
                    }
                }
            },
        );
        if let Some(tab) = selected {
            self.store.receipt = None;
            self.store.page = tab;
            self.store.detail = None;
            self.store.manage = false;
            self.store.reviewing = None;
            self.store.filters();
            self.store.removing = false;
            if tab == Page::Backups {
                self.refresh_backups();
            }
        }
    }
    pub(crate) fn live(&self) -> Option<&Listing> {
        let list = self.browser.listing.as_ref()?;
        let drive = self.browser.drives.get(self.browser.active)?;
        (list.drive.source == drive.source
            && list.drive.id == drive.id
            && list.installed.is_some()
            && self.orbit_ready(&drive.source))
        .then_some(list)
    }
    pub(super) fn can_install(&self) -> bool {
        !self.browser.busy
            && self.live().is_some_and(|list| {
                list.drive.writable
                    && match &list.drive.source {
                        Source::Local(_) => self.prefs.model == Generation::Two,
                        Source::Orbit(_) => list.drive.is_sd() && !self.bench.transferring(),
                        Source::Usb { product, .. } => {
                            product == "Nintendo Switch 2" && list.drive.is_sd()
                        }
                    }
            })
    }
    pub(crate) fn installed(&self) -> &[Installed] {
        self.live()
            .and_then(|l| l.installed.as_deref())
            .or_else(|| {
                self.store
                    .data
                    .profiles
                    .get(self.store.data.selected)
                    .map(|p| p.apps.as_slice())
            })
            .unwrap_or_default()
    }
    pub(crate) fn homebrew_busy(&self) -> bool {
        self.browser.busy
            && (matches!(self.browser.active_job, Some((_, Task::Manage(..))))
                || self.store.reviewing.is_some()
                || self.store.applying.is_some())
    }
    fn store_source(&mut self, ui: &mut Ui) {
        if self.browser.busy || self.browser.mounting {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.strong(if self.orbit_scan_busy() {
                    "Scanning the paired microSD…"
                } else {
                    "Checking microSD…"
                });
                if self.orbit_scan_busy()
                    && self.browser.can_stop
                    && ui.small_button("Stop scan").clicked()
                {
                    self.browser
                        .stop
                        .store(true, std::sync::atomic::Ordering::Release);
                }
                note(ui, brief(&self.browser.status, 86));
            });
        } else if let Some(list) = self.live() {
            let target = list.drive.source.label();
            let writable = self.can_install();
            ui.horizontal_wrapped(|ui| {
                if writable {
                    ui.colored_label(OK, "Connected");
                } else {
                    ui.colored_label(CORAL, "View only");
                }
                ui.label(brief(&target, 65)).on_hover_text(&target);
                if (self.store.detail.is_some()
                    || !matches!(self.store.page, Page::Library | Page::Updates))
                    && ui.button("Rescan").clicked()
                {
                    self.run(Task::Inventory(vec![]));
                }
                self.usb_card_button(ui);
                if ui.button("Change card…").clicked() {
                    self.open_card();
                }
            });
            if self.orbit_card() {
                ui.small("Previous versions are also kept on the microSD.");
            } else if !writable {
                note(
                    ui,
                    "Choose a writable Switch 2 microSD to install apps and updates.",
                );
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                self.usb_card_button(ui);
                if primary(ui, "Open microSD…") {
                    self.open_card();
                }
                self.sources(ui);
                self.recent_folders(ui);
                if !self.browser.drives.is_empty() && ui.button("Retry scan").clicked() {
                    self.run(Task::Inventory(vec![]));
                }
            });
            if self.browser.failed_probe.is_some() && !self.browser.status.is_empty() {
                ui.colored_label(
                    CORAL,
                    format!("Could not open storage · {}", self.browser.status),
                );
            }
            if self.bench.homebrew_token().is_some() {
                note(
                    ui,
                    "Orbit is connected. Scan the Switch 2 microSD to check for updates.",
                );
            } else if self.bench.can_share_files() {
                note(
                    ui,
                    "Homebrew needs full card access through Orbit Combo 2, MTP or a mounted microSD.",
                );
            } else {
                note(
                    ui,
                    "Choose the card or its switch folder, or connect with MTP. Orbit checks the card before installing.",
                );
            }
        }
        ui.separator();
    }
    pub(crate) fn store_page(&mut self, ui: &mut Ui) {
        if self.store.checking_downloads {
            ui.horizontal(|ui| {
                ui.spinner();
                note(ui, "Checking saved downloads…");
            });
        }
        if self.store.saved_error {
            ui.colored_label(
                CORAL,
                "Couldn’t read Store.json. Changes are temporary to protect your previous data.",
            );
        }
        if !self.store.message.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if image_button(ui, "x", "Dismiss store notice") {
                    self.store.message.clear();
                }
                ui.label(&self.store.message);
            });
        }
        if self.store.active.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                note(ui, brief(&self.store.progress, 85));
                if ui.small_button("Cancel download").clicked()
                    && let Some((_, cancel)) = &self.store.active
                {
                    cancel.store(true, std::sync::atomic::Ordering::Release);
                }
            });
        }
        if let Some(receipt) = self.store.receipt.clone() {
            ui.horizontal_wrapped(|ui| {
                if image_button(ui, "x", "Dismiss installation result") {
                    self.store.receipt = None;
                }
                ui.strong(receipt);
                if self.store.page != Page::Backups && ui.link("Backups").clicked() {
                    self.store.detail = None;
                    self.store.page = Page::Backups;
                    self.refresh_backups();
                }
            });
        }
        self.store_source(ui);
        let packages = self
            .browser
            .catalog
            .as_ref()
            .and_then(|c| c.as_ref().ok())
            .cloned()
            .unwrap_or_default();
        if let Some(id) = &self.store.detail
            && let Some(pkg) = packages.iter().find(|p| p.id() == id)
        {
            self.detail_page(ui, pkg, &packages);
            return;
        }
        match self.store.page {
            Page::Discover => self.discover(ui, &packages),
            Page::Library | Page::Updates => self.store_library(ui, &packages),
            Page::Downloads => self.downloads(ui, &packages),
            Page::Backups => self.store_backups(ui),
        }
    }
    fn app_icon(&mut self, ui: &Ui, p: &Package, rect: Rect) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        let handle = self.artwork(&p.asset.icon, false);
        paint_app_icon(ui, rect, p.title, p.id(), handle.as_ref());
    }
    // Some homebrew packages ship the same default icon. Keep it recognizable
    // but add initials to distinguish those rows within the current scan.
    fn repeated_icon(&self, app: &Installed) -> bool {
        if self.live().is_some() {
            return app.icon.as_ref().is_some_and(|pixels| {
                self.installed()
                    .iter()
                    .any(|other| other.path != app.path && other.icon.as_ref() == Some(pixels))
            });
        }
        let Some(profile) = self.store.data.profiles.get(self.store.data.selected) else {
            return false;
        };
        profile.thumbnails.get(&app.path).is_some_and(|icon| {
            profile
                .thumbnails
                .iter()
                .any(|(path, other)| path != &app.path && icon == other)
        })
    }
    fn installed_icon(&mut self, ui: &Ui, rect: Rect, app: &Installed, pkg: Option<&Package>) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        // An SD path alone cannot distinguish two cards. Use live textures
        // only with the current scan, and saved thumbnails only for its profile.
        let embedded = if self.live().is_some() {
            self.browser.icons.get(&app.path).cloned()
        } else {
            self.store
                .data
                .profiles
                .get(self.store.data.selected)
                .and_then(|profile| profile.thumbnails.get(&app.path))
                .and_then(|icon| self.store.art.saved_icon(ui.ctx(), icon))
        };
        if embedded.is_none()
            && let Some(p) = pkg
        {
            self.app_icon(ui, p, rect);
        } else {
            paint_app_icon(ui, rect, &app.title, &app.path, embedded.as_ref());
            if embedded.is_some() && self.repeated_icon(app) {
                let tag = Rect::from_min_size(rect.right_bottom() - vec2(23., 15.), vec2(25., 17.));
                let colors = [0x275eac, 0x7451b2, 0x13756c, 0x914070, 0x994627];
                let idx = app
                    .title
                    .bytes()
                    .fold(0usize, |v, b| v.wrapping_mul(31).wrapping_add(b as usize))
                    % colors.len();
                let c = colors[idx];
                let fill = Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8);
                ui.painter().rect_filled(tag.expand(1.5), 6, BG);
                ui.painter().rect_filled(tag, 5, fill);
                txt(
                    ui.painter(),
                    tag.center(),
                    Align2::CENTER_CENTER,
                    initial(&app.title),
                    10.5,
                    Color32::WHITE,
                    true,
                );
            }
        }
    }
    fn feature(&mut self, ui: &mut Ui, p: &Package, second: bool) {
        let (r, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 159.), Sense::click());
        let response = response.on_hover_cursor(CursorIcon::PointingHand);
        let bg = if second {
            Color32::from_rgb(24, 71, 91)
        } else {
            Color32::from_rgb(57, 44, 113)
        };
        let color = if second {
            Color32::from_rgb(67, 203, 189)
        } else {
            Color32::from_rgb(194, 136, 244)
        };
        let paint = ui.painter_at(r);
        paint.rect_filled(r, 18, bg);
        let center = pos2(r.right() - r.width() * 0.21, r.center().y);
        for i in 0..13 {
            let radius = 31. + i as f32 * 10.;
            let pts = (0..=80)
                .map(|n| {
                    let t = n as f32 * std::f32::consts::TAU / 80.;
                    center
                        + vec2(
                            t.cos() * radius,
                            (t.sin() + 0.26 * (t * 3. + i as f32 * 0.22).sin()) * radius * 0.90,
                        )
                })
                .collect::<Vec<_>>();
            paint.add(Shape::line(
                pts,
                Stroke::new(2.4_f32, color.gamma_multiply(0.76 - 0.036 * i as f32)),
            ));
        }
        let left = r.left() + 20.;
        txt(
            &paint,
            pos2(left, r.top() + 24.),
            Align2::LEFT_CENTER,
            if second {
                "ESSENTIALS"
            } else {
                "EDITOR’S PICK"
            },
            11.,
            if second {
                Color32::from_rgb(152, 246, 239)
            } else {
                Color32::from_rgb(225, 194, 255)
            },
            true,
        );
        txt(
            &paint,
            pos2(left, r.top() + 58.),
            Align2::LEFT_CENTER,
            p.title,
            25.,
            Color32::WHITE,
            true,
        );
        let sub = if second {
            "A new home for homebrew"
        } else {
            "Sketch, write and draw"
        };
        txt(
            &paint,
            pos2(left, r.top() + 86.),
            Align2::LEFT_CENTER,
            sub,
            13.,
            INK,
            false,
        );
        let button = Rect::from_min_size(pos2(left, r.bottom() - 44.), vec2(94., 28.));
        paint.rect_filled(
            button,
            14,
            Color32::from_white_alpha(if response.hovered() { 78 } else { 40 }),
        );
        txt(
            &paint,
            button.center(),
            Align2::CENTER_CENTER,
            "View app",
            13.,
            Color32::WHITE,
            true,
        );
        let size = (r.width() * 0.225).min(99.);
        self.app_icon(ui, p, Rect::from_center_size(center, Vec2::splat(size)));
        if response.clicked() {
            self.store.detail = Some(p.id().into());
        }
    }
    fn tile(&mut self, ui: &mut Ui, p: &Package) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 79.), Sense::hover());
        if !ui.is_rect_visible(r) {
            return;
        }
        let action = Rect::from_center_size(pos2(r.right() - 40., r.center().y), vec2(76., 28.));
        let body = Rect::from_min_max(r.min, pos2(action.left() - 3., r.bottom()));
        let pressed = hit(ui, body, &format!("View {} {}", p.title, p.id()));
        let offer = self.offer(p);
        let action_label = offer.label(self.quick_ready());
        let label = action_label.unwrap_or(if offer == Offer::Current {
            "Installed"
        } else {
            "Details"
        });
        let get = hit(ui, action, &format!("{label} {}", p.id()));
        let a = Rect::from_min_size(pos2(r.left() + 2., r.center().y - 27.), Vec2::splat(54.));
        let paint = ui.painter();
        if pressed.hovered() {
            paint.rect_filled(body, 10, Color32::from_white_alpha(10));
        }
        self.app_icon(ui, p, a);
        let x = a.right() + 11.;
        let text = paint.with_clip_rect(Rect::from_min_max(pos2(x, r.top()), body.max));
        let star = self.store.data.stars.contains(p.id());
        let title = if star {
            format!("★ {}", p.title)
        } else {
            p.title.into()
        };
        let max = (body.right() - x - 5.).max(30.);
        let fit = |s: &str, font: FontId| {
            let mut value = s.to_string();
            while value.chars().count() > 2
                && text
                    .layout_no_wrap(value.clone(), font.clone(), INK)
                    .size()
                    .x
                    > max
            {
                value = brief(&value, value.chars().count() - 1);
            }
            value
        };
        txt(
            &text,
            pos2(x, r.center().y - 10.),
            Align2::LEFT_CENTER,
            fit(&title, bold(14.)),
            14.,
            INK,
            true,
        );
        txt(
            &text,
            pos2(x, r.center().y + 11.),
            Align2::LEFT_CENTER,
            fit(publisher(p), FontId::proportional(12.)),
            12.,
            MUTED,
            false,
        );
        paint.rect_filled(
            action,
            14,
            Color32::from_white_alpha(if get.hovered() { 52 } else { 24 }),
        );
        txt(
            paint,
            action.center(),
            Align2::CENTER_CENTER,
            label,
            12.,
            BLUE,
            true,
        );
        paint.hline(x..=r.right(), r.bottom(), Stroke::new(1_f32, LINE));
        if get.clicked() && action_label.is_some() {
            self.run_offer(p);
        } else if pressed.clicked() || get.clicked() {
            self.store.detail = Some(p.id().into());
        }
    }
    fn discover(&mut self, ui: &mut Ui, packages: &[Package]) {
        ui.horizontal_wrapped(|ui| {
            let search = ui.add(
                TextEdit::singleline(&mut self.store.query)
                    .id(Id::new("store-search"))
                    .hint_text("Search apps and developers")
                    .desired_width((ui.available_width() * 0.29).clamp(166., 296.))
                    .margin(vec2(11., 7.)),
            );
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
                search.request_focus();
            }
            if !self.store.query.is_empty() && image_button(ui, "x", "Clear search") {
                self.store.query.clear();
            }
            for (key, items, value) in [
                ("Category", &CATEGORIES[..], &mut self.store.category),
                ("Filter", &FILTER[..], &mut self.store.filter),
                ("Sort", &SORT[..], &mut self.store.sort),
            ] {
                ComboBox::from_id_salt(key)
                    .width(136.)
                    .selected_text(items[*value])
                    .show_ui(ui, |ui| {
                        for (index, t) in items.iter().enumerate() {
                            ui.selectable_value(value, index, *t);
                        }
                    });
            }
            if self.browser.fetching {
                ui.spinner();
            } else if image_button(ui, "refresh-cw", "Refresh catalog") {
                self.refresh_store();
            }
        });
        let q = self.store.query.trim().to_lowercase();
        let mut list: Vec<_> = packages
            .iter()
            .filter(|p| self.store.matches(p, &q))
            .collect();
        match self.store.sort {
            1 => list.sort_by_key(|p| {
                std::cmp::Reverse(self.store.data.first_seen.get(p.id()).copied().unwrap_or(0))
            }),
            2 => list.sort_by_cached_key(|p| p.title.to_lowercase()),
            3 => list.sort_by_key(|p| {
                if p.asset.size == 0 {
                    u64::MAX
                } else {
                    p.asset.size
                }
            }),
            _ => list.sort_by_key(|p| std::cmp::Reverse(p.asset.published)),
        }
        let featured = q.is_empty()
            && self.store.author.is_none()
            && self.store.category == 0
            && self.store.filter == 0
            && self.store.sort == 0;
        if featured && ui.available_width() > 650. {
            ui.columns(2, |cols| {
                for (i, id) in ["kaicanvas", "sphaira"].iter().enumerate() {
                    if let Some(p) = list.iter().find(|p| p.id() == *id) {
                        self.feature(&mut cols[i], p, i == 1);
                    }
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            let title = if let Some(a) = &self.store.author {
                a.as_str()
            } else if self.store.filter == 1 {
                "Favorites"
            } else if featured {
                "Recently updated"
            } else if self.store.sort == 1 {
                "New to Orbit"
            } else {
                "Browse apps"
            };
            ui.label(RichText::new(title).font(bold(20.)));
            note(ui, format!("{} apps", list.len()));
            if !featured && ui.small_button("Reset").clicked() {
                self.store.filters();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .selectable_label(self.store.filter == 1, "★  Favorites")
                    .clicked()
                {
                    self.store.filters();
                    self.store.filter = 1;
                }
                if ui.available_width() > 135. {
                    note(ui, &self.store.status);
                }
            });
        });
        if list.is_empty() {
            note(
                ui,
                "Nothing matches these filters. Try a different name or reset the filters.",
            );
        }
        let cols = if ui.available_width() > 865. {
            3
        } else if ui.available_width() > 558. {
            2
        } else {
            1
        };
        ui.spacing_mut().item_spacing = vec2(20., 1.);
        for row in list.chunks(cols) {
            ui.columns(cols, |columns| {
                for (col, p) in columns.iter_mut().zip(row) {
                    self.tile(col, p);
                }
            });
        }
    }
}

impl App {
    fn detail_page(&mut self, ui: &mut Ui, p: &Package, packages: &[Package]) {
        if ui.link("‹ Back").clicked() {
            self.store.detail = None;
        }
        ui.add_space(12.);
        ui.horizontal(|ui| {
            let rect = ui.allocate_exact_size(vec2(105., 105.), Sense::hover()).0;
            self.app_icon(ui, p, rect);
            ui.add_space(10.);
            ui.vertical(|ui| {
                ui.label(RichText::new(p.title).font(bold(24.)));
                let who = publisher(p);
                if ui
                    .link(format!("{who}  ›"))
                    .on_hover_text("See more by this developer")
                    .clicked()
                {
                    self.store.page = Page::Discover;
                    self.store.detail = None;
                    self.store.filters();
                    self.store.author = Some(who.into());
                }
                note(
                    ui,
                    format!(
                        "{}   ·   {}   ·   {}   ·   {}",
                        CATEGORIES[category(p)],
                        p.version,
                        units(p.asset.size),
                        date(p.asset.published)
                    ),
                );
                let offer = self.offer(p);
                ui.horizontal_wrapped(|ui| {
                    self.release_button(ui, p, &offer);
                    if p.downloadable() && !offer.upgrade() {
                        let saved = self
                            .store
                            .data
                            .downloads
                            .get(p.id())
                            .is_some_and(|d| d.sha == p.asset.sha256 && d.file().is_some());
                        if saved {
                            if ui.button("Show download").clicked() {
                                self.store.page = Page::Downloads;
                                self.store.detail = None;
                            }
                        } else if self
                            .store
                            .active
                            .as_ref()
                            .is_some_and(|(id, _)| id == p.id())
                            || self.store.waiting.iter().any(|q| q.id() == p.id())
                        {
                            note(ui, "Saving…");
                        } else if ui
                            .button(if cfg!(target_os = "macos") {
                                "Save to Mac"
                            } else {
                                "Save to computer"
                            })
                            .on_hover_text("Keep a verified copy in Downloads for later use")
                            .clicked()
                        {
                            self.download(p);
                        }
                    }
                    let star = self.store.data.stars.contains(p.id());
                    if ui
                        .button(if star { "Unfavorite" } else { "Favorite" })
                        .clicked()
                    {
                        if star {
                            self.store.data.stars.remove(p.id());
                        } else {
                            self.store.data.stars.insert(p.id().into());
                        }
                        self.store.save();
                    }
                });
            });
        });
        ui.add_space(12.);
        ui.separator();
        match self.offer(p) {
            Offer::Manual(why) => note(ui, why),
            Offer::Update(_) => note(
                ui,
                "Update replaces the app and keeps a backup. Settings, plugins and other files stay in place.",
            ),
            Offer::Install if !p.components().is_empty() => note(
                ui,
                "This bundle includes multiple files. Review each destination before installing.",
            ),
            _ => {}
        }
        ui.label(&p.asset.description);
        ui.horizontal_wrapped(|ui| {
            ui.hyperlink_to("Developer website ↗", p.website());
            if p.website().starts_with("https://github.com/") {
                ui.hyperlink_to(
                    "Releases ↗",
                    format!("{}/releases", p.website().trim_end_matches('/')),
                );
            }
        });
        ui.add_space(10.);
        ui.heading("Installation");
        ui.label(p.compatibility());
        note(ui, p.details());
        ui.collapsing("Release file", |ui| {
            ui.label(&p.asset.asset);
            ui.label(format!("SHA-256  {}", p.asset.sha256));
        });
        self.publisher_details(p);
        let info = self.store.art.details.get(p.id());
        let images = info.map(|d| d.images.clone()).unwrap_or_default();
        ui.add_space(10.);
        ui.heading("What’s New");
        if let Some(d) = info
            && !d.notes.is_empty()
        {
            ui.label(&d.notes);
        } else if !p.asset.changelog.is_empty() {
            ui.label(&p.asset.changelog);
        } else if info.is_some_and(|d| d.loading) {
            ui.spinner();
        } else {
            note(
                ui,
                "No release notes available here. Visit the developer website for details.",
            );
        }
        ui.horizontal_wrapped(|ui| {
            for url in std::iter::once(&p.asset.banner_url).chain(images.iter()) {
                if let Some(t) = self.artwork(url, true) {
                    ui.add(
                        Image::new(&t)
                            .max_width(270.)
                            .max_height(155.)
                            .corner_radius(10),
                    );
                }
            }
        });
        let mut more = packages
            .iter()
            .filter(|q| publisher(q) == publisher(p) && q.id() != p.id())
            .peekable();
        if more.peek().is_some() {
            ui.heading(format!("More by {}", publisher(p)));
            for q in more.take(4) {
                self.tile(ui, q);
            }
        }
    }
    fn store_library(&mut self, ui: &mut Ui, packages: &[Package]) {
        let updates = self.store.page == Page::Updates;
        let live = self.live().is_some();
        ui.heading(if updates { "Updates" } else { "Installed apps" });
        if self.browser.busy {
            return;
        }
        if !live {
            let d = &mut self.store.data;
            if d.profiles.is_empty() {
                note(
                    ui,
                    "Open a microSD above to scan your installed apps. You can browse Discover while disconnected.",
                );
                return;
            }
            d.selected = d.selected.min(d.profiles.len() - 1);
            ui.horizontal_wrapped(|ui| {
                let d = &mut self.store.data;
                let old = d.selected;
                ComboBox::from_id_salt("libraries")
                    .selected_text(&d.profiles[old].name)
                    .show_ui(ui, |ui| {
                        for (i, profile) in d.profiles.iter().enumerate() {
                            ui.selectable_value(&mut d.selected, i, &profile.name);
                        }
                    });
                if old != d.selected {
                    self.store.removing = false;
                    self.store.rename.clear();
                    self.store.save();
                }
            });
            let s = &mut self.store;
            let i = s.data.selected;
            note(
                ui,
                format!(
                    "Saved scan from {} · Reconnect this card to update apps.",
                    date(s.data.profiles[i].date)
                ),
            );
            ui.collapsing("Edit saved library", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        TextEdit::singleline(&mut s.rename)
                            .hint_text("Library name")
                            .desired_width(160.),
                    );
                    if !s.rename.trim().is_empty() && ui.button("Rename").clicked() {
                        s.data.profiles[i].name = s.rename.trim().into();
                        s.rename.clear();
                        s.save();
                    }
                    if ui.button("Keep a copy").clicked() {
                        let p = &s.data.profiles[i];
                        s.data.profiles.push(Profile {
                            generation: p.generation,
                            name: format!("{} copy", p.name),
                            key: String::new(),
                            date: p.date,
                            apps: p.apps.clone(),
                            thumbnails: p.thumbnails.clone(),
                        });
                        s.data.limit_thumbnails();
                        s.save();
                    }
                    if ui
                        .button(if s.removing {
                            "Confirm removal"
                        } else {
                            "Forget scan…"
                        })
                        .clicked()
                    {
                        if s.removing {
                            s.data.profiles.remove(i);
                            s.data.selected = 0;
                            s.save();
                        }
                        s.removing = !s.removing;
                    }
                });
            });
        }
        let generation = if let Some(list) = self.live() {
            list.drive.source.generation()
        } else {
            self.store
                .data
                .profiles
                .get(self.store.data.selected)
                .and_then(|p| p.generation)
        };
        let packages = if generation == Some(Generation::Switch)
            || (live && generation.is_none() && self.prefs.model == Generation::Switch)
        {
            if updates {
                note(
                    ui,
                    "The update catalog contains Switch 2 builds. Use Advanced to add an original Switch NRO.",
                );
                return;
            }
            &[][..]
        } else {
            packages
        };
        let apps = self.installed().to_vec();
        if apps.is_empty() {
            note(ui, "No apps found in this scan.");
            return;
        }
        let mut rows: Vec<_> = apps
            .iter()
            .map(|app| {
                let pkg = updates::matching(packages, app);
                let offer = pkg.map(|p| actions::decide(packages, &apps, p));
                (app, pkg, offer)
            })
            .collect();
        rows.sort_by_cached_key(|(app, _, offer)| {
            (
                match offer {
                    Some(Offer::Update(_)) => 0,
                    _ => 2,
                },
                app.title.to_lowercase(),
            )
        });
        let mut shown = 0;
        for (app, pkg, offer) in &rows {
            if updates && !offer.as_ref().is_some_and(Offer::upgrade) {
                continue;
            }
            self.installed_row(ui, app, *pkg, offer.as_ref());
            shown += 1;
        }
        if updates {
            let other = rows
                .iter()
                .filter(|(_, _, o)| matches!(o, Some(Offer::Manual(_)) | None))
                .count();
            if shown == 0 && !self.browser.fetching {
                if other == 0 {
                    ui.colored_label(
                        OK,
                        if live {
                            "All matched apps are up to date."
                        } else {
                            "No updates found in the saved scan."
                        },
                    );
                } else {
                    ui.strong("No verified updates available.");
                }
            }
            if other > 0 {
                ui.add_space(12.);
                ui.collapsing(format!("Other installed builds ({other})"), |ui| {
                    note(
                        ui,
                        "Orbit couldn’t confirm a newer compatible release for these apps.",
                    );
                    for (app, pkg, offer) in &rows {
                        if matches!(offer, Some(Offer::Manual(_)) | None) {
                            self.installed_row(ui, app, *pkg, offer.as_ref());
                        }
                    }
                });
            }
        }
    }
    fn installed_row(
        &mut self,
        ui: &mut Ui,
        app: &Installed,
        pkg: Option<&Package>,
        offer: Option<&Offer>,
    ) {
        ui.separator();
        ui.push_id(&app.path, |ui| {
            ui.horizontal(|ui| {
                let (r, icon) = ui.allocate_exact_size(Vec2::splat(48.), Sense::hover());
                self.installed_icon(ui, r, app, pkg);
                icon.on_hover_text(&app.path);
                ui.add_space(4.);
                let width = (ui.available_width() - 110.).max(100.);
                ui.allocate_ui_with_layout(vec2(width, 48.), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(width);
                    if self.store.page == Page::Updates {
                        ui.add_space(3.);
                    }
                    ui.spacing_mut().item_spacing.y = 3.;
                    ui.spacing_mut().interact_size.y = 20.;
                    if let Some(p) = pkg {
                        if ui
                            .link(RichText::new(p.title).font(bold(16.)))
                            .on_hover_text(&app.path)
                            .clicked()
                        {
                            self.store.detail = Some(p.id().into());
                        }
                    } else {
                        ui.add(Label::new(RichText::new(&app.title).font(bold(16.))).truncate())
                            .on_hover_text(&app.path);
                    }
                    let version = if app.version.is_empty() {
                        "Unknown version"
                    } else {
                        &app.version
                    };
                    let detail = match (offer, pkg) {
                        (Some(Offer::Update(_)), Some(p)) => format!("{version}  →  {}", p.version),
                        (Some(Offer::Manual(why)), _) => format!("{version}  ·  {why}"),
                        (None, _) => format!("{version}  ·  Local app"),
                        _ => version.to_owned(),
                    };
                    ui.add(Label::new(RichText::new(&detail).size(13.).color(MUTED)).truncate())
                        .on_hover_text(&detail);
                    if self.store.page != Page::Updates {
                        ui.add(
                            Label::new(RichText::new(&app.path).small().color(MUTED)).truncate(),
                        )
                        .on_hover_text(&app.path);
                    }
                });
                if let (Some(p), Some(offer)) = (pkg, offer) {
                    self.release_button(ui, p, offer);
                }
            })
        });
    }
    fn downloads(&mut self, ui: &mut Ui, packages: &[Package]) {
        ui.heading("Downloads");
        note(
            ui,
            if cfg!(target_os = "macos") {
                "Files saved on this Mac. Choose an app to install it on the connected card."
            } else {
                "Files saved on this computer. Choose an app to install it on the connected card."
            },
        );
        let data = &self.store.data;
        let ids: BTreeSet<_> = data
            .queue
            .keys()
            .chain(data.downloads.keys())
            .cloned()
            .collect();
        let mut count = 0;
        for id in ids {
            let saved = self.store.data.queue.get(&id).cloned();
            let entry = self
                .store
                .data
                .downloads
                .get(&id)
                .cloned()
                .and_then(|d| d.file().map(|f| (d, f)));
            if entry.is_none() && saved.is_none() {
                continue;
            }
            count += 1;
            let pkg = packages.iter().find(|p| p.id() == id);
            let matched = pkg.is_some_and(|p| {
                saved.as_ref() == Some(&p.asset.sha256) && self.offer(p) == Offer::Current
            });
            ui.separator();
            ui.push_id(&id, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if let Some(p) = pkg {
                        if ui.link(RichText::new(p.title).font(bold(15.))).clicked() {
                            self.store.detail = Some(id.clone());
                        }
                    } else {
                        ui.strong(entry.as_ref().map_or(id.as_str(), |(d, _)| &d.title));
                    }
                    if let Some((d, _)) = &entry {
                        note(ui, format!("{} · {}", d.version, d.filename));
                    }
                    if let Some(p) = pkg {
                        let offer = self.offer(p);
                        if offer.upgrade() {
                            note(ui, format!("Latest · {}", p.version));
                            self.release_button(ui, p, &offer);
                        } else if saved.as_ref().is_some_and(|s| s != &p.asset.sha256)
                            || entry.as_ref().is_some_and(|(d, _)| d.sha != p.asset.sha256)
                        {
                            if self.offer(p) == Offer::Current {
                                note(
                                    ui,
                                    if self.live().is_some() {
                                        "Latest version installed"
                                    } else {
                                        "Latest version matches saved scan"
                                    },
                                );
                            } else {
                                note(ui, "Release changed");
                            }
                            if ui.button("View latest").clicked() {
                                self.store.detail = Some(id.clone());
                            }
                        } else {
                            self.release_button(ui, p, &offer);
                            if let Offer::Manual(why) = offer {
                                note(ui, why);
                            }
                        }
                    } else {
                        note(ui, "No current catalog entry");
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if saved.is_some() {
                        if !matched {
                            note(ui, "Saved for later");
                        }
                        if ui
                            .small_button("Dismiss")
                            .on_hover_text("Keep the downloaded file and remove the reminder")
                            .clicked()
                        {
                            self.store.data.queue.remove(&id);
                            self.store.save();
                        }
                    }
                    if let Some((entry, file)) = entry {
                        if ui.button("Save As…").clicked()
                            && let Some(dest) = rfd::FileDialog::new()
                                .set_file_name(
                                    std::path::Path::new(&entry.filename)
                                        .file_name()
                                        .unwrap_or_default()
                                        .to_string_lossy(),
                                )
                                .save_file()
                        {
                            self.background(move || {
                                Message::Store(Event::Notice(
                                    match export(file, dest, &entry.sha) {
                                        Ok(()) => "Saved verified file".into(),
                                        Err(e) => format!("Could not export · {e}"),
                                    },
                                ))
                            });
                        } else if ui.button("Delete download").clicked() {
                            match fs::remove_file(file) {
                                Ok(()) => {
                                    self.store.data.downloads.remove(&id);
                                    self.store.save();
                                }
                                Err(e) => self.store.message = e.to_string(),
                            }
                        }
                    }
                });
            });
        }
        if count == 0 {
            note(ui, "Open an app in Discover to save a copy here.");
        }
    }
    fn store_backups(&mut self, ui: &mut Ui) {
        ui.heading("Homebrew backups");
        if !self.orbit_card() && self.can_install() && ui.button("Restore backup…").clicked() {
            self.store.manage = true;
            self.browser.section = 3;
        }
        note(
            ui,
            if self.orbit_card() {
                "To restore an older backup, use Advanced with MTP or a mounted card."
            } else {
                "Choose the original card to restore a backup in Advanced."
            },
        );
        ui.heading("Apps");
        match &self.browser.history {
            Some(Ok(items)) if items.is_empty() => note(ui, "No app backups yet."),
            Some(Ok(items)) => {
                for b in items {
                    ui.label(format!(
                        "{}   ·   {}   ·   {}",
                        b.path,
                        b.version,
                        date(b.date)
                    ));
                }
            }
            Some(Err(e)) => note(ui, e),
            None => {
                ui.spinner();
            }
        }
        ui.heading("Packages");
        for dir in library::package::records() {
            ui.label(
                fs::read_to_string(dir.join("title.txt"))
                    .unwrap_or_else(|_| dir.display().to_string()),
            );
        }
        ui.heading("Settings");
        if let Ok(items) = fs::read_dir(config().with_file_name("Configuration Backups")) {
            for item in items.flatten() {
                ui.label(item.file_name().to_string_lossy());
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disconnected_store() {
        let entries = homebrew::bundled();
        assert_eq!(entries.len(), 146);
        assert_eq!(
            entries
                .iter()
                .map(Package::id)
                .collect::<BTreeSet<_>>()
                .len(),
            146
        );
        let mut store = Store::default();
        let p = entries.iter().find(|p| p.id() == "sphaira").unwrap();
        assert!(store.matches(p, "sphaira"));
        assert!(store.matches(p, &publisher(p).to_lowercase()));
        store.category = 2;
        assert!(!store.matches(p, ""));
        store.category = category(p);
        store.filter = 1;
        assert!(!store.matches(p, ""));
        store.data.stars.insert(p.id().into());
        assert!(store.matches(p, ""));
        assert_eq!(date(1709164800), "Feb 29, 2024");
    }
    #[test]
    fn separate_usb_libraries_with_the_same_pid() {
        let mut data = Saved::default();
        for product in ["Nintendo Switch", "Nintendo Switch 2"] {
            let drive = Drive {
                source: Source::Usb {
                    location: 1,
                    pid: 0x201d,
                    product: product.into(),
                },
                title: "SD Card".into(),
                capacity: 100,
                free: 50,
                writable: true,
                id: 1,
            };
            data.remember(&drive, &[]);
        }
        let saved: Saved = serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap();
        assert_eq!(saved.profiles.len(), 2);
        assert_eq!(saved.profiles[0].generation, Some(Generation::Switch));
        assert_eq!(saved.profiles[1].generation, Some(Generation::Two));
    }
    #[test]
    fn saved_inventory_and_queue() {
        let mut data = Saved::default();
        let mut drive = Drive {
            source: Source::Local("first".into()),
            id: 1,
            title: "SD".into(),
            capacity: 100,
            free: 50,
            writable: true,
        };
        let app = Installed {
            title: "Sample".into(),
            checksum: Some("a".repeat(64)),
            path: "switch/app.nro".into(),
            version: "1.0".into(),
            size: 100,
            icon: None,
        };
        data.remember(&drive, &[app]);
        drive.source = Source::Local("second".into());
        data.remember(&drive, &[]);
        data.queue.insert("sample".into(), "b".repeat(64));
        let saved: Saved = serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap();
        assert_eq!(saved.selected, 1);
        assert_eq!(saved.profiles[0].apps[0].checksum, Some("a".repeat(64)));
        assert_eq!(saved.queue["sample"], "b".repeat(64));
    }
    #[test]
    fn saved_scans_keep_their_own_local_icons() {
        let mut saved = Saved::default();
        let mut drive = Drive {
            source: Source::Local("card-a".into()),
            id: 0,
            title: "SD".into(),
            capacity: 50,
            free: 20,
            writable: true,
        };
        let mut app = Installed {
            title: "Local Test".into(),
            path: "/switch/app.nro".into(),
            version: "1".into(),
            size: 32,
            checksum: None,
            icon: Some([240, 45, 20, 255u8].repeat(72 * 72).into()),
        };
        saved.remember(&drive, std::slice::from_ref(&app));
        drive.source = Source::Local("card-b".into());
        app.icon = Some([15, 83, 240, 255u8].repeat(72 * 72).into());
        saved.remember(&drive, std::slice::from_ref(&app));
        let mut json = serde_json::to_value(&saved).unwrap();
        let decoded: Saved = serde_json::from_value(json.clone()).unwrap();
        let a = &decoded.profiles[0].thumbnails[&app.path];
        let b = &decoded.profiles[1].thumbnails[&app.path];
        assert_ne!(a, b);
        let mut art = art::Art::default();
        let ctx = Context::default();
        let tex_a = art.saved_icon(&ctx, a).unwrap();
        let tex_b = art.saved_icon(&ctx, b).unwrap();
        assert_ne!(tex_a.id(), tex_b.id());
        assert_eq!(tex_a.id(), art.saved_icon(&ctx, a).unwrap().id());
        assert!(art.saved_icon(&ctx, "broken").is_none());
        json["profiles"][0]
            .as_object_mut()
            .unwrap()
            .remove("thumbnails");
        let old: Saved = serde_json::from_value(json).unwrap();
        assert!(old.profiles[0].thumbnails.is_empty());
    }

    #[test]
    fn row_icon_paints_the_thumbnail_or_a_legible_monogram() {
        let ctx = Context::default();
        crate::ui::set_style(&ctx);
        let texture = ctx.load_texture(
            "NRO",
            ColorImage::filled([72, 72], Color32::RED),
            TextureOptions::LINEAR,
        );
        let out = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let r = ui.allocate_exact_size(Vec2::splat(48.), Sense::hover()).0;
                paint_app_icon(ui, r, "Akira", "a", Some(&texture));
                let r = ui.allocate_exact_size(Vec2::splat(48.), Sense::hover()).0;
                paint_app_icon(ui, r, "Local app", "b", None);
            });
        });
        assert!(
            out.shapes
                .iter()
                .any(|c| c.shape.texture_id() == texture.id())
        );
        assert!(
            out.shapes
                .iter()
                .any(|c| matches!(&c.shape,Shape::Text(t) if t.galley.text()=="LO"))
        );
        assert_eq!(initial("..."), "?");
    }

    #[test]
    fn export_checks_digest_before_saving() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("cache");
        let to = dir.path().join("export");
        fs::write(&from, b"sample").unwrap();
        let sha = library::manage::digest(&from).unwrap();
        assert!(export(from.clone(), to.clone(), "bad").is_err());
        assert!(!to.exists());
        export(from.clone(), to.clone(), &sha).unwrap();
        assert!(export(from, to.clone(), &sha).is_err());
        assert_eq!(fs::read(to).unwrap(), b"sample");
    }
}
