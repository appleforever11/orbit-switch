//! Eclipse uses the same authenticated jobs and receiver reservation as the
//! compact browser. Picking a source never copies it without an explicit action.
use super::*;
use crate::library::units;
use std::path::Path;

const GOLD: Color32 = Color32::from_rgb(255, 210, 147);
const DIM: Color32 = Color32::from_rgb(196, 194, 215);
const STROKE: Color32 = Color32::from_rgba_premultiplied(34, 34, 34, 34);
const MAX_ROWS: usize = 10_000;

#[derive(Default)]
pub(super) struct Panes {
    root: PathBuf,
    path: PathBuf,
    entries: Vec<Entry>,
    selected: Option<Pick>,
    worker: Option<thread::JoinHandle<Result<(PathBuf, Vec<Entry>)>>>,
    error: String,
    message: String,
    pub(super) refresh: bool,
    require_refresh: bool,
}
enum Pick {
    Card(String),
    Computer(PathBuf),
}
enum Move {
    Up,
    Refresh,
    ChooseFolder,
    Downloads,
    Open(String),
    Select(String),
}

fn check_dir(path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute() && path.symlink_metadata()?.is_dir() && path.canonicalize()? == path,
        "Local folder changed. Select it again."
    );
    Ok(())
}

fn scan(path: Option<PathBuf>) -> Result<(PathBuf, Vec<Entry>)> {
    let path = match path {
        Some(p) => p,
        None => agent::folder("Downloads")?,
    };
    check_dir(&path)?;
    let mut rows = Vec::new();
    for item in std::fs::read_dir(&path)? {
        let item = item?;
        let Ok(name) = item.file_name().into_string() else {
            continue;
        };
        let kind = item.file_type()?;
        if !(kind.is_file() || kind.is_dir())
            || !crate::library::allowed_name(&name)
            || join("/", &name).is_err()
        {
            continue;
        }
        ensure!(
            rows.len() < MAX_ROWS,
            "Choose a local folder with fewer files."
        );
        let size = if kind.is_dir() {
            0
        } else {
            item.metadata()?.len()
        };
        rows.push(Entry {
            name,
            size,
            dir: kind.is_dir(),
        });
    }
    rows.sort_by_cached_key(|e| (!e.dir, e.name.to_lowercase()));
    Ok((path, rows))
}

impl Panes {
    pub(super) fn starting(&mut self, job: &Job) {
        self.message.clear();
        self.selected = None;
        self.refresh = matches!(job, Job::Get(..));
    }
    pub(super) fn completed(&mut self, result: &Update) {
        self.require_refresh = match result {
            Err(_) => true,
            Ok((_, _, message)) => message.contains(". Refresh failed."),
        };
        if std::mem::take(&mut self.refresh) && !self.path.as_os_str().is_empty() {
            self.read(Some(self.path.clone()), false);
        }
    }
    fn read(&mut self, path: Option<PathBuf>, root: bool) {
        if self.worker.is_some() {
            return;
        }
        self.error.clear();
        self.entries.clear();
        self.selected = None;
        if root {
            self.root.clear();
        }
        self.worker = Some(thread::spawn(move || scan(path)));
    }
    fn poll(&mut self) {
        if self.worker.as_ref().is_some_and(|t| t.is_finished()) {
            match self
                .worker
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Local scan interrupted.")))
            {
                Ok((path, rows)) => {
                    if self.root.as_os_str().is_empty() {
                        self.root = path.clone();
                    }
                    self.path = path;
                    self.entries = rows;
                }
                Err(e) => {
                    self.path.clear();
                    self.error = format!("Unable to open folder · {e}");
                }
            }
        }
    }
}

