#[cfg(target_os = "macos")]
mod dockless;
#[cfg(target_os = "macos")]
mod orbit_mcp;
mod colors;
mod decals;
#[cfg(target_os = "macos")]
mod finder;
mod glass;
mod homebrew;
mod icons;
mod library;
mod link;
mod model;
mod mount;
mod package_ui;
mod panels;
mod render;
mod service;
mod storage_ui;
mod store;
mod support;
mod transfer;
mod ui;
#[cfg(target_os = "macos")]
mod updater;
use crate::{
    library::{Drive, Listing, Output, Progress, Source, Task},
    model::Generation,
    render::{DEFAULT_COLORS, Rgb, Studio, View},
    ui::*,
};
use eframe::egui::{self, *};
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::AtomicBool,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};
use support::Event as Diagnostic;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Panel {
    Welcome,
    Privacy,
    Support,
    About,
    Model,
    Transfer,
    Storage,
    Album,
    Apps,
    Backups,
    Scene,
    Colors,
    Studio,
    Link,
}
impl Panel {
    fn name(self) -> &'static str {
        match self {
            Self::About => "About Orbit",
            Self::Privacy => "Usage privacy",
            Self::Welcome => "Getting started",
            Self::Support => "Help & feedback",
            Self::Model => "Choose a console",
            Self::Storage => "Storage & maintenance",
            Self::Transfer => "File transfer",
            Self::Album => "Captures",
            Self::Apps => "Homebrew",
            Self::Backups => "Save backups",
            Self::Scene => "Release notes",
            Self::Colors => "Joy-Con colors",
            Self::Studio => "Studio controls",
            Self::Link => "Connect a console",
        }
    }
    fn uses_files(self) -> bool {
        matches!(
            self,
            Self::Storage | Self::Transfer | Self::Album | Self::Apps | Self::Backups
        )
    }
}
#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(default)]
struct Settings {
    finder_intro: bool,
    folders: Vec<PathBuf>,
    notifications: bool,
    daily: bool,
    checked: u64,
    model: Generation,
    colors: [[Rgb; 2]; 2],
    lighting: u8,
    display: bool,
    lid: bool,
    #[serde(default)]
    names: [String; 2],
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            finder_intro: false,
            folders: vec![],
            notifications: false,
            daily: false,
            checked: 0,
            model: Generation::Two,
            colors: DEFAULT_COLORS,
            lighting: 3,
            display: true,
            lid: false,
            names: Default::default(),
        }
    }
}
#[cfg(test)]
fn config() -> PathBuf {
    static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| tempfile::tempdir().unwrap().keep())
        .join("prefs.json")
}
#[cfg(not(test))]
fn config() -> PathBuf {
    #[cfg(target_os = "macos")]
    let base = std::env::home_dir()
        .unwrap_or_default()
        .join("Library/Application Support/Orbit Switch");
    #[cfg(not(target_os = "macos"))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(".config"))
        .join("orbit-switch");
    base.join("prefs.json")
}
impl Settings {
    fn load() -> Self {
        fs::read(config())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    fn save(&self) -> anyhow::Result<()> {
        let path = config();
        let folder = path.parent().unwrap();
        fs::create_dir_all(folder)?;
        let file = tempfile::NamedTempFile::new_in(folder)?;
        serde_json::to_writer(&file, self)?;
        file.persist(path)?;
        Ok(())
    }
}

enum Message {
    Store(store::Event),
    #[cfg(target_os = "macos")]
    Finder(finder::Status),
    Archive(String, String, Result<String, String>),
    SavedArchive(String),
    Backups(Result<Vec<library::manage::Snapshot>, String>),
    Catalog(Result<Vec<homebrew::Package>, String>),
    Cached(Result<Vec<homebrew::Package>, String>),
    Report(bool),
    Devices(Result<Vec<Source>, String>),
    Mounted(Result<mount::Mount, String>),
    Done(Result<Output, String>, Option<library::FinderLease>),
    Progress(String),
    Wallpaper(Result<image::RgbaImage, String>),
    Sample(Result<[Rgb; 2], String>),
    Release(usize, Result<String, String>),
}
struct Verification {
    rows: Vec<String>,
    verified: usize,
    retained: usize,
    problem: Option<String>,
    destination: String,
}
#[derive(Default)]
struct Browser {
    storage: storage_ui::View,
    discover_filter: u8,
    confirm_clear: bool,
    worker: Option<thread::JoinHandle<()>>,
    close_blocked: bool,
    verification: Option<Verification>,
    needs_check: bool,
    icons: std::collections::HashMap<String, TextureHandle>,
    active_job: Option<(Drive, Task)>,
    retry: Option<(Drive, Task)>,
    failed_probe: Option<Source>,
    history: Option<Result<Vec<library::manage::Snapshot>, String>>,
    catalog: Option<Result<Vec<homebrew::Package>, String>>,
    fetching: bool,
    section: usize,
    mount: Option<mount::Mount>,
    mounting: bool,
    mount_error: String,
    ejected: bool,
    sources: Vec<Source>,
    drives: Vec<Drive>,
    active: usize,
    listing: Option<Listing>,
    query: String,
    busy: bool,
    can_stop: bool,
    status: String,
    stop: Arc<AtomicBool>,
    waiting: Option<(Task, String)>,
    recent: Vec<String>,
    loading: bool,
    dirty: bool,
}

struct App {
    #[cfg(target_os = "macos")]
    dockless: dockless::PanelState,
    store: store::Store,
    #[cfg(target_os = "macos")]
    finder: finder::Setup,
    support: support::Support,
    #[cfg(target_os = "macos")]
    updater: Option<updater::Updater>,
    material: glass::Material,
    logo: TextureHandle,
    studio: Studio,
    prefs: Settings,
    ui_ctx: Context,
    tx: Sender<Message>,
    rx: Receiver<Message>,
    incoming: Receiver<Option<link::Reading>>,
    live: Option<link::Reading>,
    browser: Browser,
    panel: Option<Panel>,
    welcome_pending: bool,
    tick: Instant,
    angle: f32,
    tilt: f32,
    zoom: f32,
    apart: bool,
    gap: f32,
    full: bool,
    sample: Option<[Rgb; 2]>,
    notice: String,
    releases: Vec<String>,
    shot: Option<PathBuf>,
    capture_frame: u32,
    #[cfg(target_os = "macos")]
    mount_checked: Instant,
    frames: u32,
}
impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = cc.egui_ctx.clone();
        ui::set_style(&ctx);
        let (tx, rx) = mpsc::channel();
        let shot = std::env::var_os("ORBIT_CAPTURE").map(PathBuf::from);
        // Documentation captures must never enumerate a user's media.
        let offline = shot.is_some() && std::env::var_os("ORBIT_LIVE_CAPTURE").is_none();
        if !offline {
            let (events, ctx2) = (tx.clone(), ctx.clone());
            thread::spawn(move || {
                let mut prev = None;
                loop {
                    let current = library::poll_sources().map_err(|e| e.to_string());
                    if prev.as_ref() != Some(&current) {
                        prev = Some(current.clone());
                        if events.send(Message::Devices(current)).is_err() {
                            break;
                        }
                        ctx2.request_repaint();
                    }
                    thread::sleep(Duration::from_secs(3));
                }
            });
        }
        let mark = image::load_from_memory(include_bytes!("../assets/Orbit-192.png"))
            .expect("bundled Orbit mark")
            .to_rgba8();
        let logo = ctx.load_texture(
            "Orbit",
            ColorImage::from_rgba_unmultiplied(
                [mark.width() as usize, mark.height() as usize],
                &mark,
            ),
            TextureOptions::LINEAR,
        );
        let mut prefs = if shot.is_some() {
            Settings::default()
        } else {
            Settings::load()
        };
        let view = std::env::var("ORBIT_VIEW").unwrap_or_default();
        if view == "classic" {
            prefs.model = Generation::Switch;
        }
        if view == "reference" || view == "rear" {
            prefs.display = false;
            prefs.lid = true;
        }
        if view == "twilight" {
            prefs.lighting = 0;
        }
        if view == "silver" {
            prefs.lighting = 2;
        }
        if view == "lagoon" {
            prefs.lighting = 1;
        }
        let mut app = Self {
            store: if shot.is_some() {
                Default::default()
            } else {
                store::Store::load()
            },
            #[cfg(target_os = "macos")]
            finder: Default::default(),
            support: support::Support::new(shot.is_some()),
            #[cfg(target_os = "macos")]
            updater: if shot.is_none() {
                updater::Updater::start()
            } else {
                None
            },
            material: glass::Material::new(cc, shot.is_none()),
            logo,
            studio: Studio::new(cc.wgpu_render_state.clone().expect("GPU render state")),
            prefs,
            incoming: if offline {
                mpsc::channel().1
            } else {
                link::monitor(ctx.clone())
            },
            live: None,
            ui_ctx: ctx,
            tx,
            rx,
            #[cfg(target_os = "macos")]
            dockless: Default::default(),
            browser: Browser::default(),
            panel: None,
            welcome_pending: false,
            tick: Instant::now(),
            angle: match view.as_str() {
                "rear" => 3.04,
                "side" => 1.58,
                "three" => 2.54,
                "reference" => 0.,
                "classic" => 0.31,
                _ => -0.39,
            },
            tilt: if view == "reference" { 0.145 } else { -0.045 },
            zoom: 1.,
            apart: false,
            gap: 0.,
            full: false,
            sample: None,
            notice: String::new(),
            releases: vec![String::new(); panels::PROJECTS.len()],
            shot,
            capture_frame: std::env::var("ORBIT_CAPTURE_FRAME")
                .ok()
                .and_then(|n| n.parse().ok())
                .unwrap_or(38_u32)
                .clamp(5, 600),
            #[cfg(target_os = "macos")]
            mount_checked: Instant::now(),
            frames: 0,
        };
        match view.as_str() {
            "about" => app.open(Panel::About),
            "welcome" => app.open(Panel::Welcome),
            "connection" => app.open(Panel::Link),
            "privacy" => app.open(Panel::Privacy),
            "support" => app.open(Panel::Support),
            "detached" => {
                app.apart = true;
                app.gap = 28.;
            }
            "storage" => app.open(Panel::Storage),
            "files" => app.open(Panel::Transfer),
            "homebrew" => app.open(Panel::Apps),
            "store-detail" if app.shot.is_some() => {
                app.open(Panel::Apps);
                app.store.detail = Some("sphaira".into());
            }
            "updates" if app.shot.is_some() && !offline => {
                app.open(Panel::Apps);
                app.browser.section = 2;
                app.store.manage = true;
                app.browser.fetching = true;
                app.background(|| Message::Catalog(homebrew::catalog().map_err(|e| e.to_string())));
            }
            "studio" => app.open(Panel::Studio),
            "colors" => app.open(Panel::Colors),
            "scene" => app.open(Panel::Scene),
            _ => {}
        }
        if offline
            && view == "storage"
            && let Some(root) = std::env::var_os("ORBIT_STORAGE_FIXTURE")
        {
            app.connect(Source::Local(root.into()));
        }
        if app.shot.is_none() && app.support.consent.is_none() {
            app.welcome_pending = true;
            app.open(Panel::Privacy);
        }
        app
    }
    fn background(&self, f: impl FnOnce() -> Message + Send + 'static) {
        let tx = self.tx.clone();
        let ctx = self.ui_ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
    }
    fn start(&mut self, source: Source, drive: Option<Drive>, task: Task) {
        if self.browser.busy {
            return;
        }
        self.store.applying(&task);
        if matches!(task, Task::Probe) {
            self.browser.failed_probe = Some(source.clone());
        }
        if matches!(
            task,
            Task::Queue(_) | Task::Export(..) | Task::Manage(..) | Task::Install(_)
        ) {
            self.browser.active_job = drive.clone().map(|d| (d, task.clone()));
            if matches!(task, Task::Queue(_) | Task::Export(..)) {
                self.browser.retry = None;
            }
        }
        self.support.event(Diagnostic::Begin(match task {
            Task::Package(_) => "Package management started",
            Task::Storage(_) => "Storage diagnostics started",
            Task::Manage(..) => "Homebrew management started",
            Task::Inventory(_) => "Directory read started",
            Task::Probe => "Storage connection started",
            Task::List(_) => "Directory read started",
            Task::Export(..) => "Export started",
            Task::Queue(_) | Task::Upload(..) => "Upload started",
            Task::Install(_) => "Homebrew copy started",
            Task::CreateDir(..) => "Folder creation started",
        }));
        self.browser.busy = true;
        self.browser.can_stop = matches!(
            task,
            Task::Package(_)
                | Task::Storage(_)
                | Task::Queue(_)
                | Task::Manage(..)
                | Task::Inventory(_)
                | Task::Export(..)
                | Task::Upload(..)
                | Task::Install(_)
        );
        self.browser.status = match task {
            Task::Package(_) => "Preparing files…",
            Task::Storage(_) => "Checking storage…",
            Task::Manage(..) => "Preparing homebrew changes…",
            Task::Inventory(_) => "Scanning homebrew…",
            Task::Probe => "Connecting…",
            Task::List(_) => "Reading folder…",
            Task::Export(..) => "Preparing copy…",
            _ => "Sending and verifying…",
        }
        .into();
        self.browser.stop = Arc::new(AtomicBool::new(false));
        let stop = self.browser.stop.clone();
        let tx = self.tx.clone();
        let ctx = self.ui_ctx.clone();
        self.browser.worker = Some(thread::spawn(move || {
            let notify = |s: String| {
                let _ = tx.send(Message::Progress(s));
                ctx.request_repaint();
            };
            let progress = Progress {
                cancel: &stop,
                update: &notify,
            };
            // Keep the same USB interface from discovery through Finder startup.
            let mut lease = None;
            let result = (|| {
                if matches!(task, Task::Probe) {
                    lease = library::FinderLease::acquire(&source)?;
                }
                library::perform(source, drive, task, &progress)
            })()
            .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Message::Done(result, lease));
            ctx.request_repaint();
        }));
    }
    fn run(&mut self, mut task: Task) {
        if let Task::Inventory(packages) = &mut task
            && let Some(Ok(catalog)) = &mut self.browser.catalog
        {
            for pkg in catalog.iter_mut() {
                pkg.recall_archive();
            }
            packages.clone_from(catalog);
            self.browser.needs_check = false;
        }
        if let Some(d) = self.browser.drives.get(self.browser.active).cloned() {
            self.start(d.source.clone(), Some(d), task);
        }
    }
    fn connect(&mut self, source: Source) {
        if self.browser.busy || self.browser.mounting {
            return;
        }
        if let Some(mounted) = &self.browser.mount
            && mounted.drive.source == source
        {
            self.browser.drives = vec![mounted.drive.clone()];
            self.browser.active = 0;
            self.load_panel();
            return;
        }
        self.browser.storage = Default::default();
        self.browser.listing = None;
        self.browser.drives.clear();
        self.browser.active = 0;
        self.start(source, None, Task::Probe);
    }
    fn mount_card(&mut self, drive: Drive, lease: Option<library::FinderLease>) {
        if self.browser.mounting || self.browser.mount.is_some() || self.shot.is_some() {
            return;
        }
        self.browser.ejected = false;
        self.browser.mount_error.clear();
        self.browser.mounting = true;
        self.background(move || {
            Message::Mounted(mount::Mount::with_lease(drive, lease).map_err(|e| format!("{e:#}")))
        });
    }
    fn load_panel(&mut self) {
        self.browser.listing = None;
        if self.panel == Some(Panel::Storage) {
            self.browser.storage = Default::default();
            if self.shot.is_some()
                && std::env::var_os("ORBIT_LIVE_CAPTURE").is_none()
                && std::env::var_os("ORBIT_STORAGE_FIXTURE").is_some()
            {
                if let Some(from) = std::env::var_os("ORBIT_MIGRATION_FIXTURE") {
                    self.run(Task::Package(library::package::Job::Migration(from.into())));
                } else {
                    self.run(Task::Storage(library::storage::Request::Scan(true)));
                }
            }
            return;
        }
        if self.panel == Some(Panel::Apps) {
            self.run(Task::Inventory(vec![]))
        } else {
            self.run(Task::List(vec![]))
        }
    }
    fn finish_privacy(&mut self) {
        if std::mem::take(&mut self.welcome_pending) {
            self.open(Panel::Welcome);
        } else {
            self.panel = None;
        }
    }
    fn open(&mut self, p: Panel) {
        self.support.opening(p);
        self.panel = Some(p);
        if p == Panel::Apps {
            self.open_store();
        }
        self.notice.clear();
        self.browser.query.clear();
        self.browser.waiting = None;
        if p.uses_files() {
            if self.browser.busy {
                self.browser.dirty = true;
                return;
            }
            if self.browser.drives.is_empty() {
                if self.browser.sources.len() == 1 {
                    self.connect(self.browser.sources[0].clone());
                }
            } else {
                self.load_panel();
            }
        }
    }
    fn process(&mut self) {
        while let Ok(read) = self.incoming.try_recv() {
            if let Some(r) = read {
                self.prefs.model = r.model;
            }
            if self.live.is_some() != read.is_some() {
                self.support.event(Diagnostic::Link(read.is_some()));
            }
            self.live = read;
        }
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Message::Store(event) => self.store_event(event),
                #[cfg(target_os = "macos")]
                Message::Finder(status) => self.finder_result(status),
                Message::Report(accepted) => self.support.finished(accepted),
                Message::Devices(Ok(list)) => {
                    self.support.event(Diagnostic::Discovery(true));
                    let old = std::mem::replace(&mut self.browser.sources, list);
                    if self
                        .browser
                        .mount
                        .as_ref()
                        .is_some_and(|m| !self.browser.sources.contains(&m.drive.source))
                    {
                        let previous = self.browser.mount.take();
                        thread::spawn(move || drop(previous));
                    }
                    if !self
                        .browser
                        .sources
                        .iter()
                        .any(|s| matches!(s, Source::Usb { .. }))
                    {
                        self.browser.ejected = false;
                        self.browser.mount_error.clear();
                    }
                    if let Some(d) = self.browser.drives.first()
                        && old.contains(&d.source)
                        && !self.browser.sources.contains(&d.source)
                    {
                        self.browser
                            .stop
                            .store(true, std::sync::atomic::Ordering::Relaxed);
                        self.browser.drives.clear();
                        self.browser.listing = None;
                        self.browser.waiting = None;
                        self.browser.status = "Storage was disconnected.".into();
                    }
                    if self.shot.is_none()
                        && self.browser.sources.len() == 1
                        && let Source::Usb { product, .. } = &self.browser.sources[0]
                    {
                        if product.contains("Switch 2") {
                            self.prefs.model = Generation::Two;
                        } else if product == "Nintendo Switch" {
                            self.prefs.model = Generation::Switch;
                        }
                    }
                    // Auto-mount only an unambiguous Nintendo USB device, never
                    // a local directory or a volume inferred from its size.
                    let mut devices = self
                        .browser
                        .sources
                        .iter()
                        .filter(|s| matches!(s, Source::Usb { .. }));
                    if let Some(source) = devices.next().cloned()
                        && devices.next().is_none()
                        && self.shot.is_none()
                        && !self.browser.busy
                        && self.browser.drives.is_empty()
                    {
                        self.connect(source);
                    } else if self.panel.is_some_and(Panel::uses_files)
                        && self.browser.drives.is_empty()
                        && self.browser.sources.len() == 1
                    {
                        self.connect(self.browser.sources[0].clone());
                    }
                }
                Message::Devices(Err(e)) => {
                    self.support.event(Diagnostic::Discovery(false));
                    self.browser.status = e;
                }
                Message::Mounted(result) => {
                    self.support.event(Diagnostic::Mount(result.is_ok()));
                    self.browser.mounting = false;
                    match result {
                        Ok(volume) if self.browser.sources.contains(&volume.drive.source) => {
                            self.browser.mount = Some(volume);
                        }
                        Ok(volume) => {
                            thread::spawn(move || drop(volume));
                        }
                        Err(e) => self.browser.mount_error = e,
                    }
                }
                Message::Backups(result) => self.browser.history = Some(result),
                Message::SavedArchive(message) => {
                    self.browser.fetching = false;
                    self.notice = message;
                }
                Message::Archive(sha, member, result) => {
                    self.browser.fetching = false;
                    match result {
                        Ok(sum) => {
                            if let Some(Ok(catalog)) = &mut self.browser.catalog {
                                for pkg in catalog
                                    .iter_mut()
                                    .filter(|p| p.asset.sha256 == sha && p.member() == member)
                                {
                                    pkg.executable_sha256 = Some(sum.clone());
                                }
                                self.notice = "Archive checksum verified.".into();
                                self.browser.needs_check = true;
                            }
                        }
                        Err(err) => self.notice = err,
                    }
                }
                Message::Cached(result) => {
                    self.browser.fetching = false;
                    match result {
                        Ok(items) => self.store.cached = Some(items),
                        Err(err) => self.notice = err,
                    }
                }
                Message::Catalog(result) => {
                    self.store.cached = None;
                    self.browser.fetching = false;
                    if let Ok(entries) = &result
                        && self.prefs.daily
                    {
                        let count = self
                            .browser
                            .listing
                            .as_ref()
                            .and_then(|l| l.installed.as_ref())
                            .map_or(0, |apps| {
                                apps.iter()
                                    .filter(|a| {
                                        entries.iter().any(|p| {
                                            p.enabled()
                                                && p.matches(a)
                                                && p.identity(&a.title)
                                                && p.newer(a)
                                        })
                                    })
                                    .count()
                            });
                        if count > 0 {
                            self.notice =
                                format!("{count} possible homebrew updates. Review in Homebrew.");
                            #[cfg(target_os = "macos")]
                            if self.prefs.notifications {
                                thread::spawn(|| {
                                    let _=std::process::Command::new("/usr/bin/osascript").args(["-e",r#"display notification "Homebrew updates available" with title "Orbit""#]).status();
                                });
                            }
                        }
                    }
                    match result {
                        Ok(entries) => {
                            let entries = homebrew::merge(entries);
                            if self.shot.is_none() {
                                self.store.catalog_seen(&entries);
                            }
                            self.store.status = "Catalog refreshed".into();
                            self.browser.needs_check = true;
                            self.browser.catalog = Some(Ok(entries));
                        }
                        Err(err) => {
                            self.store.status = "Offline catalog".into();
                            self.store.message = format!("Refresh unavailable · {err}");
                            if self.browser.catalog.as_ref().is_none_or(Result::is_err) {
                                self.browser.catalog = Some(Ok(homebrew::browsing_catalog()));
                            }
                        }
                    }
                }
                Message::Progress(s) => self.browser.status = s,
                Message::Done(result, lease) => {
                    self.store.installed(matches!(
                        &result,
                        Ok(Output::Saved(_) | Output::StorageResult(_))
                    ));
                    self.support.event(Diagnostic::Complete(result.is_ok()));
                    self.browser.worker.take();
                    if self.browser.close_blocked {
                        self.notice.clear();
                        self.browser.close_blocked = false;
                    }
                    self.browser.busy = false;
                    self.browser.status.clear();
                    let reload = std::mem::take(&mut self.browser.dirty);
                    if let Some((drive, mut task)) = self.browser.active_job.take() {
                        if let Task::Manage(changes, keep, count) = &task
                            && changes.iter().all(|c| {
                                !matches!(
                                    c.action,
                                    library::manage::Action::Backup
                                        | library::manage::Action::Remove
                                )
                            })
                        {
                            let verified = count.load(std::sync::atomic::Ordering::Acquire);
                            let rows = changes
                                .iter()
                                .map(|c| {
                                    let before = c
                                        .current
                                        .as_ref()
                                        .map(|a| {
                                            if a.version.is_empty() {
                                                "Unknown"
                                            } else {
                                                a.version.as_str()
                                            }
                                        })
                                        .unwrap_or("New");
                                    match &c.action {
                                        library::manage::Action::Release(pkg) => {
                                            format!("{}   {before} → {}", pkg.title, pkg.version)
                                        }
                                        library::manage::Action::Restore(s) => {
                                            format!("{}   {before} → {}", s.path, s.version)
                                        }
                                        _ => c.label(),
                                    }
                                })
                                .collect();
                            self.browser.verification = Some(Verification {
                                rows,
                                verified,
                                retained: if *keep {
                                    changes
                                        .iter()
                                        .take(verified)
                                        .filter(|c| c.current.is_some())
                                        .count()
                                } else {
                                    0
                                },
                                problem: result.as_ref().err().cloned(),
                                destination: drive.source.label(),
                            });
                        }
                        if let Err(err) = &result {
                            self.browser.recent.insert(0, format!("Incomplete · {err}"));
                            self.browser.recent.truncate(20);
                            if let Task::Queue(batch) = &mut task {
                                batch.retry = true;
                                batch
                                    .pause
                                    .store(false, std::sync::atomic::Ordering::Relaxed);
                            }
                            if matches!(task, Task::Queue(_) | Task::Export(..)) {
                                self.browser.retry = Some((drive, task));
                            } else if matches!(task, Task::Manage(..)) {
                                self.refresh_backups();
                            }
                        }
                        if self.prefs.notifications {
                            let success = result.is_ok();
                            thread::spawn(move || {
                                #[cfg(target_os="macos")]
                                let _=std::process::Command::new("/usr/bin/osascript").arg("-e").arg(if success{r#"display notification "Operation complete" with title "Orbit""#}else{r#"display notification "Check transfer history" with title "Orbit""#}).status();
                                #[cfg(target_os = "linux")]
                                let _ = std::process::Command::new("notify-send")
                                    .args([
                                        "Orbit",
                                        if success {
                                            "Operation complete"
                                        } else {
                                            "Check transfer history"
                                        },
                                    ])
                                    .status();
                            });
                        }
                    }
                    match result {
                        Ok(Output::Review(plan)) => {
                            if !reload && matches!(self.panel, Some(Panel::Apps | Panel::Storage)) {
                                let label = plan.label.clone();
                                self.browser.waiting = Some((
                                    Task::Package(library::package::Job::Apply(plan)),
                                    label,
                                ));
                            }
                        }
                        Ok(Output::Storage(d, r)) => {
                            if self
                                .browser
                                .drives
                                .get(self.browser.active)
                                .is_some_and(|old| old.source == d.source && old.id == d.id)
                            {
                                self.browser.drives[self.browser.active] = d;
                                self.browser.storage.set(*r);
                            }
                            if reload {
                                self.load_panel();
                            }
                        }
                        Ok(Output::StorageResult(msg)) => {
                            if msg.starts_with("Moved ") {
                                self.browser.storage = Default::default();
                            }
                            self.browser.storage.message = msg;
                            self.browser.storage.selected.clear();
                            if reload {
                                self.load_panel();
                            }
                        }
                        Ok(Output::Ejected) => {
                            self.browser.storage = Default::default();
                            self.browser.drives.clear();
                            self.browser.listing = None;
                            self.notice = "Volume ejected.".into();
                        }
                        Ok(Output::Drives(mut v)) => {
                            self.browser.failed_probe = None;
                            v.sort_by_key(|drive| !drive.is_sd());
                            self.browser.active = 0;
                            if let Some(sd) = v.first()
                                && sd.is_sd()
                                && matches!(sd.source, Source::Usb { .. })
                                && self.browser.sources.contains(&sd.source)
                                && !self.browser.ejected
                            {
                                self.mount_card(sd.clone(), lease);
                            }
                            if v.iter().any(|d| d.is_sd() && d.writable) && self.store.has_queue() {
                                self.store.connected();
                                self.notice =
                                    "Queued homebrew ready for review · Open Homebrew".into();
                            }
                            self.browser.drives = v;
                            if self.browser.drives.is_empty() {
                                self.browser.status =
                                    "No accessible storage. Check the console's USB mode.".into();
                            } else if self.panel.is_some_and(Panel::uses_files) {
                                self.load_panel();
                            }
                        }
                        Ok(Output::Folder(listing)) => {
                            if reload {
                                self.load_panel();
                                continue;
                            }
                            if self.panel == Some(Panel::Album)
                                && (listing.path.is_empty() || listing.path == ["Nintendo"])
                            {
                                let name = if listing.path.is_empty() {
                                    "Nintendo"
                                } else {
                                    "Album"
                                };
                                if let Some(n) = listing
                                    .entries
                                    .iter()
                                    .find(|n| n.folder && n.name.eq_ignore_ascii_case(name))
                                {
                                    let mut path = listing.path.clone();
                                    path.push(n.name.clone());
                                    self.run(Task::List(path));
                                    continue;
                                }
                            }
                            if let Some(d) = self.browser.drives.get_mut(self.browser.active) {
                                *d = listing.drive.clone();
                            }
                            if self.browser.drives.is_empty() {
                                continue;
                            }
                            self.browser.icons.clear();
                            if let Some(apps) = &listing.installed {
                                if self.shot.is_none() {
                                    self.store.remember(&listing.drive, apps);
                                }
                                for app in apps {
                                    if let Some(pixels) = &app.icon {
                                        let image =
                                            ColorImage::from_rgba_unmultiplied([72, 72], pixels);
                                        self.browser.icons.insert(
                                            app.path.clone(),
                                            self.ui_ctx.load_texture(
                                                "nro",
                                                image,
                                                TextureOptions::LINEAR,
                                            ),
                                        );
                                    }
                                }
                            }
                            self.browser.listing = Some(listing);
                            self.browser.query.clear();
                        }
                        Ok(Output::Saved(s)) => {
                            if self.panel == Some(Panel::Storage) {
                                self.browser.storage = Default::default();
                                self.browser.storage.message = s.clone();
                            }
                            self.browser.recent.insert(0, s);
                            self.browser.recent.truncate(20);
                            if self.panel == Some(Panel::Apps) {
                                self.refresh_backups();
                                self.run(Task::Inventory(vec![]));
                            } else if reload {
                                self.load_panel();
                            } else if let Some(list) = &self.browser.listing {
                                self.run(Task::List(list.path.clone()));
                            }
                        }
                        Err(e) => self.browser.status = e,
                    }
                }
                Message::Wallpaper(r) => {
                    self.browser.loading = false;
                    match r {
                        Ok(img) => {
                            self.studio.wallpaper(Some(img));
                            self.prefs.display = true;
                            self.notice = "Wallpaper applied for this session.".into();
                        }
                        Err(e) => self.notice = e,
                    }
                }
                Message::Sample(r) => {
                    self.browser.loading = false;
                    match r {
                        Ok(pair) => {
                            self.sample = Some(pair);
                            self.notice.clear();
                        }
                        Err(e) => self.notice = e,
                    }
                }
                Message::Release(i, v) => {
                    self.releases[i] = v.unwrap_or_else(|_| "Unavailable".into())
                }
            }
        }
        if self.browser.needs_check
            && !self.browser.busy
            && self.panel == Some(Panel::Apps)
            && !self.browser.drives.is_empty()
            && self.browser.waiting.is_none()
        {
            self.run(Task::Inventory(vec![]));
        }
    }
    fn reset(&mut self) {
        self.angle = 0.;
        self.tilt = 0.145;
        self.zoom = 1.;
        self.apart = false;
    }
    fn active_live(&self) -> Option<link::Reading> {
        self.live.filter(|l| l.model == self.prefs.model)
    }
    fn active_colors(&self) -> [Rgb; 2] {
        if self.prefs.model == Generation::Switch
            && let Some(c) = self.active_live().and_then(|l| l.colors)
        {
            return c;
        }
        self.prefs.colors[self.prefs.model.index()]
    }
    fn sidebar(&mut self, ui: &mut Ui, side: Rect) {
        let p = ui.painter();
        let width = side.width();
        let x = side.left() + 15.;
        let mark_center = pos2(x + 19., side.top() + 24.);
        let about = hit(
            ui,
            Rect::from_min_size(side.min, vec2(140., 52.)),
            "About Orbit",
        )
        .on_hover_text("About Orbit");
        p.image(
            self.logo.id(),
            Rect::from_center_size(mark_center, Vec2::splat(54.)),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        txt(
            p,
            mark_center + vec2(34., 0.),
            Align2::LEFT_CENTER,
            "Orbit",
            26.,
            INK,
            true,
        );
        let help = hit(
            ui,
            Rect::from_center_size(pos2(side.right() - 63., mark_center.y), Vec2::splat(36.)),
            "Help & feedback",
        )
        .on_hover_text("Help & feedback · F1");
        if help.hovered() {
            p.circle_filled(help.rect.center(), 18., CARD);
        }
        icon(
            p,
            help.rect.center(),
            "info",
            20.,
            if help.hovered() { INK } else { MUTED },
        );
        let setup = hit(
            ui,
            Rect::from_center_size(pos2(side.right() - 23., mark_center.y), Vec2::splat(39.)),
            "Studio settings",
        )
        .on_hover_text("Studio controls");
        if setup.hovered() {
            p.circle_filled(setup.rect.center(), 19., CARD);
        }
        icon(
            p,
            setup.rect.center(),
            "settings",
            20.,
            if setup.hovered() { INK } else { MUTED },
        );
        let y = side.top() + (side.height() * 0.096).clamp(59., 82.);
        let model = self.prefs.model;
        let title = &self.prefs.names[model.index()];
        let t = if title.is_empty() {
            model.title()
        } else {
            title
        };
        let heading = hit(
            ui,
            Rect::from_min_size(pos2(x, y), vec2(width - 14., 43.)),
            "Choose console",
        );
        let mut size = if width < 272. { 21.0 } else { 24.0 };
        while size > 12. && p.layout_no_wrap(t.to_owned(), bold(size), INK).size().x > width - 47. {
            size -= 1.;
        }
        let bound = txt(p, pos2(x, y + 19.), Align2::LEFT_CENTER, t, size, INK, true);
        icon(
            p,
            pos2((bound.right() + 21.).min(side.right() - 6.), y + 19.),
            "chevron-down",
            21.,
            MUTED,
        );
        let online = self
            .browser
            .sources
            .iter()
            .any(|s| matches!(s, Source::Usb { .. }));
        let live = self.active_live();
        let (text, col) = if let Some(r) = live {
            (
                if let Some(pct) = r.battery {
                    format!("{pct}%    ·    Orbit Link")
                } else {
                    "Orbit Link connected".into()
                },
                OK,
            )
        } else if matches!(
            self.browser
                .drives
                .get(self.browser.active)
                .map(|d| &d.source),
            Some(Source::Local(_))
        ) {
            ("Local folder or card".into(), OK)
        } else if self.browser.status.contains("USB is busy") {
            ("USB busy · Retry".into(), Color32::LIGHT_YELLOW)
        } else if self.browser.mount.is_some() {
            (format!("microSD in {}", mount::MANAGER), OK)
        } else if online && self.browser.drives.is_empty() {
            ("USB detected · Check mode".into(), SKY)
        } else if online {
            ("USB storage connected".into(), OK)
        } else if !self.browser.sources.is_empty() {
            ("SD card mounted".into(), OK)
        } else {
            ("Gallery mode".into(), MUTED)
        };
        let mut label_x = x + 18.;
        if let Some(pct) = live.and_then(|l| l.battery) {
            p.rect_stroke(
                Rect::from_min_size(pos2(x, y + 48.), vec2(28., 13.)),
                3,
                Stroke::new(1.3_f32, MUTED),
                StrokeKind::Inside,
            );
            p.rect_filled(
                Rect::from_min_size(pos2(x + 29., y + 52.), vec2(2., 5.)),
                1,
                MUTED,
            );
            p.rect_filled(
                Rect::from_min_size(pos2(x + 2., y + 50.), vec2(24. * pct as f32 / 100., 9.)),
                2,
                col,
            );
            label_x = x + 40.;
        } else {
            p.circle_filled(pos2(x + 5., y + 54.), 4., col);
        }
        txt(
            p,
            pos2(label_x, y + 54.),
            Align2::LEFT_CENTER,
            &text,
            14.,
            MUTED,
            true,
        );
        if text == "USB busy · Retry"
            && let Some(source) = self.browser.failed_probe.clone()
            && hit(
                ui,
                Rect::from_min_size(pos2(x, y + 43.), vec2(width - 14., 24.)),
                "Retry USB connection",
            )
            .clicked()
        {
            self.connect(source);
        }
        let top = side.top() + (side.height() * 0.236).clamp(146., 198.);
        let step = ((side.bottom() - top - 68.) / 6.).clamp(49., 100.);
        let mut chosen = heading.clicked().then_some(Panel::Model);
        if help.clicked() {
            chosen = Some(Panel::Support);
        }
        if about.clicked() {
            chosen = Some(Panel::About);
        }
        if setup.clicked() {
            chosen = Some(Panel::Studio);
        }
        for (i, (tab, ico, title, desc)) in [
            (
                Panel::Transfer,
                "arrow-left-right",
                "File transfer",
                "USB & SD card",
            ),
            (Panel::Album, "images", "Captures", "Screenshots & videos"),
            (
                Panel::Apps,
                "layout-grid",
                "Homebrew",
                "Apps on your console",
            ),
            (
                Panel::Backups,
                "archive",
                "Save backups",
                "JKSV & Checkpoint",
            ),
            (Panel::Storage, "gauge", "Storage", "Analyze & maintain"),
            (
                Panel::Scene,
                "file-text",
                "Release notes",
                "Community projects",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Rect::from_min_size(
                pos2(side.left(), top + step * i as f32),
                vec2(width, step - 9.),
            );
            if i != 0 {
                p.hline(
                    r.left() + 66.0..=r.right() - 16.,
                    r.top() - 4.,
                    Stroke::new(1.0_f32, Color32::from_white_alpha(26)),
                );
            }
            if command(ui, r, ico, title, desc) {
                chosen = Some(tab);
            }
        }
        let foot = Rect::from_min_size(pos2(side.left(), side.bottom() - 48.), vec2(width, 45.));
        let status = hit(ui, foot, "Connection settings");
        p.hline(
            side.x_range(),
            foot.top() - 9.,
            Stroke::new(1.0_f32, Color32::from_white_alpha(23)),
        );
        icon(
            p,
            foot.left_center() + vec2(25., 0.),
            "cable",
            20.,
            if status.hovered() { INK } else { MUTED },
        );
        txt(
            p,
            foot.left_center() + vec2(48., 0.),
            Align2::LEFT_CENTER,
            "Connection & Orbit Link",
            14.,
            if status.hovered() { INK } else { MUTED },
            true,
        );
        icon(
            p,
            foot.right_center() - vec2(21., 0.),
            "chevron-right",
            16.,
            MUTED,
        );
        if status.clicked() {
            chosen = Some(Panel::Link);
        }
        if let Some(tab) = chosen {
            self.open(tab);
        }
    }
    fn studio_ui(&mut self, ui: &mut Ui, layout: glass::Layout, dt: f32) {
        let area = layout.stage;
        let native = self.material.sync(layout, self.prefs.lighting);
        let center = area.center();
        let region = Rect::from_min_max(
            pos2(area.left() + 16., area.top() + area.height() * 0.19),
            pos2(area.right() - 47., area.bottom() - area.height() * 0.21),
        );
        let gesture = ui
            .interact(region, ui.id().with("rotate"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::Grab);
        gesture.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                true,
                "Rotate console. Use arrow keys or drag.",
            )
        });
        let interactive = self.panel.is_none();
        // Only direct input changes the camera. Releasing a drag holds the
        // exact last orientation, even if a previous build saved auto=true.
        if interactive && gesture.dragged() {
            let delta = gesture.drag_delta();
            self.angle += delta.x * 0.009;
            self.tilt = (self.tilt + delta.y * 0.008).clamp(-1.33, 1.33);
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        if interactive && gesture.double_clicked() {
            self.reset();
        }
        if gesture.hovered() && interactive {
            let dz = ui.input(|i| i.smooth_scroll_delta.y * 0.0015 + i.zoom_delta().ln());
            self.zoom = (self.zoom * dz.exp()).clamp(0.62, 1.55);
        }
        let target = if self.apart { 28. } else { 0. };
        self.gap += (target - self.gap) * (1. - (-10. * dt).exp());
        if (self.gap - target).abs() < 0.03 {
            self.gap = target;
        }
        let live = self.active_live();
        let buttons = live.and_then(|l| {
            if l.model == Generation::Two {
                l.colors
            } else {
                l.keys
            }
        });
        let colors = self.active_colors();
        let v = View {
            model: self.prefs.model,
            yaw: self.angle,
            tilt: self.tilt,
            zoom: self.zoom,
            gap: self.gap,
            colors,
            buttons,
            lighting: self.prefs.lighting,
            lid: self.prefs.lid,
            display: self.prefs.display,
            expanded: self.full,
            inset: area.left(),
            native,
            panes: layout.data(),
        };
        let id = self
            .studio
            .draw(layout.window.size(), ui.ctx().pixels_per_point(), &v);
        let p = ui.painter();
        p.image(
            id,
            layout.window,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        if self.full {
            if outline(
                ui,
                Rect::from_center_size(
                    pos2(area.right() - 106., area.top() + 51.),
                    vec2(157., 39.),
                ),
                "Exit gallery",
                "minimize",
            ) {
                self.full = false;
            }
            if plain(
                ui,
                pos2(center.x, area.bottom() - 49.),
                "Turn 90°",
                "rotate-cw",
            ) {
                self.turn_quarter();
            }
        } else {
            let [_, header, bar, dock, options, flip] = layout.panes;
            let mut pick = None;
            for (i, side) in [-1., 1.].into_iter().enumerate() {
                let at = header.center() + vec2(side * 113., 0.);
                let label = if i == 0 {
                    "Left Joy-Con"
                } else {
                    "Right Joy-Con"
                };
                let r = hit(ui, Rect::from_center_size(at, vec2(157., 42.)), label);
                if r.hovered() {
                    p.rect_filled(r.rect, 21, Color32::from_white_alpha(20));
                }
                let swatch = rgb(colors[i]);
                let ball = at - vec2(if i == 0 { 53. } else { 58. }, 0.);
                p.circle_filled(ball, 11., swatch.gamma_multiply(0.16));
                p.circle(
                    ball,
                    6.5,
                    swatch,
                    Stroke::new(1.0_f32, Color32::from_white_alpha(86)),
                );
                txt(
                    p,
                    at + vec2(12., 0.),
                    Align2::CENTER_CENTER,
                    label,
                    14.,
                    INK,
                    true,
                );
                p.vline(
                    header.center().x + side * 32.,
                    at.y - 11.0..=at.y + 11.0,
                    Stroke::new(1.0_f32, Color32::from_white_alpha(45)),
                );
                if r.clicked() {
                    pick = Some(Panel::Colors);
                }
            }
            let toggle = hit(
                ui,
                Rect::from_center_size(header.center(), Vec2::splat(43.)),
                "Toggle console display",
            )
            .on_hover_text("Toggle the model’s screen");
            if toggle.hovered() {
                p.circle_filled(header.center(), 20., Color32::from_white_alpha(22));
            }
            icon(
                p,
                header.center(),
                "power",
                22.,
                if self.prefs.display { INK } else { MUTED },
            );
            if toggle.clicked() {
                self.prefs.display = !self.prefs.display;
            }
            for (i, (s, t)) in [
                ("plus", "Zoom in"),
                ("minus", "Zoom out"),
                ("maximize", "Expand gallery"),
            ]
            .into_iter()
            .enumerate()
            {
                let pos = dock.center() + vec2(0., (i as f32 - 1.) * 40.);
                let r = hit(ui, Rect::from_center_size(pos, Vec2::splat(37.)), t).on_hover_text(t);
                icon(p, pos, s, 18., if r.hovered() { INK } else { MUTED });
                if r.clicked() {
                    match i {
                        0 => self.zoom = (self.zoom + 0.1).min(1.55),
                        1 => self.zoom = (self.zoom - 0.1).max(0.62),
                        _ => self.full = true,
                    }
                }
            }
            let spacing = (bar.width() - 25.) * 0.25;
            let y = bar.center().y;
            for (i, (name, sym)) in [
                ("Turn 90°", "rotate-cw"),
                if self.apart {
                    ("Attach", "chevrons-right-left")
                } else {
                    ("Detach", "chevrons-left-right")
                },
                ("Colors", "palette"),
                ("Reset view", "rotate-ccw"),
            ]
            .into_iter()
            .enumerate()
            {
                if plain(
                    ui,
                    pos2(center.x + (i as f32 - 1.5) * spacing, y),
                    name,
                    sym,
                ) {
                    match i {
                        0 => self.turn_quarter(),
                        1 => self.apart = !self.apart,
                        2 => pick = Some(Panel::Colors),
                        _ => self.reset(),
                    }
                }
            }
            if outline(ui, options, "Studio controls", "sliders-horizontal") {
                pick = Some(Panel::Studio);
            }
            if outline(ui, flip, "Change view", "flip-horizontal-2") {
                self.tilt = 0.04;
                self.angle = if self.angle.cos() > 0. {
                    std::f32::consts::PI
                } else {
                    0.
                };
            }
            if let Some(tab) = pick {
                self.open(tab);
            }
        }
        if interactive && self.gap != target {
            ui.ctx().request_repaint_after(Duration::from_millis(14));
        }
    }
    fn turn_quarter(&mut self) {
        self.angle = (self.angle + std::f32::consts::FRAC_PI_2).rem_euclid(std::f32::consts::TAU);
    }
    fn shortcuts(&mut self, ctx: &Context) {
        if self.panel.is_some() {
            return;
        }
        let key = |k| ctx.input(|i| i.key_pressed(k));
        if key(Key::F1) {
            self.open(Panel::Support);
            return;
        }
        if key(Key::Escape) {
            self.full = false;
        }
        for (k, x, y) in [
            (Key::ArrowLeft, -0.14, 0.),
            (Key::ArrowRight, 0.14, 0.),
            (Key::ArrowDown, 0., 0.12),
            (Key::ArrowUp, 0., -0.12),
        ] {
            if key(k) {
                self.angle += x;
                self.tilt = (self.tilt + y).clamp(-1.33, 1.33);
            }
        }
        if key(Key::R) {
            self.reset();
        }
        if key(Key::F) {
            self.full = !self.full;
        }
    }
}
impl eframe::App for App {
    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        [0.; 4]
    }
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        #[cfg(target_os = "macos")]
        if self.panel != Some(Panel::Link) { self.dockless = Default::default(); }
        let dt = self.tick.elapsed().as_secs_f32().min(0.065);
        self.tick = Instant::now();
        self.frames += 1;
        if ctx.input(|i| !i.events.is_empty() && i.focused) {
            self.support.active();
        }
        self.process();
        #[cfg(target_os = "macos")]
        if let Some(m) = &self.browser.mount {
            ctx.request_repaint_after(Duration::from_secs(2));
            if self.mount_checked.elapsed() >= Duration::from_secs(1) {
                self.mount_checked = Instant::now();
                if !mount::sidebar::present(&m.path) {
                    self.browser.ejected = true;
                    let previous = self.browser.mount.take();
                    thread::spawn(move || drop(previous));
                }
            }
        }
        #[cfg(target_os = "macos")]
        self.finder_tick();
        if self.prefs.daily
            && self.shot.is_none()
            && !self.browser.fetching
            && !self.browser.busy
            && self.browser.waiting.is_none()
        {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            if now.saturating_sub(self.prefs.checked) >= 86400 {
                self.prefs.checked = now;
                let _ = self.prefs.save();
                self.browser.fetching = true;
                self.background(|| {
                    Message::Catalog(homebrew::load_catalog(false).map_err(|e| e.to_string()))
                });
            }
            ctx.request_repaint_after(Duration::from_secs(60));
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.browser.busy {
            self.browser.close_blocked = true;
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.notice="A file operation is running. Wait for it to finish or stop it before closing Orbit.".into();
            if !self.panel.is_some_and(Panel::uses_files) {
                self.panel = Some(Panel::Transfer);
            }
        }
        self.shortcuts(ctx);
        CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let layout = glass::Layout::new(rect, self.full);
                self.studio_ui(ui, layout, dt);
                if !layout.expanded {
                    self.sidebar(ui, layout.panes[0].shrink2(vec2(10., 13.)));
                }
                let drag = ui.interact(
                    Rect::from_min_max(pos2(80., 0.), pos2(rect.right(), 27.)),
                    ui.id().with("title"),
                    Sense::drag(),
                );
                if drag.drag_started() {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
            });
        if let Some(panel) = self.panel {
            self.overlay(ctx, panel);
        }
        if let Some(shot) = &self.shot {
            // A timed capture closes the app. Let the MTP session finish first.
            if self.frames >= self.capture_frame && !self.browser.busy && !self.browser.fetching {
                self.capture_frame = u32::MAX;
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
            }
            if let Some(pic) = ctx.input(|i| {
                i.events.iter().find_map(|ev| match ev {
                    Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            }) {
                let data: Vec<_> = pic.pixels.iter().flat_map(|v| v.to_array()).collect();
                if let Err(e) = image::save_buffer(
                    shot,
                    &data,
                    pic.width() as u32,
                    pic.height() as u32,
                    image::ColorType::Rgba8,
                ) {
                    eprintln!("{e}");
                }
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            ctx.request_repaint();
        }
    }
    fn on_exit(&mut self) {
        // Native Quit can bypass window-close handling. Allow USB cleanup to finish.
        if let Some(worker) = self.browser.worker.take() {
            self.browser
                .stop
                .store(true, std::sync::atomic::Ordering::Relaxed);
            let _ = worker.join();
        }
        drop(self.browser.mount.take());
        if self.shot.is_none()
            && let Err(e) = self.prefs.save()
        {
            eprintln!("Could not save preferences: {e}");
        }
    }
}
fn main() -> eframe::Result {
    #[cfg(target_os = "macos")]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--mcp")) {
        if let Err(e) = orbit_mcp::run() { eprintln!("Orbit MCP: {e}"); }
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--verify-finder")
    {
        println!(
            "Finder extension: {:?}",
            objc2::rc::autoreleasepool(|_| finder::status())
        );
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--verify-updater")
    {
        let main = objc2::MainThreadMarker::new().expect("main thread");
        let _app = objc2_app_kit::NSApplication::sharedApplication(main);
        if updater::Updater::start().is_none() {
            eprintln!("Embedded update preflight failed");
            std::process::exit(1);
        }
        println!("Embedded Sparkle updater started");
        return Ok(());
    }
    let small = std::env::var_os("ORBIT_COMPACT").is_some();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/Orbit-192.png"))
        .expect("bundled app icon");
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_transparent(cfg!(target_os = "macos"))
            .with_app_id("orbit-switch")
            .with_icon(icon)
            .with_inner_size(if small { [920., 650.] } else { [1200., 814.] })
            .with_min_inner_size([916., 650.])
            .with_fullsize_content_view(true)
            .with_title_shown(false)
            .with_titlebar_shown(false),
        centered: true,
        ..Default::default()
    };
    eframe::run_native("Orbit", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

#[test]
fn earlier_rotation_settings_are_retired_without_resetting_the_gallery() {
    let settings: Settings = serde_json::from_str(
        r#"{"model":"Switch","lighting":1,"display":false,"auto":true,"speed":2.5}"#,
    )
    .unwrap();
    assert_eq!(settings.model, Generation::Switch);
    assert_eq!(settings.lighting, 1);
    assert!(!settings.display);
    let saved = serde_json::to_value(settings).unwrap();
    assert!(saved.get("auto").is_none() && saved.get("speed").is_none());
}
