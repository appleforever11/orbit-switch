use super::*;
#[derive(serde::Serialize)]
pub(super) struct Item {
    pub app: u64,
    pub title: u64,
    pub bytes: u64,
    pub version: usize,
    pub kind: u8,
    pub flags: u8,
    pub parts: u16,
    pub name: String,
}
#[derive(serde::Serialize)]
pub(super) struct Library {
    pub items: Vec<Item>,
    #[serde(skip)]
    pub art: std::collections::HashMap<u64, ColorImage>,
    pub status: [usize; 4],
}
impl Library {
    pub(super) fn decode(header: &[u8], data: &[u8]) -> Result<Self> {
        ensure!(
            data.len() <= 4096 * 128 && data.len().is_multiple_of(128),
            "Invalid title table"
        );
        let mut items = Vec::new();
        let mut sum = 0u64;
        for row in data.as_chunks::<128>().0 {
            let kind = row[28];
            ensure!(matches!(kind, 0x80..=0x84 | 0xf0), "Invalid package type");
            let bytes = size(row, 16);
            sum = sum.checked_add(bytes).context("Title totals overflow")?;
            let name =
                String::from_utf8_lossy(row[32..].split(|&b| b == 0).next().unwrap_or_default())
                    .replace(char::is_control, " ")
                    .trim()
                    .to_string();
            items.push(Item {
                app: size(row, 0),
                title: size(row, 8),
                bytes,
                version: word(row, 24),
                kind,
                flags: row[29],
                parts: u16::from_le_bytes([row[30], row[31]]),
                name,
            });
        }
        Ok(Self {
            items,
            art: Default::default(),
            status: [
                word(header, 96),
                word(header, 100),
                word(header, 104),
                word(header, 108),
            ],
        })
    }
}

#[derive(Default)]
pub(super) struct Browser {
    page: usize,
    textures: std::collections::HashMap<u64, TextureHandle>,
    query: String,
    sort: usize,
    selected: Option<u64>,
}
struct Game<'a> {
    id: u64,
    name: String,
    sizes: [u64; 3],
    entries: Vec<&'a Item>,
}
impl Game<'_> {
    fn total(&self) -> u64 {
        self.sizes.iter().sum()
    }
}
impl Item {
    fn column(&self) -> usize {
        match self.kind {
            0x80 => 0,
            0x81 | 0x83 => 1,
            _ => 2,
        }
    }
    fn label(&self) -> &'static str {
        match self.kind {
            0x80 => "Base game",
            0x81 => "Update",
            0x82 => "DLC",
            0x83 => "Delta",
            0x84 => "DLC update",
            _ => "NSP",
        }
    }
}
impl Library {
    fn games(&self) -> Vec<Game<'_>> {
        let mut games = std::collections::BTreeMap::new();
        for t in self.items.iter().filter(|t| t.kind != 0xf0) {
            let game = games.entry(t.app).or_insert_with(|| Game {
                id: t.app,
                name: String::new(),
                sizes: [0; 3],
                entries: vec![],
            });
            if game.name.is_empty() {
                game.name = t.name.clone();
            }
            game.sizes[t.column()] += t.bytes;
            game.entries.push(t);
        }
        games
            .into_values()
            .map(|mut g| {
                if g.name.is_empty() {
                    // Older helpers skip compressed NACP names. Always prefer the console.
                    g.name = match g.id {
                        0x010015100B514000 => "Super Mario Bros. Wonder".into(),
                        0x010034D02340E000 => "Pokémon LeafGreen Version".into(),
                        0x0100554023408000 => "Pokémon FireRed Version".into(),
                        0x01007EF00011E000 => "The Legend of Zelda: Breath of the Wild".into(),
                        _ => format!("Title {:016X}", g.id),
                    };
                }
                g.entries.sort_by_key(|t| (t.column(), t.title, t.version));
                g
            })
            .collect()
    }
}
fn amount(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.2} GB", n as f64 / 1e9)
    } else if n >= 1_000_000 {
        format!("{:.2} MB", n as f64 / 1e6)
    } else if n >= 1000 {
        format!("{:.1} KB", n as f64 / 1e3)
    } else {
        format!("{n} B")
    }
}

