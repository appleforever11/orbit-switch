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
fn initial(p: &Package) -> String {
    p.title
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(2)
        .collect::<String>()
        .to_uppercase()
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
        let queue = self.store.data.queue.len();
        let pending = self.browser.waiting.is_some() || self.browser.verification.is_some();
        if !self.browser.busy && !pending {
            self.store.reviewing = None;
        }
        if pending {
            ui.label("Review changes");
            return;
        }
        let mut selected = None;
        ui.spacing_mut().item_spacing.x = 3.;
        let available = ui.available_width() - 44.;
        ui.allocate_ui_with_layout(
            vec2(available, 32.),
            Layout::left_to_right(Align::Center).with_main_wrap(true),
            |ui| {
                for (tab, label) in [
                    (Page::Discover, "Discover"),
                    (Page::Library, "Library"),
                    (Page::Updates, "Updates"),
                    (Page::Downloads, "Downloads"),
                    (Page::Backups, "Backups"),
                ] {
                    let label = if tab == Page::Downloads && queue > 0 {
                        format!("{label}  {queue}")
                    } else {
                        label.to_owned()
                    };
                    if pill(ui, &label, self.store.page == tab && !self.store.manage) {
                        selected = Some(tab);
                    }
                }
                if pill(ui, "Manage", self.store.manage) {
                    self.store.manage = true;
                    self.store.reviewing = None;
                    self.browser.section = 0;
                    if !self.browser.busy && !self.browser.drives.is_empty() {
                        self.load_panel();
                    }
                }
            },
        );
        if let Some(tab) = selected {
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
    fn live(&self) -> Option<&Listing> {
        let list = self.browser.listing.as_ref()?;
        let drive = self.browser.drives.get(self.browser.active)?;
        (list.drive.source == drive.source && list.drive.id == drive.id && list.installed.is_some())
            .then_some(list)
    }
    pub(super) fn can_install(&self) -> bool {
        !self.browser.busy
            && self.live().is_some_and(|list| {
                list.drive.writable
                    && match &list.drive.source {
                        Source::Local(_) => self.prefs.model == Generation::Two,
                        Source::Usb { product, .. } => {
                            product.contains("Switch 2") && list.drive.is_sd()
                        }
                    }
            })
    }
    fn installed(&self) -> &[Installed] {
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
    pub(crate) fn store_page(&mut self, ui: &mut Ui) {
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
                note(ui, brief(&self.store.message, 125));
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
        if self.store.prompt
            && self.store.page != Page::Downloads
            && ui
                .button("Card detected · Review queued downloads")
                .clicked()
        {
            self.store.page = Page::Downloads;
            self.store.detail = None;
            self.store.prompt = false;
        }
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
        let radius = (rect.width() * 0.23) as u8;
        if let Some(handle) = self.artwork(&p.asset.icon, false) {
            Image::new(&handle).corner_radius(radius).paint_at(ui, rect);
        } else {
            let c = [
                0x4666bc, 0x16867c, 0xb45177, 0x8359ba, 0x3069a0, 0xb4603d, 0x35768b,
            ][p.id().bytes().map(usize::from).sum::<usize>() % 7];
            ui.painter().rect_filled(
                rect,
                radius,
                Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8),
            );
            txt(
                ui.painter(),
                rect.center(),
                Align2::CENTER_CENTER,
                initial(p),
                rect.width() * 0.35,
                INK,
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
        let action = Rect::from_center_size(pos2(r.right() - 33., r.center().y), vec2(61., 28.));
        let body = Rect::from_min_max(r.min, pos2(action.left() - 3., r.bottom()));
        let pressed = hit(ui, body, &format!("View {} {}", p.title, p.id()));
        let get = hit(ui, action, &format!("Get {}", p.id()));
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
        let queued = self.store.data.queue.contains_key(p.id());
        let installed = self.installed().iter().any(|a| p.matches(a));
        let label = if queued {
            "Queued"
        } else if installed {
            "Library"
        } else if p.cached() {
            "Saved"
        } else if !p.downloadable() {
            "View"
        } else {
            "Get"
        };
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
        if get.clicked() && label == "Get" {
            self.download(p, false);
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
                ui.horizontal_wrapped(|ui| {
                    if p.downloadable() {
                        if primary(
                            ui,
                            if p.cached() {
                                "Verify download"
                            } else {
                                "Get on Mac"
                            },
                        ) {
                            self.download(p, false);
                        }
                        if let Some(hash) = self.store.data.queue.get(p.id()) {
                            if hash != &p.asset.sha256 {
                                if ui.button("Replace queued version").clicked() {
                                    self.download(p, true);
                                }
                            } else if ui.button("Remove from queue").clicked() {
                                self.store.data.queue.remove(p.id());
                                self.store.save();
                            }
                        } else if p.available() && ui.button("Queue for install").clicked() {
                            self.download(p, true);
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
        if p.available() {
            if self.can_install() {
                if primary(ui, "Review on connected card…") {
                    self.review_store(p);
                }
            } else {
                note(
                    ui,
                    "Connect a writable Switch 2 microSD to review installation. Queued apps wait for your approval.",
                );
            }
        }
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
        ui.heading(if updates { "Updates" } else { "My Library" });
        if live {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "Connected · {}",
                    self.live().unwrap().drive.source.label()
                ));
                if ui.button("Manage files…").clicked() {
                    self.store.manage = true;
                    self.browser.section = if updates { 2 } else { 0 };
                }
                if !self.browser.busy && ui.button("Scan again").clicked() {
                    self.load_panel();
                }
            });
        } else {
            let d = &mut self.store.data;
            if d.profiles.is_empty() {
                note(
                    ui,
                    "Connect your Switch or open a microSD in Manage to save your first library.",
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
                    "Saved {} · Results reflect the last scan. Reconnect to verify changes.",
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
                            name: format!("{} copy", p.name),
                            key: String::new(),
                            date: p.date,
                            apps: p.apps.clone(),
                        });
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
        if updates && !self.browser.fetching && ui.button("Refresh releases").clicked() {
            self.refresh_store();
        }
        let mut count = 0;
        for app in self.installed().to_vec() {
            let candidate = packages
                .iter()
                .find(|p| p.executable_sha256.is_some() && p.executable_sha256 == app.checksum)
                .or_else(|| packages.iter().find(|p| p.matches(&app)));
            let status = candidate.map_or("Local app", |p| p.status(&app));
            if updates && (candidate.is_none() || status == "Up to date") {
                continue;
            }
            count += 1;
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if let Some(p) = candidate {
                    let r = ui.allocate_exact_size(vec2(44., 44.), Sense::hover()).0;
                    self.app_icon(ui, p, r);
                    if ui.link(p.title).clicked() {
                        self.store.detail = Some(p.id().into());
                    }
                    ui.label(format!("{}  →  {}   ·   {status}", app.version, p.version));
                } else {
                    ui.strong(&app.title);
                    ui.label(&app.version);
                }
            });
            note(ui, app.path);
        }
        if count == 0 {
            note(
                ui,
                if updates {
                    "No matching releases to review."
                } else {
                    "No apps in this scan."
                },
            );
        }
    }
    fn downloads(&mut self, ui: &mut Ui, packages: &[Package]) {
        self.store.prompt = false;
        ui.heading("Install queue");
        note(
            ui,
            "Review each installation on a connected card. Orbit checks the file again before writing.",
        );
        if self.store.data.queue.is_empty() {
            note(
                ui,
                "Choose Queue for install on an app page to save it here.",
            );
        }
        for (id, hash) in self.store.data.queue.clone() {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if let Some(p) = packages.iter().find(|p| p.id() == id) {
                    if ui.link(p.title).clicked() {
                        self.store.detail = Some(id.clone());
                    }
                    if hash != p.asset.sha256 {
                        ui.colored_label(CORAL, "Release changed · Open app to review");
                    } else if !p.cached() {
                        if ui.button("Download").clicked() {
                            self.download(p, false);
                        }
                    } else if !p.available() {
                        ui.label("Manual review required");
                    } else if self.can_install() {
                        if primary(ui, "Review & install…") {
                            self.review_store(p);
                        }
                    } else {
                        note(ui, "On Mac · Waiting for card");
                    }
                } else {
                    ui.label(&id);
                }
                if ui.button("Remove").clicked() {
                    self.store.data.queue.remove(&id);
                    self.store.waiting.retain(|p| p.id() != id);
                    self.store.save();
                }
            });
        }
        ui.add_space(18.);
        ui.heading("On This Mac");
        let mut count = 0;
        for (id, entry) in self.store.data.downloads.clone() {
            let Some(file) = entry.file() else { continue };
            count += 1;
            ui.horizontal_wrapped(|ui| {
                if ui.link(&entry.title).clicked() {
                    self.store.detail = Some(id.clone());
                }
                note(ui, format!("{} · {}", entry.version, entry.filename));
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
                    let sha = entry.sha.clone();
                    self.background(move || {
                        Message::Store(Event::Notice(match export(file.clone(), dest, &sha) {
                            Ok(()) => "Saved verified file".into(),
                            Err(e) => format!("Could not export · {e}"),
                        }))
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
            });
            ui.separator();
        }
        if count == 0 {
            note(ui, "Downloads appear here after verification.");
        }
    }
    fn store_backups(&mut self, ui: &mut Ui) {
        ui.heading("Backups on This Mac");
        if self.can_install() && ui.button("Manage and restore…").clicked() {
            self.store.manage = true;
            self.browser.section = 3;
        }
        note(
            ui,
            "Restore from Manage after connecting the matching card.",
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
