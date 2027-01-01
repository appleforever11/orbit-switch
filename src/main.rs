#![cfg_attr(windows,windows_subsystem="windows")]
#[cfg(windows)]
#[path="win/platform.rs"]
mod platform;
#[cfg(windows)]
fn pairing_key()->anyhow::Result<[u8;32]>{
    if let Some(k)=TEMPORARY_PAIRING.get(){return Ok(*k)}
    pairing::saved_key()
}
#[cfg(windows)]
static TEMPORARY_PAIRING:std::sync::OnceLock<[u8;32]>=std::sync::OnceLock::new();
#[cfg(windows)]
#[path="win/ultrahand.rs"]
mod ultrahand;
mod bench;
mod colors;
mod companion;
mod connections;
mod decals;
#[cfg(target_os = "macos")]
mod dns;
mod dockless;
mod eclipse;
#[cfg(target_os = "macos")]
mod finder;
mod glass;
mod homebrew;
mod icons;
mod library;
mod link;
mod model;
mod mount;
mod orbit_mcp;
mod package_ui;
mod pairing;
mod panels;
#[cfg(target_os = "macos")]
mod preferences;
mod render;
mod service;
mod shell;
mod storage_ui;
mod store;
mod support;
mod theme_panel;
mod themes;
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
    Live,
    CaptureStudio,
    Library,
    Agents,
    Bench,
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
    Themes,
    Colors,
    #[cfg(not(target_os = "macos"))]
    Studio,
    #[cfg(target_os = "macos")]
    Dns,
    Link,
}
impl Panel {
    fn name(self) -> &'static str {
        match self {
            Self::Bench => "Advanced control",
            Self::CaptureStudio => "Capture Studio",
            Self::Library => "Library",
            Self::Agents => "Agents",
            Self::Live => "Live Control",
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
            Self::Themes => "Themes",
            Self::Scene => "Release notes",
            Self::Colors => "Joy-Con colors",
            #[cfg(not(target_os = "macos"))]
            Self::Studio => "Studio controls",
            #[cfg(target_os = "macos")]
            Self::Dns => "Nintendo DNS check",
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
    eclipse_light: u8,
    reduced_motion: bool,
    finder_intro: bool,
    auto_mount: bool,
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
            eclipse_light: 0,
            reduced_motion: false,
            finder_intro: false,
            auto_mount: true,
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
    #[cfg(target_os = "macos")]
    Dns(Result<dns::Report, String>),
    #[cfg(target_os = "macos")]
    Preference(i32, i32),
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
    Unmounted(Option<(mount::Mount,String)>),
    Done(
        Result<Output, String>,
        Option<library::FinderLease>,
        store::Operation,
    ),
    Progress(String),
    ThemePhoto(Result<image::RgbaImage, String>),
    ThemeSaved(Result<String, String>),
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
impl Verification {
    fn summary(&self) -> String {
        let title = match self.rows.as_slice() {
            [row] => format!("{row} · Verified"),
            _ => format!("{} apps updated and verified", self.verified),
        };
        let backups = match self.retained {
            0 => String::new(),
            1 => " · 1 backup saved".into(),
            n => format!(" · {n} backups saved"),
        };
        format!("{title}{backups} · {}", self.destination)
    }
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
    notify_updates: bool,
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
    eclipse: eclipse::State,
    bench: bench::Bench,
    #[cfg(target_os = "macos")]
    dns: dns::State,
    store: store::Store,
    #[cfg(target_os = "macos")]
    finder: finder::Setup,
    support: support::Support,
    #[cfg(target_os = "macos")]
    updater: Option<updater::Updater>,
    #[cfg(target_os = "macos")]
    settings: preferences::Window,
    material: glass::Material,
    logo: TextureHandle,
    studio: Studio,
    editor: theme_panel::Editor,
    prefs: Settings,
    ui_ctx: Context,
    tx: Sender<Message>,
    rx: Receiver<Message>,
    incoming: Receiver<Option<link::Reading>>,
    live: Option<link::Reading>,
    browser: Browser,
    snapshot: storage_ui::snapshot::Viewer,
    panel: Option<Panel>,
    tour: Option<eclipse::tour::Tour>,
    pending_destination: Option<Panel>,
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
        let welcome = shot.is_none() && service::consent().is_none();
        let offline = offline || welcome;
        if !offline {
            Self::watch_media(&tx, &ctx);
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
            eclipse: eclipse::State::new(&ctx),
            #[cfg(target_os = "macos")]
            dns: dns::State::load(),
            store: if shot.is_some() {
                Default::default()
            } else {
                store::Store::load()
            },
            #[cfg(target_os = "macos")]
            finder: Default::default(),
            support: support::Support::new(shot.is_some()),
            #[cfg(target_os = "macos")]
            updater: if !offline {
                updater::Updater::start()
            } else {
                None
            },
            #[cfg(target_os = "macos")]
            settings: preferences::Window::new(&tx, &ctx),
            material: glass::Material::new(cc, shot.is_none()),
            logo,
            editor: theme_panel::Editor::default(),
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
            browser: Browser::default(),
            snapshot: Default::default(),
            bench: Default::default(),
            panel: None,
            tour: None,
            pending_destination: None,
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
            #[cfg(target_os = "macos")]
            "dns" if app.shot.is_some() => app.open(Panel::Dns),
            "live" => app.open(Panel::Live),
            "agents" => app.open(Panel::Agents),
            "bench" => app.open(Panel::Bench),
            "studio" => app.open(Panel::CaptureStudio),
            "media" => app.open(Panel::Library),
            "themes" => app.open(Panel::Themes),
            "theme-model" => app.show_theme_model(),
            "backups" => app.open(Panel::Backups),
            "captures" => app.open(Panel::Album),
            "connection" => app.open(Panel::Link),
            "privacy" => app.open(Panel::Privacy),
            "support" => app.open(Panel::Support),
            "detached" => {
                app.apart = true;
                app.gap = 28.;
            }
            "storage" => app.open(Panel::Storage),
            #[cfg(target_os="macos")]
            "files-mounted" | "live-wifi" | "live-usb" | "live-auto" if app.shot.is_none() && !welcome => {
                // A hidden window may not repaint. Run the normal authenticated
                // desktop request on the background worker, even before frame 1.
                if view=="files-mounted" {
                    app.open(Panel::Transfer);
                    app.browser.mounting=true;
                    app.background(|| {
                        let result=dockless::paired_card().and_then(|drive|mount::Mount::with_lease(drive,None));
                        if let Err(e)=&result{eprintln!("Finder startup: {e}");}
                        Message::Mounted(result.map_err(|e|format!("{e:#}")))
                    });
                } else {
                    app.open(Panel::Live);
                    let wireless=view=="live-wifi";
                    let automatic=view=="live-auto";
                    thread::spawn(move||{
                        if let Err(e)=dockless::select_desktop_source(wireless,automatic){eprintln!("Source selection: {e}");}
                    });
                }
            }
            "files" => app.open(Panel::Transfer),
            "homebrew" => app.open(Panel::Apps),
            "store-detail" if app.shot.is_some() => {
                app.open(Panel::Apps);
                app.store.detail = Some("sphaira".into());
            }
            "manager" | "library" | "updates" if app.shot.is_some() => {
                app.open(Panel::Apps);
                app.store.capture_page(&view);
                if offline && let Some(root) = std::env::var_os("ORBIT_STORAGE_FIXTURE") {
                    app.connect(Source::Local(root.into()));
                }
                if !offline {
                    app.browser.fetching = true;
                    app.background(|| {
                        Message::Catalog(homebrew::catalog().map_err(|e| e.to_string()))
                    });
                }
            }
            #[cfg(not(target_os = "macos"))]
            "classic-studio" => app.open(Panel::Studio),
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
        if welcome || (app.shot.is_some() && matches!(view.as_str(), "onboarding" | "demo")) {
            app.tour = Some(eclipse::tour::Tour::new(welcome, view == "demo"));
        }
        app
    }
    fn watch_media(tx: &Sender<Message>, ctx: &Context) {
        {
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
    }
    fn enter_workspace(&mut self, first: bool, target: Option<Panel>) {
        self.studio.clear_eclipse_live();
        self.eclipse.presented = None;
        if first && self.shot.is_none() {
            Self::watch_media(&self.tx, &self.ui_ctx);
            self.incoming = link::monitor(self.ui_ctx.clone());
            #[cfg(target_os = "macos")]
            {
                self.updater = updater::Updater::start();
            }
            self.pending_destination = target;
            self.open(Panel::Privacy);
        } else if let Some(panel) = target {
            self.open(panel)
        } else {
            self.leave_panel()
        }
        self.ui_ctx.request_repaint();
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
        let operation = if matches!(task, Task::Package(_)) && self.panel != Some(Panel::Apps) {
            // The storage panel shares the package engine for migrations and restores.
            store::Operation::Other
        } else {
            self.store.begin(&task)
        };
        if matches!(operation, store::Operation::Inventory) {
            // The previous scan must not become live again if this one fails.
            self.browser.listing = None;
            if self.notice.starts_with("Orbit USB connection changed.")
                || self.notice.starts_with("Could not scan homebrew · ")
                || self.notice.starts_with("Homebrew · ")
            {
                self.notice.clear();
            }
        }
        if matches!(task, Task::Probe) {
            self.browser.failed_probe = Some(source.clone());
        }
        if matches!(
            task,
            Task::Queue(_)
                | Task::Export(..)
                | Task::Manage(..)
                | Task::Install(_)
                | Task::Companion(_)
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
            Task::Install(_) | Task::Companion(_) => "Homebrew copy started",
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
                | Task::Companion(_)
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
            let _ = tx.send(Message::Done(result, lease, operation));
            ctx.request_repaint();
        }));
    }
    fn run(&mut self, mut task: Task) {
        if self.orbit_card()
            && (self.panel != Some(Panel::Apps)
                || !self.orbit_ready(&self.browser.drives[self.browser.active].source))
        {
            self.notice = "Orbit USB connection changed. Reconnect and rescan the card.".into();
            self.leave_orbit_card();
            return;
        }
        if self.browser.busy {
            return;
        }
        let original = self
            .browser
            .drives
            .get(self.browser.active)
            .is_some_and(|d| d.source.generation() == Some(Generation::Switch));
        if original && matches!(task, Task::Inventory(_)) {
            self.browser.needs_check = false;
        } else if let Task::Inventory(packages) = &mut task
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
            && matches!(source, Source::Usb { .. } | Source::Orbit(_))
            && mounted.drive.source != source
        {
            self.notice = format!(
                "Eject {} in {} before selecting {}.",
                mounted.drive.source.label(),
                mount::MANAGER,
                source.label()
            );
            return;
        }
        if self.live.is_none()
            && self.shot.is_none()
            && let Some(model) = source.generation()
        {
            self.prefs.model = model;
        }
        self.browser.waiting = None;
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
    fn eject_mount(&mut self){
        if self.browser.mounting{return;}
        if let Some(mut volume)=self.browser.mount.take(){
            self.browser.mounting=true;
            self.background(move||Message::Unmounted(match volume.unmount(){
                Ok(())=>None, Err(e)=>Some((volume,e.to_string()))
            }));
        }
    }
    #[cfg(any(windows,target_os="macos"))]
    fn mount_paired(&mut self){
        if self.bench.transferring() || self.browser.busy{return;}
        if let Some(token)=self.bench.homebrew_token(){
            self.mount_card(Drive{source:Source::Orbit(token),id:0,title:"microSD".into(),capacity:0,free:0,writable:true},None);
        }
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
        if !self.panel.is_some_and(Panel::uses_files) {
            return;
        }
        self.browser.listing = None;
        if self.panel == Some(Panel::Storage) {
            if self.snapshot.active() {
                return;
            }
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
            } else if self
                .browser
                .drives
                .get(self.browser.active)
                .is_some_and(|d| d.is_sd() && matches!(d.source, Source::Usb { .. }))
            {
                self.run(Task::Storage(library::storage::Request::Scan(false)));
            }
            return;
        }
        if self.panel == Some(Panel::Apps) {
            if self.orbit_card() && self.browser.fetching {
                return;
            }
            self.run(Task::Inventory(vec![]))
        } else {
            self.run(Task::List(vec![]))
        }
    }
    fn finish_privacy(&mut self) {
        if let Some(panel) = self.pending_destination.take() {
            self.open(panel);
        } else {
            self.panel = None;
        }
    }
    fn open(&mut self, p: Panel) {
        if self.orbit_scan_busy() {
            self.notice =
                "Wait for the Homebrew operation to finish or stop it before switching tools."
                    .into();
            return;
        }
        if p != Panel::Apps {
            self.leave_orbit_card();
        }
        if self.snapshot.exchange_busy() && p != Panel::Storage {
            self.notice = "Finish the USB file exchange before leaving Storage.".into();
            return;
        }
        self.ui_ctx.request_repaint();
        if p.is_workspace() {
            self.full = false;
        }
        self.eclipse.focus = false;
        self.support.opening(p);
        self.panel = Some(p);
        self.sample = None;
        #[cfg(target_os = "macos")]
        if p == Panel::Dns {
            self.start_dns();
        }
        if p == Panel::Apps {
            self.open_store();
        }
        self.notice.clear();
        self.browser.query.clear();
        self.browser.waiting = None;
        if p == Panel::Storage
            && (self.shot.is_none() || std::env::var_os("ORBIT_LIVE_CAPTURE").is_some())
        {
            self.snapshot.open(&self.ui_ctx);
            if self.snapshot.active() {
                return;
            }
        }
        if p == Panel::Transfer
            && self.bench.can_share_files()
            && self.browser.drives.is_empty()
            && self.browser.sources.is_empty()
        {
            return;
        }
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
            if let Some(r) = read
                && self.live.is_none_or(|previous| previous.model != r.model)
            {
                self.prefs.model = r.model;
            }
            if self.live.is_some() != read.is_some() {
                self.support.event(Diagnostic::Link(read.is_some()));
            }
            self.live = read;
        }
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                #[cfg(target_os = "macos")]
                Message::Dns(report) => self.dns.finish(report),
                #[cfg(target_os = "macos")]
                Message::Preference(key, value) => self.preference_changed(key, value),
                Message::Store(event) => self.store_event(event),
                #[cfg(target_os = "macos")]
                Message::Finder(status) => self.finder_result(status),
                Message::Report(accepted) => self.support.finished(accepted),
                Message::Devices(Ok(list)) => {
                    self.support.event(Diagnostic::Discovery(true));
                    let old = std::mem::replace(&mut self.browser.sources, list);
                    if self.browser.failed_probe.as_ref().is_some_and(|s| {
                        matches!(s, Source::Usb { .. }) && !self.browser.sources.contains(s)
                    }) {
                        self.browser.failed_probe = None;
                        self.browser.status.clear();
                    }
                    if self
                        .browser
                        .mount
                        .as_ref()
                        .is_some_and(|m| matches!(m.drive.source,Source::Usb{..}) && !self.browser.sources.contains(&m.drive.source))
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
                        if self.bench.homebrew_token().is_none(){self.browser.mount_error.clear();}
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
                    if self.orbit_card() || self.orbit_scan_busy() {
                        continue;
                    }
                    if self.panel == Some(Panel::Storage) && self.snapshot.active() {
                        continue;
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
                Message::Unmounted(result)=>{
                    self.browser.mounting=false;
                    if let Some((volume,error))=result{
                        self.browser.mount=Some(volume);
                        self.browser.mount_error=error.clone();
                        self.eclipse.say(&error);
                    }else{
                        self.browser.ejected=true;
                        self.browser.mount_error.clear();
                        self.eclipse.say("microSD ejected");
                    }
                }
                Message::Mounted(result) => {
                    self.support.event(Diagnostic::Mount(result.is_ok()));
                    self.browser.mounting = false;
                    match result {
                        Ok(volume) if match &volume.drive.source {
                            Source::Orbit(t)=>self.bench.eclipse_status().is_null() || self.bench.homebrew_token().as_ref()==Some(t),
                            other=>self.browser.sources.contains(other),
                        } => {
                            if matches!(volume.drive.source,Source::Orbit(_)){
                                self.eclipse.say("microSD mounted · Open Finder to browse");
                            }
                            self.browser.mount = Some(volume);
                        }
                        Ok(volume) => {
                            thread::spawn(move || drop(volume));
                        }
                        Err(e) => {self.eclipse.say(&e);self.browser.mount_error=e;},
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
                    // A manual check must also rescan local files when the feed is offline.
                    self.browser.needs_check = true;
                    match result {
                        Ok(entries) => {
                            let entries = homebrew::merge(entries);
                            if self.shot.is_none() {
                                self.store.catalog_seen(&entries);
                            }
                            if self.store.message.starts_with("Refresh unavailable · ") {
                                self.store.message.clear();
                            }
                            self.store.status = "Catalog refreshed".into();
                            self.browser.catalog = Some(Ok(entries));
                        }
                        Err(err) => {
                            self.browser.notify_updates = false;
                            self.store.status = "Offline catalog".into();
                            self.store.message = format!("Refresh unavailable · {err}");
                            if self.browser.catalog.as_ref().is_none_or(Result::is_err) {
                                self.browser.catalog = Some(Ok(homebrew::browsing_catalog()));
                            }
                        }
                    }
                }
                Message::Progress(s) => self.browser.status = s,
                Message::Done(result, lease, operation) => {
                    use store::Operation;
                    self.support.event(Diagnostic::Complete(result.is_ok()));
                    self.browser.worker.take();
                    if self.browser.close_blocked {
                        self.notice.clear();
                        self.browser.close_blocked = false;
                    }
                    self.browser.busy = false;
                    self.browser.status.clear();
                    let reload = std::mem::take(&mut self.browser.dirty);
                    let changed = matches!(
                        operation,
                        Operation::Manage { .. } | Operation::Apply { .. }
                    );
                    if changed {
                        // The worker may have written files before a later verification,
                        // cancellation, rollback or USB close error.
                        self.browser.listing = None;
                    }
                    match operation {
                        Operation::Apply { complete } => {
                            let saved = matches!(&result, Ok(Output::Saved(_)));
                            self.store.finish_package(complete && saved);
                            match &result {
                                Ok(Output::Saved(summary)) => {
                                    self.store.receipt = Some(summary.clone());
                                    if self.store.manage {
                                        self.notice = summary.clone();
                                    }
                                }
                                Err(e) => {
                                    self.store.message =
                                        format!("Could not finish applying the package · {e}");
                                    if self.store.manage {
                                        self.notice = self.store.message.clone();
                                    }
                                }
                                _ => {}
                            }
                        }
                        Operation::Review => {
                            if let Err(e) = &result {
                                self.store.finish_package(false);
                                self.store.message = format!("Could not prepare the package · {e}");
                            }
                        }
                        Operation::Inventory => {
                            if let Err(e) = &result {
                                self.notice = format!("Could not scan homebrew · {e}");
                            }
                        }
                        _ => {}
                    }
                    if let Some((drive, mut task)) = self.browser.active_job.take() {
                        if matches!(task, Task::Companion(_))
                            && let Ok(Output::Saved(message)) = &result
                        {
                            self.notice = message.clone();
                        }
                        if let Task::Manage(changes, keep, count) = &task
                            && changes.iter().all(|c| {
                                !matches!(
                                    c.action,
                                    library::manage::Action::Backup
                                        | library::manage::Action::Remove
                                )
                            })
                        {
                            let verified = count
                                .load(std::sync::atomic::Ordering::Acquire)
                                .min(changes.len());
                            self.store.verified_changes(&changes[..verified]);
                            let rows: Vec<_> = changes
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
                                            if c.current.is_none() {
                                                format!("Installed {} {}", pkg.title, pkg.version)
                                            } else {
                                                format!(
                                                    "{}   {before} → {}",
                                                    pkg.title, pkg.version
                                                )
                                            }
                                        }
                                        library::manage::Action::Restore(s) => {
                                            format!("{}   {before} → {}", s.path, s.version)
                                        }
                                        _ => c.label(),
                                    }
                                })
                                .collect();
                            let report = Verification {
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
                            };
                            if matches!(operation, Operation::Manage { advanced: false })
                                && matches!(result, Ok(Output::Saved(_)))
                                && verified == changes.len()
                            {
                                self.store.receipt = Some(report.summary());
                            } else {
                                self.browser.verification = Some(report);
                            }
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
                            } else if matches!(task, Task::Manage(..))
                                && self.browser.verification.is_none()
                            {
                                self.notice = format!("Homebrew action incomplete · {err}");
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
                                && self.prefs.auto_mount
                                && !self.browser.ejected
                            {
                                self.mount_card(sd.clone(), lease);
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
                            if matches!(operation, Operation::Inventory) {
                                self.check_saved_archives();
                            }
                            self.browser.query.clear();
                            if matches!(operation, Operation::Inventory)
                                && !self.browser.needs_check
                                && std::mem::take(&mut self.browser.notify_updates)
                            {
                                self.announce_updates();
                            }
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
                        Err(e) => {
                            self.browser.status = e;
                            if changed {
                                self.refresh_backups();
                                if self.panel == Some(Panel::Apps) {
                                    self.run(Task::Inventory(vec![]));
                                } else if reload {
                                    self.load_panel();
                                }
                            }
                        }
                    }
                }
                Message::ThemePhoto(r) => self.editor.imported(r),
                Message::ThemeSaved(r) => self.editor.saved(r),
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
            && !self
                .browser
                .drives
                .get(self.browser.active)
                .is_some_and(|d| d.source.generation() == Some(Generation::Switch))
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
            self.gallery_controls(ui, layout, colors);
        }
        if interactive && self.gap != target {
            ui.ctx().request_repaint_after(Duration::from_millis(14));
        }
    }
    fn turn_quarter(&mut self) {
        self.angle = (self.angle + std::f32::consts::FRAC_PI_2).rem_euclid(std::f32::consts::TAU);
    }
    fn shortcuts(&mut self, ctx: &Context) {
        if self.eclipse.enabled && self.eclipse_shortcuts(ctx) {
            return;
        }
        if let Some(panel) = self.panel {
            if panel.is_workspace()
                && !ctx.wants_keyboard_input()
                && !Popup::is_any_open(ctx)
                && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            {
                self.leave_panel();
            }

            return;
        }
        let key = |k| ctx.input(|i| i.key_pressed(k));
        if key(Key::T) {
            self.open(Panel::Themes);
            return;
        }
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
impl App {
    fn capture_view(&mut self, ctx: &Context) {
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
}
impl eframe::App for App {
    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        [0.; 4]
    }
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        let dt = self.tick.elapsed().as_secs_f32().min(0.065);
        self.tick = Instant::now();
        self.frames += 1;
        if let Some(mut tour) = self.tour.take() {
            let mut next = None;
            CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    next = tour.show(ui, &mut self.studio, &mut self.eclipse);
                });
            if let Some(target) = next {
                self.enter_workspace(tour.first, target);
            } else {
                self.tour = Some(tour);
            }
            self.capture_view(ctx);
            return;
        }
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
                self.browser.notify_updates = true;
                self.background(|| {
                    Message::Catalog(homebrew::load_catalog(false).map_err(|e| e.to_string()))
                });
            }
            ctx.request_repaint_after(Duration::from_secs(60));
        }
        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing && (self.eclipse.pairing.writing() || self.eclipse.recovery.busy()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.notice = "Finish setup or recovery before closing Orbit.".into();
        }
        if closing && self.bench.transferring() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.notice = "Wait for the microSD transfer to finish before closing Orbit.".into();
        } else if closing && self.snapshot.exchange_busy() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.panel = Some(Panel::Storage);
            self.notice = "Wait for the USB file exchange to finish before closing Orbit.".into();
        } else if closing && self.browser.busy {
            self.browser.close_blocked = true;
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.notice="A file operation is running. Wait for it to finish or stop it before closing Orbit.".into();
            if !self.panel.is_some_and(Panel::uses_files) {
                self.panel = Some(Panel::Transfer);
            }
        }
        self.shortcuts(ctx);
        if self.shot.is_none() {
            if self.eclipse.enabled {
                self.poll_eclipse(ctx);
            } else {
                self.bench
                    .poll_receiver(ctx, self.panel == Some(Panel::Bench));
            }
            self.sync_homebrew_usb();
            #[cfg(any(windows,target_os="macos"))]
            if let Some(volume)=&self.browser.mount
                && let Source::Orbit(token)=&volume.drive.source
                && let Some(now)=self.bench.eclipse_status()["token"].as_str()
                && now!=token{
                self.eject_mount();
            }
        }
        CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                if self.eclipse.enabled {
                    self.eclipse_ui(ui, dt);
                    return;
                }
                let rect = ui.max_rect();
                let workspace = self.panel.filter(|p| p.is_workspace());
                let layout =
                    glass::Layout::new(rect, self.full && workspace.is_none(), workspace.is_some());
                if let Some(panel) = workspace {
                    self.workspace(ui, layout, panel);
                } else {
                    self.studio_ui(ui, layout, dt);
                }
                if !layout.expanded {
                    self.sidebar(ui, layout.panes[0]);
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
        if !self.eclipse.enabled && self.panel.is_none() && !self.notice.is_empty() && !self.full {
            Area::new(Id::new("Gallery notice"))
                .anchor(Align2::CENTER_TOP, vec2(0., 123.))
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_max_width(430.);
                        ui.horizontal(|ui| {
                            if image_button(ui, "x", "Dismiss gallery notice") {
                                self.notice.clear();
                            }
                            ui.label(&self.notice);
                        });
                    });
                });
        }
        if let Some(panel) = self.panel.filter(|p| !p.is_workspace()) {
            self.overlay(ctx, panel);
        }
        #[cfg(target_os = "macos")]
        self.settings
            .sync(&self.prefs, self.browser.loading, self.updater.as_ref());
        self.capture_view(ctx);
    }
    fn on_exit(&mut self) {
        // Native Quit can bypass window-close handling. Allow USB cleanup to finish.
        self.snapshot.shutdown();
        if let Some(worker) = self.browser.worker.take() {
            self.browser
                .stop
                .store(true, std::sync::atomic::Ordering::Relaxed);
            let _ = worker.join();
        }
        drop(self.browser.mount.take());
        if self.shot.is_none()
            && !self.tour.as_ref().is_some_and(|t| t.first)
            && let Err(e) = self.prefs.save()
        {
            eprintln!("Could not save preferences: {e}");
        }
    }
}
fn main() -> eframe::Result {
    #[cfg(windows)]
    {
        let home=platform::home().expect("Windows user profile");
        // Set before any worker or graphics/runtime threads start.
        unsafe {std::env::set_var("HOME",&home);std::env::set_var("XDG_CONFIG_HOME",&home);}
        if std::env::args().nth(1).as_deref()==Some("--check-media"){
            if let Err(e)=dockless::verify_media(){eprintln!("{e:#}");std::process::exit(1)}
            return Ok(())
        }
        if std::env::args().nth(1).as_deref()==Some("--check-explorer"){
            if let Err(e)=mount::verify_explorer(){eprintln!("{e:#}");std::process::exit(1)}
            return Ok(())
        }
        if std::env::args().nth(1).as_deref()==Some("--check-desktop"){
            if let Err(e)=dockless::desktop_check(){eprintln!("{e:#}");std::process::exit(1)}
            return Ok(())
        }
        if std::env::args().nth(1).as_deref()==Some("--check-setup"){
            if let Err(e)=pairing::check_fixture(){eprintln!("{e:#}");std::process::exit(1)}
            println!("Setup and rollback OK");
            return Ok(())
        }
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--background-agent")) {
        #[cfg(windows)]
        if std::env::args().nth(2).as_deref()==Some("--pair-once"){
            let Some(file)=std::env::args_os().nth(3)else{return Ok(())};
            let Ok(data)=std::fs::read(file)else{return Ok(())};
            let Ok(k)=<[u8;32]>::try_from(data)else{return Ok(())};
            if k==[0;32]{return Ok(())}
            let _=TEMPORARY_PAIRING.set(k);
        }
        dockless::background();
        return Ok(());
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--mcp")) {
        if let Err(e) = orbit_mcp::run() {
            eprintln!("Orbit MCP: {e}");
        }
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    if std::env::args().nth(1).as_deref() == Some("--check-dns") {
        if let Err(e) = dns::diagnostic() {
            eprintln!("{e:#}");
            std::process::exit(1)
        }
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
    // Background restarts must not transfer activation away from another
    // application. The Dock and Open Orbit still reveal this same window.
    // Preserve the ordinary GUI argument list for the receiver's role check.
    let background = cfg!(any(windows,target_os = "macos"))
        && std::env::var_os("ORBIT_START_HIDDEN").as_deref() == Some(std::ffi::OsStr::new("1"));
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/Orbit-192.png"))
        .expect("bundled app icon");
    let options = eframe::NativeOptions {
        #[cfg(target_os = "macos")]
        event_loop_builder: background.then(|| {
            Box::new(|el: &mut eframe::EventLoopBuilder<eframe::UserEvent>| {
                use winit::platform::macos::EventLoopBuilderExtMacOS;
                el.with_activate_ignoring_other_apps(false);
            }) as eframe::EventLoopBuilderHook
        }),
        viewport: ViewportBuilder::default()
            .with_active(!background).with_visible(!(cfg!(windows) && background))
            .with_transparent(cfg!(target_os = "macos"))
            .with_app_id("orbit-switch")
            .with_icon(icon)
            .with_inner_size(if small { [920., 650.] } else { [1280., 816.] })
            .with_min_inner_size([916., 650.])
            .with_fullsize_content_view(true)
            .with_title_shown(false)
            .with_titlebar_shown(false),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Orbit",
        options,
        Box::new(move |cc| {
            #[cfg(target_os = "macos")]
            if background {
                let mtm = objc2::MainThreadMarker::new().expect("UI thread");
                objc2_app_kit::NSApplication::sharedApplication(mtm).hide(None);
            }
            Ok(Box::new(App::new(cc)))
        }),
    )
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