fn panel(ui: &Ui, r: Rect) {
    ui.painter().rect(
        r,
        19,
        Color32::from_rgba_unmultiplied(25, 23, 43, 211),
        Stroke::new(1_f32, STROKE),
        StrokeKind::Inside,
    );
}
fn action(ui: &Ui, r: Rect, title: &str, sym: &str, enabled: bool) -> bool {
    let response = enabled.then(|| hit(ui, r, title));
    if response.as_ref().is_some_and(Response::hovered) {
        ui.painter()
            .rect_filled(r, 8, Color32::from_white_alpha(18));
    }
    icon(
        ui.painter(),
        r.center(),
        sym,
        17.,
        if enabled {
            INK
        } else {
            DIM.gamma_multiply(0.48)
        },
    );
    response.is_some_and(|v| v.on_hover_text(title).clicked())
}
fn fit(ui: &Ui, text: &str, width: f32, size: f32) -> String {
    let mut value = text.to_owned();
    while !value.is_empty()
        && ui
            .painter()
            .layout_no_wrap(value.clone(), bold(size), INK)
            .size()
            .x
            > width - 12.
    {
        value.pop();
    }
    if value.len() < text.len() {
        value.push('…')
    }
    value
}
fn label(ui: &Ui, r: Rect, text: &str, size: f32, color: Color32, strong: bool) {
    txt(
        ui.painter(),
        r.left_center(),
        Align2::LEFT_CENTER,
        fit(ui, text, r.width(), size),
        size,
        color,
        strong,
    );
}
fn glyph(e: &Entry) -> &'static str {
    if e.dir {
        return "folder";
    }
    match e.name.to_ascii_lowercase().rsplit('.').next() {
        Some("png" | "jpg" | "jpeg" | "bmp") => "file-image",
        Some("nro") => "package",
        Some("mp4" | "mov") => "film",
        Some("txt" | "ini" | "json") => "file-text",
        Some("zip" | "7z") => "file-archive",
        _ => "file",
    }
}
struct Pane<'a> {
    computer: bool,
    path: &'a str,
    rows: &'a [Entry],
    selection: Option<&'a str>,
    up: bool,
    enabled: bool,
    busy: bool,
    error: &'a str,
}
fn show_pane(ui: &mut Ui, r: Rect, v: Pane<'_>) -> Option<Move> {
    panel(ui, r);
    let body = r.shrink(17.);
    let left = body.left();
    let right = body.right();
    let top = body.top();
    let title = if v.computer { "Local files" } else { "microSD" };
    let mut movement = None;
    let p = ui.painter();
    icon(
        p,
        pos2(left + 10., top + 14.),
        if v.computer {
            "monitor"
        } else {
            "memory-stick"
        },
        20.,
        GOLD,
    );
    txt(
        p,
        pos2(left + 29., top + 14.),
        Align2::LEFT_CENTER,
        title,
        17.,
        INK,
        true,
    );
    let y = top - 2.;
    if v.computer {
        if action(
            ui,
            Rect::from_min_size(pos2(right - 137., y), vec2(32., 32.)),
            "Orbit Downloads",
            "download",
            v.enabled,
        ) {
            movement = Some(Move::Downloads);
        }
        if action(
            ui,
            Rect::from_min_size(pos2(right - 102., y), vec2(32., 32.)),
            "Choose local folder",
            "folder-open",
            v.enabled,
        ) {
            movement = Some(Move::ChooseFolder);
        }
    }
    if action(
        ui,
        Rect::from_min_size(pos2(right - 67., y), vec2(32., 32.)),
        &format!("Up in {title}"),
        "arrow-left",
        v.enabled && v.up,
    ) {
        movement = Some(Move::Up);
    }
    if action(
        ui,
        Rect::from_min_size(pos2(right - 32., y), vec2(32., 32.)),
        &format!("Refresh {title}"),
        "refresh-cw",
        v.enabled,
    ) {
        movement = Some(Move::Refresh);
    }
    let path_rect = Rect::from_min_size(pos2(left, top + 35.), vec2(body.width(), 25.));
    let path = v.path;
    label(ui, path_rect, path, 13., GOLD, false);
    ui.interact(path_rect, ui.id().with(("location", title)), Sense::hover())
        .on_hover_text(path);
    let table = Rect::from_min_max(pos2(left, top + 69.), pos2(right, body.bottom() - 24.));
    p.hline(body.x_range(), table.top() - 4., Stroke::new(1_f32, STROKE));
    let mut inner = ui.new_child(
        UiBuilder::new()
            .id_salt(("files", title))
            .max_rect(table)
            .layout(Layout::top_down(Align::Min)),
    );
    inner.set_clip_rect(table.intersect(ui.clip_rect()));
    inner.spacing_mut().item_spacing.y = 1.;
    if !v.error.is_empty() {
        inner.colored_label(CORAL, v.error);
    } else if v.rows.is_empty() {
        inner.add_space(13.);
        inner.horizontal(|ui| {
            if v.busy {
                ui.spinner();
                ui.label("Reading folder…");
            } else {
                ui.label("No items to show");
            }
        });
    } else {
        ScrollArea::vertical()
            .id_salt(("entries", title, path))
            .auto_shrink([false, false])
            .show_rows(&mut inner, 39., v.rows.len(), |ui, range| {
                for i in range {
                    let file = &v.rows[i];
                    let chosen = v.selection == Some(file.name.as_str());
                    let r = ui
                        .allocate_exact_size(vec2(ui.available_width() - 9., 39.), Sense::hover())
                        .0;
                    let valid = v.enabled
                        && crate::library::allowed_name(&file.name)
                        && join("/", &file.name).is_ok();
                    let text = if file.dir {
                        format!("Open {} on {title}", file.name)
                    } else {
                        format!("Select {} on {title}", file.name)
                    };
                    let resp = valid.then(|| hit(ui, r, &text));
                    let p = ui.painter();
                    if chosen || resp.as_ref().is_some_and(Response::hovered) {
                        p.rect_filled(
                            r,
                            8,
                            if chosen {
                                Color32::from_rgba_unmultiplied(250, 182, 94, 32)
                            } else {
                                Color32::from_white_alpha(12)
                            },
                        );
                    }
                    let color = if chosen {
                        GOLD
                    } else if valid {
                        INK
                    } else {
                        DIM.gamma_multiply(0.55)
                    };
                    icon(
                        p,
                        r.left_center() + vec2(15., 0.),
                        glyph(file),
                        17.,
                        if file.dir { GOLD } else { color },
                    );
                    let name = Rect::from_min_max(
                        r.left_top() + vec2(33., 0.),
                        r.right_bottom() - vec2(if file.dir { 30. } else { 102. }, 0.),
                    );
                    label(ui, name, &file.name, 13., color, false);
                    if !file.dir {
                        txt(
                            p,
                            r.right_center() - vec2(28., 0.),
                            Align2::RIGHT_CENTER,
                            units(file.size),
                            11.5,
                            DIM,
                            false,
                        );
                    }
                    icon(
                        p,
                        r.right_center() - vec2(11., 0.),
                        if file.dir {
                            "chevron-right"
                        } else if chosen {
                            "circle-check"
                        } else {
                            "circle"
                        },
                        14.,
                        color,
                    );
                    if resp.is_some_and(|v| v.on_hover_text(text).clicked()) {
                        movement = Some(if file.dir {
                            Move::Open(file.name.clone())
                        } else {
                            Move::Select(file.name.clone())
                        });
                    }
                }
            });
    }
    let count = v.rows.len();
    txt(
        ui.painter(),
        body.left_bottom() - vec2(0., 5.),
        Align2::LEFT_CENTER,
        format!("{count} item{}", if count == 1 { "" } else { "s" }),
        12.,
        DIM,
        false,
    );
    movement
}
fn local_target(parent: &Path, name: &str) -> Result<PathBuf> {
    check_dir(parent)?;
    ensure!(
        crate::library::allowed_name(name) && join("/", name).is_ok(),
        "Invalid file name"
    );
    let file = parent.join(name);
    ensure!(
        !file.try_exists()? && file.symlink_metadata().is_err(),
        "A file with this name already exists. Choose a different folder."
    );
    Ok(file)
}

