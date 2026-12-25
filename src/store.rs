//! Store state is independent of the selected device. Only a current listing
//! can enter the existing on-device install and backup review flows.
use super::*;
use crate::homebrew::{Installed, Package};
use crate::panels::{brief, primary};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
mod art;
mod views;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    stars: BTreeSet<String>,
    queue: BTreeMap<String, String>,
    downloads: BTreeMap<String, Download>,
    profiles: Vec<Profile>,
    selected: usize,
    first_seen: BTreeMap<String, u64>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Download {
    title: String,
    version: String,
    sha: String,
    filename: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct Profile {
    name: String,
    key: String,
    date: u64,
    apps: Vec<Installed>,
}
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn date(seconds: u64) -> String {
    if seconds == 0 {
        return "Unknown".into();
    }
    // Civil date from days since the Unix epoch.
    let z = (seconds / 86400).min(2932896) + 719468;
    let era = z / 146097;
    let d = z % 146097;
    let y = (d - d / 1460 + d / 36524 - d / 146096) / 365;
    let day = d - (365 * y + y / 4 - y / 100);
    let m = (5 * day + 2) / 153;
    let n = day - (153 * m + 2) / 5 + 1;
    let month = (m + 2) % 12;
    format!(
        "{} {n}, {}",
        [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"
        ][month as usize],
        era * 400 + y + u64::from(month < 2)
    )
}
fn store_file() -> PathBuf {
    config().with_file_name("Store.json")
}
fn profile_key(d: &Drive) -> String {
    use sha2::{Digest, Sha256};
    let label = match &d.source {
        Source::Local(root) => root.display().to_string(),
        Source::Usb { product, pid, .. } => format!("{product}-{pid}-{}-{}", d.title, d.capacity),
    };
    format!("{:x}", Sha256::digest(label.as_bytes()))
}
impl Saved {
    fn persist(&self) -> anyhow::Result<()> {
        let path = store_file();
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(tmp.as_file(), self)?;
        tmp.persist(path)?;
        Ok(())
    }
    fn remember(&mut self, d: &Drive, apps: &[Installed]) {
        let key = profile_key(d);
        let name = match &d.source {
            Source::Local(root) => root
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
            _ => d.source.label(),
        };
        let i = self
            .profiles
            .iter()
            .position(|p| p.key == key)
            .unwrap_or_else(|| {
                self.profiles.push(Profile {
                    name,
                    key,
                    date: 0,
                    apps: vec![],
                });
                self.profiles.len() - 1
            });
        let profile = &mut self.profiles[i];
        profile.apps = apps.to_vec();
        profile.date = now();
        self.selected = i;
    }
}
#[derive(Default, PartialEq, Eq, Copy, Clone, Debug)]
enum Page {
    #[default]
    Discover,
    Library,
    Updates,
    Downloads,
    Backups,
}
#[derive(Default)]
pub(super) struct Store {
    data: Saved,
    pub(super) manage: bool,
    page: Page,
    pub(super) detail: Option<String>,
    pub(super) cached: Option<Vec<Package>>,
    query: String,
    filter: usize,
    category: usize,
    sort: usize,
    author: Option<String>,
    rename: String,
    removing: bool,
    initialized: bool,
    pub(super) status: String,
    pub(super) message: String,
    active: Option<(String, library::Cancel)>,
    waiting: VecDeque<Package>,
    progress: String,
    art: art::Art,
    pub(super) reviewing: Option<String>,
    pub(super) applying: Option<String>,
    pub(super) prompt: bool,
    refreshed: u64,
    saved_error: bool,
}
pub(super) enum Event {
    Progress(String),
    Notice(String),
    Finished(Box<Package>, Result<(), String>),
    Art(String, Option<ColorImage>),
    Details(String, art::Details),
}
impl Store {
    pub(super) fn load() -> Self {
        let mut s = Self::default();
        match fs::read(store_file()) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(data) => s.data = data,
                Err(_) => s.saved_error = true,
            },
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => s.saved_error = true,
            _ => {}
        }
        s
    }
    fn save(&mut self) {
        if !self.saved_error
            && let Err(e) = self.data.persist()
        {
            self.message = format!("Could not save store preferences · {e}")
        }
    }
    pub(super) fn remember(&mut self, d: &Drive, apps: &[Installed]) {
        self.data.remember(d, apps);
        self.save();
    }
    pub(super) fn connected(&mut self) {
        self.prompt = !self.data.queue.is_empty();
    }
    pub(super) fn applying(&mut self, task: &Task) {
        if matches!(
            task,
            Task::Manage(..) | Task::Package(library::package::Job::Apply(_))
        ) {
            self.applying = self.reviewing.take();
        }
    }
    pub(super) fn installed(&mut self, success: bool) {
        if let Some(id) = self.applying.take()
            && success
        {
            self.data.queue.remove(&id);
            self.save();
            self.prompt = !self.data.queue.is_empty();
        }
    }
    pub(super) fn has_queue(&self) -> bool {
        !self.data.queue.is_empty()
    }
    pub(super) fn catalog_seen(&mut self, catalog: &[Package]) {
        for pkg in catalog {
            self.data
                .first_seen
                .entry(pkg.id().to_string())
                .or_insert_with(now);
        }
        self.save()
    }
}
impl App {
    pub(super) fn open_store(&mut self) {
        let s = &mut self.store;
        s.manage = false;
        s.cached = None;
        s.detail = None;
        s.reviewing = None;
        s.page = if s.prompt {
            Page::Downloads
        } else {
            Page::Discover
        };
        s.prompt = false;
        if !s.initialized {
            s.initialized = true;
            if self.browser.catalog.as_ref().is_none_or(Result::is_err) {
                let packages = if self.shot.is_some() {
                    homebrew::merge(vec![])
                } else {
                    homebrew::browsing_catalog()
                };
                self.browser.catalog = Some(Ok(packages));
                s.status = "Local catalog".into();
            }
        }
        if self.shot.is_none() && now().saturating_sub(s.refreshed) > 900 && !self.browser.fetching
        {
            self.refresh_store();
        }
    }
    fn refresh_store(&mut self) {
        if self.browser.fetching {
            return;
        }
        self.browser.fetching = true;
        self.store.refreshed = now();
        self.background(|| {
            Message::Catalog(homebrew::load_catalog(false).map_err(|e| e.to_string()))
        });
    }
    pub(super) fn store_event(&mut self, event: Event) {
        let s = &mut self.store;
        match event {
            Event::Progress(text) => s.progress = text,
            Event::Notice(text) => s.message = text,
            Event::Finished(pkg, result) => {
                s.active = None;
                s.progress.clear();
                s.message = match result {
                    Ok(()) => {
                        s.data.downloads.insert(
                            pkg.id().into(),
                            Download {
                                title: pkg.title.into(),
                                version: pkg.version.clone(),
                                sha: pkg.asset.sha256.clone(),
                                filename: pkg.asset.asset.clone(),
                            },
                        );
                        format!("{} · Download verified", pkg.title)
                    }
                    Err(e) => format!("{} · {e}", pkg.title),
                };
                s.save();
                self.start_next();
            }
            Event::Art(url, pixels) => s.art.received(&self.ui_ctx, url, pixels),
            Event::Details(id, info) => s.art.details.insert(id, info).map(drop).unwrap_or(()),
        }
    }
    fn download(&mut self, p: &Package, queue: bool) {
        if !p.downloadable() {
            return;
        }
        if queue {
            self.store
                .data
                .queue
                .insert(p.id().into(), p.asset.sha256.clone());
            self.store.message = format!("{} added to the install queue", p.title);
            self.store.save();
        }
        if self.store.waiting.iter().all(|q| q.id() != p.id())
            && !self
                .store
                .active
                .as_ref()
                .is_some_and(|(id, _)| id == p.id())
        {
            self.store.waiting.push_back(p.clone());
            self.start_next();
        }
    }
    fn start_next(&mut self) {
        if self.store.active.is_some() {
            return;
        }
        let Some(p) = self.store.waiting.pop_front() else {
            return;
        };
        let cancel = library::Cancel::default();
        self.store.active = Some((p.id().into(), cancel.clone()));
        self.store.progress = format!("Getting {}…", p.title);
        let tx = self.tx.clone();
        let ctx = self.ui_ctx.clone();
        self.background(move || {
            let progress = library::Progress {
                cancel: &cancel,
                update: &|msg| {
                    let _ = tx.send(Message::Store(Event::Progress(msg)));
                    ctx.request_repaint();
                },
            };
            let result = p
                .fetch(&progress)
                .and_then(|_| {
                    anyhow::ensure!(p.cached(), "Could not save to the download cache");
                    Ok(())
                })
                .map_err(|e| format!("{e:#}"));
            Message::Store(Event::Finished(Box::new(p), result))
        });
    }
    fn review_store(&mut self, p: &Package) {
        use library::manage::{Action, Change};
        let Some(list) = self.browser.listing.as_ref() else {
            return;
        };
        let Some(apps) = &list.installed else { return };
        if !self.can_install() || !p.available() {
            return;
        }
        let mut matches = apps.iter().filter(|a| p.matches(a));
        let current = matches.next().cloned();
        if matches.next().is_some()
            || current
                .as_ref()
                .is_some_and(|a| !p.identity(&a.title) || p.status(a) != "Update available")
        {
            self.store.message =
                "This app is already present. Use Library → Manage to review its installed files."
                    .into();
            return;
        }
        let change = Change {
            current,
            action: Action::Release(p.clone()),
        };
        self.store.manage = true;
        self.store.reviewing = Some(p.id().into());
        if !p.components().is_empty() && p.available() {
            self.run(Task::Package(library::package::Job::Component(Box::new(
                p.clone(),
            ))));
        } else if p.archive() {
            self.run(Task::Package(library::package::Job::Release(Box::new(
                change,
            ))));
        } else {
            self.browser.waiting = Some((
                Task::Manage(vec![change], true, Default::default()),
                format!("Review changes · {}", list.drive.source.label()),
            ));
        }
    }
}
impl Download {
    fn file(&self) -> Option<PathBuf> {
        if self.sha.len() != 64 || !self.sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let path = homebrew::cache().join(&self.sha);
        path.symlink_metadata().ok()?.is_file().then_some(path)
    }
}
fn export(file: PathBuf, dest: PathBuf, sha: &str) -> anyhow::Result<()> {
    let tmp = tempfile::NamedTempFile::new_in(dest.parent().unwrap())?;
    fs::copy(file, tmp.path())?;
    anyhow::ensure!(
        library::manage::digest(tmp.path())? == sha,
        "Checksum mismatch. Download the release again."
    );
    tmp.persist_noclobber(dest)?;
    Ok(())
}