const COLORS: [Color32; 3] = [SKY, Color32::from_rgb(189, 156, 255), OK];
fn measure(ui: &mut Ui, n: u64, color: Color32) {
    let text = if n == 0 { "—".into() } else { amount(n) };
    ui.colored_label(if n == 0 { MUTED } else { color }, text)
        .on_hover_text(format!("{n} bytes"));
}
impl Browser {
    pub(super) fn open(lib: Option<&Library>) -> Self {
        Self {
            page: usize::from(lib.is_some_and(|l| l.items.iter().any(|i| i.kind != 0xf0))),
            ..Default::default()
        }
    }
    pub(super) fn show(&mut self, ui: &mut Ui, lib: &Library) -> bool {
        let mut games = lib.games();
        let exports: Vec<_> = lib.items.iter().filter(|t| t.kind == 0xf0).collect();
        ui.horizontal_wrapped(|ui| {
            Frame::new()
                .corner_radius(18)
                .fill(Color32::from_black_alpha(54))
                .stroke(Stroke::new(1_f32, Color32::from_white_alpha(25)))
                .inner_margin(3)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.;
                    ui.visuals_mut().selection.bg_fill = Color32::from_white_alpha(46);
                    ui.selectable_value(&mut self.page, 0, "Storage map");
                    ui.selectable_value(&mut self.page, 1, format!("Games ({})", games.len()));
                    ui.selectable_value(
                        &mut self.page,
                        2,
                        format!("NSP exports ({})", exports.len()),
                    );
                });
            if self.page == 1 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !self.query.is_empty() && image_button(ui, "x", "Clear search") {
                        self.query.clear();
                    }
                    Frame::new()
                        .fill(Color32::from_black_alpha(56))
                        .corner_radius(18)
                        .stroke(Stroke::new(1_f32, Color32::from_white_alpha(32)))
                        .inner_margin(Margin::symmetric(12, 6))
                        .show(ui, |ui| {
                            let width = ui.available_width().clamp(120., 250.);
                            ui.add(
                                TextEdit::singleline(&mut self.query)
                                    .frame(false)
                                    .hint_text("Search games or title IDs")
                                    .desired_width(width),
                            );
                            let (r, _) = ui.allocate_exact_size(vec2(16., 18.), Sense::hover());
                            icon(ui.painter(), r.center(), "search", 15., MUTED);
                        });
                });
            }
        });
        ui.add_space(7.);
        if self.page == 0 {
            return false;
        }
        if self.page == 2 {
            ui.heading(format!(
                "nxdt_rw_poc / nsp   ·   {}",
                amount(exports.iter().map(|t| t.bytes).sum())
            ));
            note(
                ui,
                "Exported packages on the card. These are counted separately from installed software.",
            );
            for t in exports {
                ui.add_space(5.);
                ui.horizontal_wrapped(|ui| {
                    measure(ui, t.bytes, SKY);
                    ui.label(&t.name);
                });
                ui.separator();
            }
            return true;
        }
        let mut totals = [0; 3];
        for g in &games {
            for (i, v) in g.sizes.iter().enumerate() {
                totals[i] += v;
            }
        }
        let sum = totals.iter().sum::<u64>();
        let (summary, _) = ui.allocate_exact_size(vec2(ui.available_width(), 80.), Sense::hover());
        let p = ui.painter();
        p.rect_filled(summary, 18, Color32::from_white_alpha(14));
        p.rect_stroke(
            summary,
            18,
            Stroke::new(1_f32, Color32::from_white_alpha(28)),
            StrokeKind::Inside,
        );
        let inner = summary.shrink2(vec2(18., 10.));
        for (i, (label, n, color)) in [
            ("Active microSD", sum, INK),
            ("Base games", totals[0], COLORS[0]),
            ("Updates", totals[1], COLORS[1]),
            ("DLC", totals[2], COLORS[2]),
        ]
        .into_iter()
        .enumerate()
        {
            let x = inner.left() + inner.width() * i as f32 / 4.;
            txt(
                p,
                pos2(x, inner.top()),
                Align2::LEFT_TOP,
                label,
                12.,
                MUTED,
                false,
            );
            txt(
                p,
                pos2(x, inner.top() + 17.),
                Align2::LEFT_TOP,
                amount(n),
                20.,
                color,
                true,
            );
        }
        let mut x = inner.left();
        for (i, n) in totals.iter().enumerate() {
            let w = (inner.width() * (*n as f64 / sum.max(1) as f64) as f32).min(inner.right() - x);
            if w > 0. {
                p.rect_filled(
                    Rect::from_min_size(pos2(x, inner.bottom() - 5.), vec2(w, 5.)),
                    2,
                    COLORS[i],
                );
            }
            x += w;
        }
        ui.interact(summary, ui.id().with("storage_summary"), Sense::hover())
            .on_hover_text(format!(
                "{} bytes in the running system’s SD database. {} console icons.",
                sum,
                lib.art.len()
            ));
        let [rc, missing, shared, ns] = lib.status;
        if rc != 0 || missing > 0 || ns != 0 {
            ui.colored_label(CORAL,format!("Partial catalog · {missing} unavailable parts · Content {rc:#x} · Names {ns:#x}"));
        }
        if shared > 0 {
            note(ui, format!("{shared} shared references were counted once."));
        }
        let q = self.query.trim().to_lowercase();
        games.retain(|g| {
            g.name.to_lowercase().contains(&q)
                || format!("{:016x}", g.id).contains(&q)
                || g.entries
                    .iter()
                    .any(|t| format!("{:016x}", t.title).contains(&q))
        });
        games.sort_by_cached_key(|g| {
            (
                std::cmp::Reverse(match self.sort {
                    0 => g.total(),
                    1 => 0,
                    i => g.sizes[i - 2],
                }),
                g.name.to_lowercase(),
            )
        });
        if games.is_empty() {
            note(ui, "No matching games in this snapshot.");
            return true;
        }
        let width = ui.available_width();
        let col = (width * 0.138).clamp(78., 126.);
        let (head, _) = ui.allocate_exact_size(vec2(width, 27.), Sense::hover());
        let right = head.right() - 36.;
        let tx = head.left() + 79.;
        let end = right - 4. * col + 6.;
        for (idx, label, slot) in [
            (1, "Game", 4),
            (2, "Base game", 3),
            (3, "Updates", 2),
            (4, "DLC", 1),
            (0, "Total", 0),
        ] {
            let x = if idx == 1 {
                tx
            } else {
                right - slot as f32 * col
            };
            let r = Rect::from_min_max(
                pos2(if idx == 1 { tx } else { x - col + 4. }, head.top()),
                pos2(if idx == 1 { end } else { x }, head.bottom()),
            );
            let response = hit(ui, r, label);
            if response.clicked() {
                self.sort = idx;
            }
            let label = if idx == 1 {
                format!("{} games", games.len())
            } else {
                label.into()
            };
            let text = if idx == self.sort {
                format!("{label}  {}", if idx == 1 { "↑" } else { "↓" })
            } else {
                label
            };
            txt(
                ui.painter(),
                pos2(x, head.center().y),
                if idx == 1 {
                    Align2::LEFT_CENTER
                } else {
                    Align2::RIGHT_CENTER
                },
                text,
                12.,
                if response.hovered() || idx == self.sort {
                    INK
                } else {
                    MUTED
                },
                true,
            );
        }
        for g in games {
            ui.push_id(g.id, |ui| {
                let selected = self.selected == Some(g.id);
                let (r, _) = ui.allocate_exact_size(vec2(width, 68.), Sense::hover());
                let response = hit(ui, r, &g.name).on_hover_text(format!(
                    "{} · {:016X} · {} bytes",
                    g.name,
                    g.id,
                    g.total()
                ));
                if response.clicked() {
                    self.selected = if selected { None } else { Some(g.id) };
                }
                if ui.is_rect_visible(r) {
                    let p = ui.painter();
                    p.rect_filled(
                        r,
                        16,
                        if selected {
                            Color32::from_rgba_unmultiplied(91, 170, 255, 48)
                        } else {
                            Color32::from_white_alpha(if response.hovered() { 29 } else { 12 })
                        },
                    );
                    p.rect_stroke(
                        r,
                        16,
                        Stroke::new(
                            1_f32,
                            Color32::from_white_alpha(if selected { 70 } else { 19 }),
                        ),
                        StrokeKind::Inside,
                    );
                    let mid = r.center().y;
                    let art = Rect::from_center_size(pos2(r.left() + 37., mid), vec2(50., 50.));
                    if let Some(pixels) = lib.art.get(&g.id) {
                        let tex = self.textures.entry(g.id).or_insert_with(|| {
                            ui.ctx().load_texture(
                                format!("Game {:x}", g.id),
                                pixels.clone(),
                                TextureOptions::LINEAR,
                            )
                        });
                        egui::Image::new(&*tex).corner_radius(10).paint_at(ui, art);
                    } else {
                        p.rect_filled(art, 10, Color32::from_white_alpha(23));
                        txt(
                            p,
                            art.center(),
                            Align2::CENTER_CENTER,
                            g.name.chars().next().unwrap_or('?'),
                            21.,
                            MUTED,
                            true,
                        );
                    }
                    let avail = (end - tx).max(45.);
                    let mut job =
                        egui::text::LayoutJob::simple_singleline(g.name.clone(), bold(14.5), INK);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(avail);
                    let galley = p.layout_job(job);
                    p.galley(pos2(tx, mid - 15.), galley, INK);
                    let mut x = tx;
                    let bar = avail.min(185.);
                    for (i, n) in g.sizes.iter().enumerate() {
                        let w = bar * (*n as f64 / g.total().max(1) as f64) as f32;
                        if w > 0. {
                            p.rect_filled(
                                Rect::from_min_size(pos2(x, mid + 11.), vec2(w, 3.)),
                                2,
                                COLORS[i],
                            );
                        }
                        x += w;
                    }
                    for (i, n) in g.sizes.iter().copied().chain([g.total()]).enumerate() {
                        txt(
                            p,
                            pos2(right - (3 - i) as f32 * col, mid),
                            Align2::RIGHT_CENTER,
                            if n == 0 { "—".into() } else { amount(n) },
                            if width < 800. { 12. } else { 14. },
                            if n == 0 {
                                Color32::from_white_alpha(92)
                            } else if i == 3 {
                                INK
                            } else {
                                MUTED
                            },
                            i == 3,
                        );
                    }
                    icon(
                        p,
                        pos2(r.right() - 17., mid),
                        if selected {
                            "chevron-down"
                        } else {
                            "chevron-right"
                        },
                        15.,
                        MUTED,
                    );
                }
                if selected {
                    Frame::new()
                        .fill(Color32::from_black_alpha(36))
                        .corner_radius(14)
                        .inner_margin(14)
                        .show(ui, |ui| {
                            ui.set_width(width - 28.);
                            ui.strong(&g.name);
                            note(
                                ui,
                                format!(
                                    "Application {:016X}  ·  {} entries",
                                    g.id,
                                    g.entries.len()
                                ),
                            );
                            for t in g.entries {
                                ui.horizontal_wrapped(|ui| {
                                    ui.colored_label(COLORS[t.column()], t.label());
                                    ui.monospace(format!("{:016X}", t.title));
                                    ui.label(format!("v{}", t.version));
                                    measure(ui, t.bytes, INK);
                                    if t.flags & 1 != 0 {
                                        ui.colored_label(CORAL, "Incomplete");
                                    }
                                    if t.flags & 2 != 0 {
                                        ui.label("Shared files counted once");
                                    }
                                });
                            }
                        });
                }
            });
        }
        true
    }
}

#[test]
fn groups_sd_components_without_exports() {
    let mut data = [0u8; 512];
    for (i, row) in data.as_chunks_mut::<128>().0.iter_mut().enumerate() {
        row[..8].copy_from_slice(&0x01007EF00011E000u64.to_le_bytes());
        row[28] = [0x80, 0x81, 0x82, 0xf0][i];
        row[16..24].copy_from_slice(&(1u64 << (32 + i)).to_le_bytes());
    }
    let lib = Library::decode(&[0; 128], &data).unwrap();
    let games = lib.games();
    assert_eq!(games.len(), 1);
    assert!(games[0].name.ends_with("Breath of the Wild"));
    assert_eq!(games[0].sizes, [1 << 32, 1 << 33, 1 << 34]);
    assert!(Library::decode(&[0; 128], &data[..511]).is_err());
}