fn choose_job(path: &str, rows: &[Entry], panes: &Panes) -> Result<Job> {
    ensure!(
        !panes.require_refresh,
        "Refresh the microSD folder before copying."
    );
    match panes.selected.as_ref().context("Select a file")? {
        Pick::Card(name) => {
            ensure!(
                rows.iter().any(|e| !e.dir && &e.name == name),
                "Refresh the microSD folder."
            );
            let from = join(path, name)?;
            let to = local_target(&panes.path, name)?;
            Ok(Job::Get(from, to))
        }
        Pick::Computer(file) => {
            let name = file
                .file_name()
                .and_then(|s| s.to_str())
                .context("Choose a regular file")?;
            ensure!(crate::library::allowed_name(name), "Unsupported filename");
            ensure!(
                !rows.iter().any(|e| e.name.eq_ignore_ascii_case(name)),
                "A matching name exists on the card. Choose a different folder."
            );
            let dest = join(path, name)?;
            Ok(Job::Put(file.to_owned(), dest))
        }
    }
}

impl Browser {
    #[cfg(test)]
    pub(in crate::dockless) fn fixture(queue: bool) -> Self {
        let entry = |name: &str, dir, size| Entry {
            name: name.into(),
            dir,
            size,
        };
        let mut b = Self {
            source: Some(Backend::Desktop("offline".into())),
            open: true,
            path: "/switch".into(),
            rows: vec![
                entry("OrbitStorage", true, 0),
                entry("Tools", true, 0),
                entry("readme.txt", false, 1750),
            ],
            panes: Panes {
                root: "/Local".into(),
                path: "/Local".into(),
                entries: vec![
                    entry("Captures", true, 0),
                    entry("guide.pdf", false, 410100),
                ],
                ..Default::default()
            },
            ..Default::default()
        };
        b.queue.open = queue;
        b.queue.selected.insert("Tools".into());
        b
    }
    pub(in crate::dockless) fn eclipse(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        token: &str,
        transfer: &Value,
    ) {
        self.bind(Backend::Desktop(token.to_owned()));
        let agent = transfer["desktop"] == false;
        self.panes.poll();
        if self.panes.path.as_os_str().is_empty()
            && self.panes.worker.is_none()
            && self.panes.error.is_empty()
        {
            self.panes.read(None, true);
        }
        if (!self.open || self.exchange) && self.task.is_none() && !agent {
            self.open = true;
            self.exchange = false;
            self.path = "/".into();
            self.rows.clear();
            self.folder.clear();
            self.moving = None;
            self.start(self.path.clone(), Job::List);
        }
        let dropped = ui.ctx().input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect::<Vec<_>>()
        });
        if !dropped.is_empty() && self.task.is_none() && !agent {
            self.queue.sources.extend(dropped);
            self.queue.open = true;
        }
        let busy = self.task.is_some();
        let local = self.panes.worker.is_some();
        if busy || local {
            ui.ctx().request_repaint_after(Duration::from_millis(75));
        }
        let ready = !busy && !agent && !local;
        let selected = match &self.panes.selected {
            Some(Pick::Card(s)) => (Some(s.as_str()), None),
            Some(Pick::Computer(f)) if f.parent() == Some(self.panes.path.as_path()) => {
                (None, f.file_name().and_then(|s| s.to_str()))
            }
            _ => (None, None),
        };
        let rb = Rect::from_min_size(rect.left_bottom() - vec2(0., 79.), vec2(rect.width(), 79.));
        let sz = vec2((rect.width() - 18.) * 0.5, rect.height() - 94.);
        let a = Rect::from_min_size(rect.min, sz);
        let b = Rect::from_min_size(rect.right_top() - vec2(sz.x, 0.), sz);
        let mut job = None;
        let left = show_pane(
            ui,
            a,
            Pane {
                computer: false,
                path: if self.path.is_empty() {
                    "/"
                } else {
                    &self.path
                },
                rows: &self.rows,
                selection: selected.0,
                up: self.path != "/",
                enabled: ready,
                busy: busy || agent,
                error: "",
            },
        );
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let shown = if self.panes.path.as_os_str().is_empty() {
            "Downloads".into()
        } else if let Some(relative) = home
            .as_ref()
            .and_then(|h| self.panes.path.strip_prefix(h).ok())
        {
            format!("~/{}", relative.display())
        } else {
            self.panes.path.display().to_string()
        };
        let right = show_pane(
            ui,
            b,
            Pane {
                computer: true,
                path: &shown,
                rows: &self.panes.entries,
                selection: selected.1,
                up: self.panes.path != self.panes.root
                    && self.panes.path.starts_with(&self.panes.root),
                enabled: ready,
                busy: local,
                error: &self.panes.error,
            },
        );
        if let Some(m) = left {
            self.panes.message.clear();
            match m {
                Move::Up => {
                    if let Some((parent, _)) = self.path.rsplit_once('/') {
                        job = Some((
                            if parent.is_empty() {
                                "/".into()
                            } else {
                                parent.to_owned()
                            },
                            Job::List,
                        ));
                    }
                }
                Move::Refresh => job = Some((self.path.clone(), Job::List)),
                Move::Open(name) => match join(&self.path, &name) {
                    Ok(to) => job = Some((to, Job::List)),
                    Err(e) => self.panes.message = e.to_string(),
                },
                Move::Select(name) => {
                    self.status.clear();
                    self.panes.selected = Some(Pick::Card(name));
                }
                _ => {}
            }
        } else if let Some(m) = right {
            self.panes.message.clear();
            match m {
                Move::Up => {
                    if let Some(parent) = self.panes.path.parent()
                        && parent.starts_with(&self.panes.root)
                    {
                        self.panes.read(Some(parent.to_owned()), false);
                    }
                }
                Move::Refresh => self.panes.read(
                    (!self.panes.path.as_os_str().is_empty()).then(|| self.panes.path.clone()),
                    false,
                ),
                Move::Downloads => self.panes.read(None, true),
                Move::ChooseFolder => {
                    if let Some(p) = rfd::FileDialog::new()
                        .set_title("Choose a local folder")
                        .pick_folder()
                    {
                        self.panes.read(Some(p), true);
                    }
                }
                Move::Open(name) => self.panes.read(Some(self.panes.path.join(name)), false),
                Move::Select(name) => {
                    self.status.clear();
                    self.panes.selected = Some(Pick::Computer(self.panes.path.join(name)));
                }
            }
        }
        panel(ui, rb);
        let mut active = area(ui, rb.shrink2(vec2(16., 10.)));
        let chosen = self.panes.selected.as_ref();
        let upload = matches!(chosen, Some(Pick::Computer(_)));
        let enabled = ready
            && !self.panes.require_refresh
            && chosen.is_some()
            && (upload || !self.panes.path.as_os_str().is_empty());
        let mut status = if agent {
            format!(
                "{} · {}",
                transfer["actor"].as_str().unwrap_or("Agent"),
                transfer["op"]
                    .as_str()
                    .unwrap_or("file transfer")
                    .replace('_', " ")
            )
        } else if !self.panes.message.is_empty() {
            self.panes.message.clone()
        } else if !self.status.is_empty() {
            self.status.clone()
        } else {
            match chosen {
                Some(Pick::Card(name)) => format!("microSD → Local files · {name}"),
                Some(Pick::Computer(file)) => format!(
                    "Local files → microSD · {}",
                    file.file_name().unwrap_or_default().to_string_lossy()
                ),
                None => "Select a file to copy".into(),
            }
        };
        let progress = if agent {
            transfer["bytes"][0]
                .as_u64()
                .zip(transfer["bytes"][1].as_u64())
        } else if busy {
            *self.progress.lock().unwrap()
        } else {
            None
        };
        if busy
            && let Some((done, total)) = progress
            && let Some(start) = self.started
        {
            let rate = done as f64 / start.elapsed().as_secs_f64().max(0.1);
            if rate > 0. {
                status = format!(
                    "{status}  ·  {:.1} MB/s  ·  {:.0} s left",
                    rate / 1e6,
                    total.saturating_sub(done) as f64 / rate
                );
            }
        }
        let width = active.available_width();
        let margin = if busy || agent { 0. } else { 306. };
        let info = Rect::from_min_size(active.min_rect().min, vec2(width - margin, 54.));
        let p = active.painter();
        icon(
            p,
            info.left_center() + vec2(12., 0.),
            "arrow-left-right",
            19.,
            GOLD,
        );
        let tx = info.left() + 34.;
        let w = info.width() - 44.;
        let text = Rect::from_min_size(pos2(tx, info.top() + 4.), vec2(w, 24.));
        label(&active, text, &status, 13., INK, true);
        active
            .interact(info, active.id().with("copy-detail"), Sense::hover())
            .on_hover_text(&status);
        if let Some((done, total)) = progress.filter(|(_, total)| *total > 0) {
            let fraction = (done as f32 / total as f32).clamp(0., 1.);
            let meter = Rect::from_min_size(pos2(tx, info.bottom() - 15.), vec2(w - 184., 5.));
            p.rect_filled(meter, 3, Color32::from_white_alpha(35));
            p.rect_filled(
                Rect::from_min_size(meter.min, vec2(meter.width() * fraction, 5.)),
                3,
                GOLD,
            );
            txt(
                p,
                pos2(info.right() - 7., meter.center().y),
                Align2::RIGHT_CENTER,
                format!(
                    "{:.0}% · {} / {}",
                    fraction * 100.,
                    units(done),
                    units(total)
                ),
                12.,
                DIM,
                false,
            );
        } else {
            label(
                &active,
                Rect::from_min_size(pos2(tx, info.bottom() - 24.), vec2(w, 23.)),
                if agent {
                    "File actions resume after the current transfer."
                } else if busy {
                    "Working on the connected microSD…"
                } else if self.panes.require_refresh {
                    "Refresh the microSD folder to enable copies."
                } else {
                    "New files only · Existing files stay in place."
                },
                12.,
                DIM,
                false,
            );
        }
        if !busy && !agent {
            let controls =
                Rect::from_min_size(pos2(info.right(), info.top() + 9.), vec2(margin, 38.));
            let mut actions = area(&mut active, controls);
            actions.horizontal(|ui| {
                if ui
                    .add_enabled(ready, egui::Button::new("Queue…").min_size(vec2(129., 36.)))
                    .on_hover_text("Choose files and folders, verify or retry transfers")
                    .clicked()
                {
                    self.queue.open = true;
                }
                let title = if upload {
                    "Upload to microSD"
                } else {
                    "Download"
                };
                if ui
                    .add_enabled(
                        enabled,
                        egui::Button::new(RichText::new(title).font(bold(13.)).color(BG))
                            .min_size(vec2(159., 36.))
                            .fill(GOLD),
                    )
                    .clicked()
                {
                    match choose_job(&self.path, &self.rows, &self.panes) {
                        Ok(work) => job = Some((self.path.clone(), work)),
                        Err(e) => self.panes.message = e.to_string(),
                    }
                }
            });
        }
        if busy
            && self.queue.state.lock().unwrap().running
            && !self.queue.open
            && action(
                ui,
                Rect::from_min_size(rb.right_top() + vec2(-118., 8.), vec2(104., 30.)),
                "Queue",
                "folder",
                true,
            )
        {
            self.queue.open = true;
        }
        if self.queue.sheet(
            ui.ctx(),
            &self.path,
            &self.panes.path,
            &self.rows,
            &self.progress,
            ready,
        ) {
            self.started = Some(Instant::now());
            self.launch_batch(token);
        }
        if let Some((folder, work)) = job {
            self.start(folder, work);
        }
    }
}
fn area(ui: &mut Ui, rect: Rect) -> Ui {
    let mut body = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    body.set_clip_rect(ui.clip_rect().intersect(rect));
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn sample(name: &str) -> Entry {
        Entry {
            name: name.into(),
            dir: false,
            size: 42,
        }
    }

    #[test]
    fn local_list_filters_hidden_private_and_link_targets() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        std::fs::create_dir(root.join("Folder"))?;
        for file in ["sample.txt", ".private", "prod.keys"] {
            std::fs::write(root.join(file), b"x")?;
        }
        symlink(root.join("Folder"), root.join("alias"))?;
        symlink(root.join("sample.txt"), root.join("other.txt"))?;
        let (path, entries) = scan(Some(root.clone()))?;
        assert_eq!(path, root);
        assert_eq!(entries.len(), 2);
        assert!(entries[0].dir);
        assert_eq!(entries[1].name, "sample.txt");
        assert!(scan(Some(root.join("alias"))).is_err());
        Ok(())
    }

    #[test]
    fn copy_requires_selection_and_never_targets_existing_names() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let mut panes = Panes {
            path: root.clone(),
            ..Default::default()
        };
        let rows = [sample("sample.txt")];
        assert!(choose_job("/switch", &rows, &panes).is_err());
        panes.selected = Some(Pick::Card("sample.txt".into()));
        assert!(choose_job("/switch", &[], &panes).is_err());
        let Job::Get(from, to) = choose_job("/switch", &rows, &panes)? else {
            bail!("Expected download")
        };
        assert_eq!(from, "/switch/sample.txt");
        assert_eq!(to, root.join("sample.txt"));
        std::fs::write(&to, b"existing")?;
        assert!(choose_job("/switch", &rows, &panes).is_err());
        assert_eq!(std::fs::read(&to)?, b"existing");
        panes.selected = Some(Pick::Computer(to.clone()));
        assert!(choose_job("/switch", &[sample("SAMPLE.TXT")], &panes).is_err());
        let Job::Put(file, target) = choose_job("/switch", &[], &panes)? else {
            bail!("Expected upload")
        };
        assert_eq!(file, to);
        assert_eq!(target, "/switch/sample.txt");
        panes.completed(&Err(anyhow::anyhow!("Connection interrupted")));
        assert!(choose_job("/switch", &[], &panes).is_err());
        panes.completed(&Ok(("/switch".into(), vec![], String::new())));
        assert!(choose_job("/switch", &[], &panes).is_ok());
        panes.starting(&Job::List);
        assert!(panes.selected.is_none());
        for invalid in ["../escape", "missing/link", ".hidden", "save.keys"] {
            assert!(local_target(&root, invalid).is_err());
        }
        symlink(root.join("missing"), root.join("dangling"))?;
        assert!(local_target(&root, "dangling").is_err());
        Ok(())
    }
    #[test]
    fn file_panes_fit_compact_and_wide_without_automatic_copy() {
        let ctx = egui::Context::default();
        crate::ui::set_style(&ctx);
        let mut browser = Browser {
            source: Some(Backend::Desktop("fixture".into())),
            open: true,
            path: "/switch".into(),
            rows: vec![sample("demo.nro")],
            panes: Panes {
                path: "/sample".into(),
                root: "/sample".into(),
                entries: vec![sample("local.txt")],
                ..Default::default()
            },
            ..Default::default()
        };
        for width in [876., 1212.] {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width + 24., 450.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let r = Rect::from_min_size(ui.max_rect().min, vec2(width, 400.));
                        browser.eclipse(ui, r, "fixture", &Value::Null);
                    });
                },
            );
            let labels = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::epaint::Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            for title in [
                "microSD",
                "Local files",
                "demo.nro",
                "local.txt",
                "Download",
            ] {
                assert!(
                    labels.contains(&title),
                    "Missing {title} at {width}: {labels:?}"
                );
            }
            assert!(browser.task.is_none() && browser.panes.selected.is_none());
        }
    }
}
