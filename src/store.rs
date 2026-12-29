//! Store state is independent of the selected device. Only a current listing
//! can enter the existing on-device install and backup review flows.
use super::*;
use crate::homebrew::{Installed, Package};
use crate::panels::{brief, primary};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
mod actions;
mod art;
mod progress;
#[cfg(test)]
mod ui_tests;
pub(crate) mod updates;
mod usb;
mod views;
#[cfg(test)]
mod workflow_tests;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    stars: BTreeSet<String>,
    // Retain selections made in older versions until that exact release is verified.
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
    #[serde(default)]
    generation: Option<Generation>,
    name: String,
    key: String,
    date: u64,
    apps: Vec<Installed>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    thumbnails: BTreeMap<String, String>,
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
        Source::Orbit(_) => "last-orbit-usb-scan".into(),
        Source::Usb { product, pid, .. } => format!("{product}-{pid}-{}-{}", d.title, d.capacity),
    };
    format!("{:x}", Sha256::digest(label.as_bytes()))
}
impl Saved {
    fn clear_verified(&mut self, id: &str, sha: &str) -> bool {
        if self.queue.get(id).is_some_and(|queued| queued == sha) {
            self.queue.remove(id);
            return true;
        }
        false
    }
    fn clear_verified_changes(&mut self, changes: &[library::manage::Change]) -> bool {
        let mut changed = false;
        for change in changes {
            if let library::manage::Action::Release(pkg) = &change.action {
                changed |= self.clear_verified(pkg.id(), &pkg.asset.sha256);
            }
        }
        changed
    }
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
                    generation: d.source.generation(),
                    name,
                    key,
                    date: 0,
                    apps: vec![],
                    thumbnails: BTreeMap::new(),
                });
                self.profiles.len() - 1
            });
        let profile = &mut self.profiles[i];
        profile.generation = d.source.generation();
        profile.apps = apps.to_vec();
        for app in &mut profile.apps {
            app.icon = None;
        }
        profile.thumbnails = art::thumbnails(apps);
        profile.date = now();
        self.selected = i;
        self.limit_thumbnails();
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
    pub(super) receipt: Option<String>,
    active: Option<(String, library::Cancel)>,
    waiting: VecDeque<Package>,
    progress: String,
    art: art::Art,
    pub(super) reviewing: Option<String>,
    pub(super) applying: Option<String>,
    reviewed_release: Option<(&'static str, String)>,
    refreshed: u64,
    checking_downloads: bool,
    recheck_downloads: bool,
    saved_error: bool,
}
// Carry the operation through completion, even if the user changes tabs while
// the worker runs. Package plans can hold thousands of rows, so avoid cloning them.
pub(super) enum Operation {
    Inventory,
    Manage { advanced: bool },
    Review,
    Apply { complete: bool },
    Other,
}
pub(super) enum Event {
    Progress(String),
    Notice(String),
    ArchivesChecked,
    Finished(Box<Package>, Result<(), String>),
    Art(String, Option<ColorImage>),
    Details(String, art::Details),
}
impl Store {
    pub(super) fn capture_page(&mut self, view: &str) {
        self.manage = view == "manager";
        self.page = if view == "updates" {
            Page::Updates
        } else {
            Page::Library
        };
    }
    pub(super) fn load() -> Self {
        let mut s = Self::default();
        match fs::read(store_file()) {
            Ok(bytes) => match serde_json::from_slice::<Saved>(&bytes) {
                Ok(mut data) => {
                    data.limit_thumbnails();
                    s.data = data;
                }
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
    pub(super) fn begin(&mut self, task: &Task) -> Operation {
        use library::{manage::Action, package::Job};
        if !matches!(task, Task::Package(Job::Apply(_))) {
            self.reviewed_release = None;
            self.reviewing = None;
        }
        if matches!(task, Task::Manage(..) | Task::Package(_)) {
            self.receipt = None;
            self.message.clear();
        }
        match task {
            Task::Inventory(_) => Operation::Inventory,
            Task::Manage(..) => Operation::Manage {
                advanced: self.manage,
            },
            Task::Package(Job::Apply(plan)) => {
                self.applying = self.reviewing.take();
                Operation::Apply {
                    complete: plan.complete_selection(),
                }
            }
            Task::Package(job) => {
                let release = match job {
                    Job::Component(pkg) => Some(pkg.as_ref()),
                    Job::Release(change) => match &change.action {
                        Action::Release(pkg) => Some(pkg),
                        _ => None,
                    },
                    _ => None,
                };
                // Advanced also permits an assets-only review. Its UI does not
                // require the main executable selection used by store installs.
                self.reviewing = release.filter(|_| !self.manage).map(|p| p.id().into());
                self.reviewed_release = release.map(|p| (p.id(), p.asset.sha256.clone()));
                Operation::Review
            }
            _ => Operation::Other,
        }
    }
    pub(super) fn verified_changes(&mut self, changes: &[library::manage::Change]) {
        if self.data.clear_verified_changes(changes) {
            self.save();
        }
    }
    pub(super) fn finish_package(&mut self, complete: bool) {
        self.reviewing = None;
        self.applying = None;
        if let Some((id, sha)) = self.reviewed_release.take()
            && complete
            && self.data.clear_verified(id, &sha)
        {
            self.save();
        }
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
    pub(super) fn announce_updates(&mut self) {
        if !self.prefs.daily || !self.can_install() {
            return;
        }
        let count = self.update_count();
        if count == 0 {
            return;
        }
        self.notice = if count == 1 {
            "Homebrew · 1 update available".into()
        } else {
            format!("Homebrew · {count} updates available")
        };
        #[cfg(target_os = "macos")]
        if self.prefs.notifications {
            thread::spawn(|| {
                let _ = std::process::Command::new("/usr/bin/osascript")
                    .args([
                        "-e",
                        r#"display notification "Homebrew updates available" with title "Orbit""#,
                    ])
                    .status();
            });
        }
    }
    pub(super) fn open_store(&mut self) {
        let live = self.live().is_some();
        let s = &mut self.store;
        s.manage = false;
        s.cached = None;
        s.detail = None;
        if !self.browser.busy {
            s.reviewing = None;
        }
        if !s.initialized {
            s.initialized = true;
            s.page = if live || self.bench.homebrew_token().is_some() || !s.data.profiles.is_empty()
            {
                Page::Updates
            } else {
                Page::Discover
            };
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
        let refresh = now().saturating_sub(s.refreshed) > 900;
        self.check_saved_archives();
        if self.shot.is_none() && refresh && !self.browser.fetching {
            self.refresh_store();
        }
    }
    pub(crate) fn check_saved_archives(&mut self) {
        if self.store.checking_downloads {
            self.store.recheck_downloads = true;
            return;
        }
        let Some(Ok(catalog)) = &self.browser.catalog else {
            return;
        };
        let local: Vec<_> = catalog
            .iter()
            .filter(|p| {
                p.archive()
                    && p.executable_sha256.is_none()
                    && p.cached()
                    && (self
                        .store
                        .data
                        .downloads
                        .get(p.id())
                        .is_some_and(|d| d.sha == p.asset.sha256)
                        || self.store.data.queue.get(p.id()) == Some(&p.asset.sha256)
                        || self
                            .installed()
                            .iter()
                            .any(|a| p.matches(a) && a.checksum.is_some()))
            })
            .cloned()
            .collect();
        if local.is_empty() {
            return;
        }
        self.store.checking_downloads = true;
        self.background(move || {
            for pkg in local {
                // Missing or damaged files cannot supply a trusted match.
                // Saving, installing or exporting always verifies again.
                let _ = pkg.check_saved_archive();
            }
            Message::Store(Event::ArchivesChecked)
        });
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
            Event::ArchivesChecked => {
                s.checking_downloads = false;
                if let Some(Ok(packages)) = &mut self.browser.catalog {
                    for p in packages {
                        p.recall_archive();
                    }
                }
                if std::mem::take(&mut s.recheck_downloads) {
                    self.check_saved_archives();
                }
            }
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
                self.check_saved_archives();
                self.start_next();
            }
            Event::Art(url, pixels) => s.art.received(&self.ui_ctx, url, pixels),
            Event::Details(id, info) => s.art.details.insert(id, info).map(drop).unwrap_or(()),
        }
    }
    fn download(&mut self, p: &Package) {
        if !p.downloadable() {
            return;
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
        if !self.quick_ready() || self.offer(p) != actions::Offer::Install {
            return;
        }
        let change = Change {
            current: apps.iter().find(|a| p.matches(a)).cloned(),
            action: Action::Release(p.clone()),
        };
        if !p.components().is_empty() {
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

#[cfg(test)]
mod state_tests {
    use super::*;
    use library::{
        manage::{Action, Change},
        package::Job,
    };

    fn release(id: &str) -> Package {
        homebrew::bundled()
            .into_iter()
            .find(|p| p.id() == id)
            .unwrap()
    }

    #[test]
    fn verified_release_only_consumes_the_exact_legacy_selection() {
        let pkg = release("akira");
        let mut saved: Saved = serde_json::from_value(serde_json::json!({
            "queue": {"akira": "0".repeat(64), "another": pkg.asset.sha256},
            "stars": ["akira"],
            "downloads": {"akira": {
                "title": "Akira", "version": pkg.version,
                "sha": pkg.asset.sha256, "filename": pkg.asset.asset
            }}
        }))
        .unwrap();
        let changes = [Change {
            current: None,
            action: Action::Release(pkg.clone()),
        }];
        assert!(!saved.clear_verified_changes(&changes));
        assert_eq!(saved.queue.len(), 2);
        saved
            .queue
            .insert(pkg.id().into(), pkg.asset.sha256.clone());
        assert!(saved.clear_verified_changes(&changes));
        let saved: Saved = serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap();
        assert_eq!(saved.queue.len(), 1);
        assert_eq!(saved.queue["another"], pkg.asset.sha256);
        assert!(saved.stars.contains(pkg.id()));
        assert_eq!(saved.downloads[pkg.id()].sha, pkg.asset.sha256);
    }

    #[test]
    fn package_cleanup_requires_complete_selection_and_reviewed_digest() {
        let pkg = release("sphaira");
        let mut store = Store {
            saved_error: true,
            ..Default::default()
        };
        store
            .data
            .queue
            .insert(pkg.id().into(), pkg.asset.sha256.clone());
        let review = Task::Package(Job::Release(Box::new(Change {
            current: None,
            action: Action::Release(pkg.clone()),
        })));
        assert!(matches!(store.begin(&review), Operation::Review));
        assert_eq!(store.reviewing.as_deref(), Some(pkg.id()));
        store.finish_package(false);
        assert!(store.data.queue.contains_key(pkg.id()));
        assert!(store.reviewed_release.is_none());
        store.begin(&review);
        store.data.queue.insert(pkg.id().into(), "1".repeat(64));
        store.finish_package(true);
        assert_eq!(store.data.queue[pkg.id()], "1".repeat(64));
        store.manage = true;
        store
            .data
            .queue
            .insert(pkg.id().into(), pkg.asset.sha256.clone());
        store.begin(&review);
        assert!(store.reviewing.is_none());
        store.finish_package(true);
        assert!(store.data.queue.is_empty());
    }

    #[test]
    fn cancelled_package_cannot_clear_an_unrelated_selection() {
        let pkg = release("hbmenu");
        let mut store = Store {
            saved_error: true,
            ..Default::default()
        };
        store
            .data
            .queue
            .insert(pkg.id().into(), pkg.asset.sha256.clone());
        store.begin(&Task::Package(Job::Component(Box::new(pkg.clone()))));
        assert_eq!(store.reviewing.as_deref(), Some(pkg.id()));
        store.begin(&Task::Package(Job::Undo(PathBuf::from("example"))));
        store.finish_package(true);
        assert!(store.data.queue.contains_key(pkg.id()));
    }
}
