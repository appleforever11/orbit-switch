//! Storage diagnostics. Scans never write to the selected volume.
use super::*;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::Seek,
    process::Command,
    time::Instant,
};

#[derive(Clone, Debug)]
pub enum Request {
    Scan(bool),
    Benchmark,
    Config(PathBuf),
    Quarantine(Vec<Metadata>),
    Eject,
}
#[derive(Debug, Clone, serde::Serialize)]
pub struct Metadata {
    pub path: String,
    pub digest: String,
    pub size: u64,
}
#[derive(Debug, Default)]
pub struct Node {
    pub name: String,
    pub bytes: u64,
    pub children: Vec<usize>,
    pub parent: usize,
    pub folder: bool,
}

#[derive(Debug, Default, serde::Serialize)]
pub struct Report {
    pub filesystem: String,
    pub capacity: u64,
    pub free: u64,
    pub files: usize,
    pub folders: usize,
    pub skipped: usize,
    pub interrupted: bool,
    pub deep: bool,
    #[serde(skip)]
    pub nodes: Vec<Node>,
    pub categories: BTreeMap<String, u64>,
    pub findings: BTreeMap<String, Vec<String>>,
    pub metadata: Vec<Metadata>,
    pub config: Vec<String>,
    pub duplicates: u64,
    #[serde(skip)]
    sample: Option<(Folder, Entry)>,
}
impl Report {
    fn insert(&mut self, parent: usize, entry: &Entry) -> usize {
        let id = self.nodes.len();
        self.nodes[parent].children.push(id);
        self.nodes.push(Node {
            name: entry.name.clone(),
            parent,
            folder: entry.folder,
            bytes: if entry.folder { 0 } else { entry.size },
            children: Vec::new(),
        });
        id
    }
    // Children are always inserted after their parent.
    pub(crate) fn finish_map(&mut self) {
        for i in (0..self.nodes.len()).rev() {
            let mut children = std::mem::take(&mut self.nodes[i].children);
            children.sort_by_key(|&j| std::cmp::Reverse(self.nodes[j].bytes));
            self.nodes[i].children = children;
            if i != 0 {
                let parent = self.nodes[i].parent;
                self.nodes[parent].bytes += self.nodes[i].bytes;
            }
        }
    }
    fn add(&mut self, category: &str, msg: String) {
        self.findings.entry(category.into()).or_default().push(msg);
    }
}
fn filesystem(fs: &Fs<'_>) -> String {
    let Fs::Local(root) = fs else {
        return "USB / MTP · filesystem not exposed".into();
    };
    #[cfg(target_os = "macos")]
    let result = Command::new("/bin/df")
        .arg("-P")
        .arg(root)
        .output()
        .ok()
        .and_then(|out| {
            let dev = String::from_utf8_lossy(&out.stdout)
                .lines()
                .nth(1)?
                .split_whitespace()
                .next()?
                .to_string();
            if !dev.starts_with("/dev/") {
                return None;
            }
            let info = Command::new("/usr/sbin/diskutil")
                .arg("info")
                .arg(dev)
                .output()
                .ok()?;
            String::from_utf8_lossy(&info.stdout).lines().find_map(|l| {
                l.trim()
                    .strip_prefix("File System Personality:")
                    .map(|s| s.trim().to_owned())
            })
        });
    #[cfg(not(target_os = "macos"))]
    let result = Command::new("stat")
        .args(["-f", "-c", "%T"])
        .arg(root)
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned());
    result.unwrap_or_else(|| "Local filesystem · type unavailable".into())
}
pub(super) fn category(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or_default();
    if path.starts_with("jksv/")
        || path.starts_with("switch/checkpoint/saves/")
        || path.starts_with("checkpoint/saves/")
    {
        "Save exports"
    } else if path.starts_with("config/")
        || path.starts_with("switch/")
            && matches!(
                ext,
                "ini" | "cfg" | "json" | "toml" | "yaml" | "yml" | "conf" | "xml"
            )
    {
        "Configuration"
    } else if path.starts_with("nintendo/album/") || path.starts_with("nintendo 2/album/") {
        if ext == "mp4" {
            "Recordings"
        } else {
            "Screenshots"
        }
    } else if ext == "nro" {
        "Homebrew"
    } else if matches!(
        ext,
        "jpg"
            | "jpeg"
            | "png"
            | "mp3"
            | "flac"
            | "wav"
            | "m4a"
            | "mp4"
            | "mkv"
            | "mov"
            | "webm"
            | "epub"
            | "pdf"
    ) {
        "Personal media"
    } else if path.starts_with("switch/") {
        "App data"
    } else {
        "Other"
    }
}
// A single extracted game can contain thousands of USB objects per directory.
// Leave that subtree available in Files and on mounted cards.
fn archive_path(logical: &str) -> bool {
    let path = logical.to_ascii_lowercase();
    path == "switch/kaidump/dumps" || path.starts_with("switch/kaidump/dumps/")
}
fn registered_path(logical: &str) -> bool {
    logical == "nintendo/contents/registered"
        || logical.starts_with("nintendo/contents/registered/")
}
fn system_group(rel: &str) -> String {
    let path = rel.to_ascii_lowercase();
    if path.starts_with("backup/") {
        return "Backup/System backups".into();
    }
    let category = if path.contains("/nintendo/contents/registered/") {
        "Installed content"
    } else if path.contains("/nintendo/album/") {
        "Captures"
    } else if path.contains("/nintendo/save/") {
        "Save storage"
    } else if path.contains("/nintendo/") {
        "Other Nintendo data"
    } else {
        "System image and settings"
    };
    format!("emuMMC/{category}")
}
fn protected(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "create cache storage"
            | "saves"
            | "system"
            | "emummc"
            | "nand"
            | "prodinfo"
            | "keys"
            | "backup"
            | "registered"
    )
}
fn is_metadata(name: &str) -> bool {
    name == ".DS_Store" || name.starts_with("._") && name.len() > 2
}
fn metadata_file(path: &Path, rel: String) -> Result<Metadata> {
    let attr = path.symlink_metadata()?;
    ensure!(
        attr.is_file() && attr.len() <= 64 * 1024 * 1024,
        "Unexpected metadata type"
    );
    let mut header = [0; 8];
    fs::File::open(path)?.read_exact(&mut header)?;
    ensure!(
        if path.file_name().is_some_and(|n| n == ".DS_Store") {
            &header == b"\0\0\0\x01Bud1"
        } else {
            header == [0, 5, 22, 7, 0, 2, 0, 0]
        },
        "Unrecognized Finder metadata"
    );
    Ok(Metadata {
        path: rel,
        digest: manage::digest(path)?,
        size: attr.len(),
    })
}
fn hidden(dir: &Folder, rel: &str, r: &mut Report) -> Result<()> {
    for file in fs::read_dir(&dir.local)? {
        let f = file?;
        let name = f.file_name().to_string_lossy().into_owned();
        if !name.starts_with('.') {
            continue;
        }
        let path = format!("{rel}{name}");
        if matches!(name.as_str(), ".Spotlight-V100" | ".Trashes" | ".fseventsd") {
            r.add("System-managed folders", path);
        } else if is_metadata(&name) {
            match metadata_file(&f.path(), path.clone()) {
                Ok(item) => r.metadata.push(item),
                Err(_) => r.add("Unrecognized metadata · kept", path),
            }
        }
    }
    Ok(())
}
// Scan declared NRO image data in chunks. Literal references are advisory, not proof of linkage.
const LIBS: [&str; 10] = [
    "libdrako3d.so.1",
    "libSDL3.so.0",
    "libounce.so.1",
    "libstdc++.so.6",
    "libouncevk.so.1",
    "libouncevk-gl.so.1",
    "libvulkan.so.1",
    "libEGL.so.1",
    "libGLESv2.so.2",
    "libGL.so.1",
];
async fn references(
    fs: &Fs<'_>,
    folder: &Folder,
    file: &Entry,
    p: &Progress<'_>,
) -> Result<HashSet<&'static str>> {
    let header = inventory::slice(fs, folder, file, 0, 128).await?;
    let limit = u32::from_le_bytes(header[24..28].try_into()?) as u64;
    ensure!(
        &header[16..20] == b"NRO0" && (128..=file.size).contains(&limit),
        "Invalid image"
    );
    let mut found = HashSet::new();
    let mut offset = 0;
    while offset < limit {
        p.check()?;
        let n = (limit - offset).min(CHUNK as u64) as usize;
        let bytes = inventory::slice(fs, folder, file, offset, n).await?;
        for token in bytes
            .split(|b| *b == 0)
            .filter(|v| v.starts_with(b"lib") && v.len() < 32)
        {
            if let Some(name) = LIBS.iter().find(|name| name.as_bytes() == token) {
                found.insert(*name);
            }
        }
        if offset + n as u64 == limit {
            break;
        }
        offset += n as u64 - 32;
    }
    Ok(found)
}
fn folder_error(err: &anyhow::Error) -> bool {
    use mtp_rs::Error;
    match err.downcast_ref::<Error>() {
        Some(Error::Other { detail }) => detail == "GeneralError",
        Some(Error::AccessDenied | Error::NotFound | Error::StaleHandle) => true,
        _ => false,
    }
}

// Leave room for path lookups and for the last directory in a batch. This
// is a session refresh threshold, never a file count or transfer size limit.
const REFRESH_AFTER: usize = 1200;
pub(super) struct MapReader {
    device: Option<MtpDevice>,
    store: Option<Storage>,
    handles: HashMap<String, ObjectHandle>,
    objects: usize,
}

impl MapReader {
    pub(super) fn new(device: MtpDevice) -> Self {
        Self {
            device: Some(device),
            store: None,
            handles: HashMap::new(),
            objects: 0,
        }
    }
    pub(super) fn finish(self) -> Option<MtpDevice> {
        self.device
    }
    async fn select(&mut self, drive: &Drive) -> Result<()> {
        let device = self.device.as_ref().context("USB closed")?;
        self.store = Some(
            device
                .storages()
                .await?
                .into_iter()
                .find(|s| {
                    s.id() == StorageId(drive.id)
                        && s.info().total_capacity == drive.capacity
                        && s.info().description == drive.title
                })
                .context("Storage changed. Refresh the list.")?,
        );
        Ok(())
    }
    pub(super) async fn run(
        &mut self,
        mut drive: Drive,
        deep: bool,
        p: &Progress<'_>,
    ) -> Result<Output> {
        ensure!(drive.is_sd(), "Select the microSD volume");
        self.select(&drive).await?;
        drive.free = self.store.as_ref().unwrap().info().free_space;
        let report = scan_tree(ScanInput::Batches(self), &drive, deep, p).await?;
        Ok(Output::Storage(drive, Box::new(report)))
    }
    async fn renew(&mut self, drive: &Drive) -> Result<()> {
        let Source::Usb { location, .. } = drive.source else {
            bail!("USB source required")
        };
        self.store = None;
        self.device.take().context("USB closed")?.close().await?;
        ensure!(
            discover()?.contains(&drive.source),
            "USB device disconnected"
        );
        self.device = Some(
            MtpDevice::builder()
                .timeout(Duration::from_secs(15))
                .open_by_location(location)
                .await?,
        );
        self.handles.clear();
        self.objects = 0;
        self.select(drive).await
    }
    // Report only aggregate sizes for macOS housekeeping. Never pass hidden
    // entries to ordinary file transfer, backup or duplicate detection.
    // These subtrees are for accounting only. Do not feed them into the file
    // browser's maintenance, hashing, duplicate, or settings workflows.
    async fn system_sizes(
        &mut self,
        drive: &Drive,
        report: &mut Report,
        token: &mtp_rs::CancelToken,
        p: &Progress<'_>,
    ) -> Result<()> {
        let mut todo = vec![String::new()];
        let mut totals = BTreeMap::<String, u64>::new();
        let mut dirs = 0usize;
        let mut files = 0usize;
        let mut skipped = 0;
        let mut last = Instant::now();
        while let Some(rel) = todo.pop() {
            p.check()?;
            if self.objects >= REFRESH_AFTER {
                self.renew(drive).await?;
            }
            let parent = if rel.is_empty() {
                None
            } else {
                Some(self.lookup(&rel, token).await?)
            };
            let store = self.store.as_ref().context("Storage closed")?;
            let listing = match store.collect_objects_with_cancel(parent, Some(token)).await {
                Ok(v) => v,
                Err(
                    mtp_rs::Error::AccessDenied
                    | mtp_rs::Error::NotFound
                    | mtp_rs::Error::StaleHandle,
                ) => {
                    skipped += 1;
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            self.objects += listing.objects.len();
            skipped += listing.skipped.len();
            if !rel.is_empty() {
                dirs += 1;
            }
            if last.elapsed() > Duration::from_millis(250) {
                (p.update)(format!(
                    "Measuring emuMMC and backup folders · {files} files"
                ));
                last = Instant::now();
            }
            let group = system_group(&rel);
            for item in listing.objects {
                let name = item.filename.clone();
                if rel.is_empty() {
                    if item.is_folder()
                        && matches!(name.to_ascii_lowercase().as_str(), "emummc" | "backup")
                    {
                        todo.push(format!("{name}/"));
                    }
                    continue;
                }
                if item.is_folder() {
                    if !allowed_name(&name)
                        || matches!(
                            name.to_ascii_lowercase().as_str(),
                            "keys" | "nand" | "prodinfo"
                        )
                        || rel.matches('/').count() >= 64
                        || dirs + todo.len() > 50000
                    {
                        skipped += 1;
                        continue;
                    }
                    todo.push(format!("{rel}{name}/"));
                } else {
                    let value = totals.entry(group.clone()).or_default();
                    *value = value
                        .checked_add(item.size)
                        .context("Invalid system size")?;
                    files += 1;
                }
            }
        }
        report.files += files;
        report.folders += dirs;
        report.skipped += skipped;
        for (group, bytes) in totals {
            if bytes == 0 {
                continue;
            }
            let mut parent = 0;
            let mut parts = group.split('/').peekable();
            while let Some(name) = parts.next() {
                let folder = parts.peek().is_some();
                let found =
                    report.nodes[parent].children.iter().copied().find(|&i| {
                        report.nodes[i].name == name && report.nodes[i].folder == folder
                    });
                parent = found.unwrap_or_else(|| {
                    report.insert(
                        parent,
                        &Entry {
                            name: name.into(),
                            size: bytes,
                            id: None,
                            folder,
                        },
                    )
                });
            }
            *report.categories.entry(group).or_default() += bytes;
        }
        Ok(())
    }
    async fn mac_sizes(
        &mut self,
        report: &mut Report,
        token: &mtp_rs::CancelToken,
        p: &Progress<'_>,
    ) -> Result<()> {
        let store = self.store.as_ref().context("Storage closed")?;
        let roots = store.list_objects_with_cancel(None, Some(token)).await?;
        self.objects += roots.len();
        for entry in roots.into_iter().filter(|e| e.is_folder()) {
            let label = match entry.filename.as_str() {
                ".Spotlight-V100" => "Spotlight index",
                ".Trashes" => "Mac Trash",
                ".fseventsd" => "Mac file events",
                _ => continue,
            };
            let mut bytes = 0u64;
            let mut count = 0;
            let mut todo = vec![entry.handle];
            let mut seen = HashSet::new();
            while let Some(handle) = todo.pop() {
                p.check()?;
                if self.objects >= REFRESH_AFTER || !seen.insert(handle) {
                    report.add("Incomplete Mac folder totals", label.into());
                    report.skipped += 1;
                    break;
                }
                let list = match store
                    .collect_objects_with_cancel(Some(handle), Some(token))
                    .await
                {
                    Ok(v) => v,
                    Err(
                        e @ (mtp_rs::Error::Cancelled
                        | mtp_rs::Error::Disconnected
                        | mtp_rs::Error::Timeout),
                    ) => return Err(e.into()),
                    Err(_) => {
                        report.skipped += 1;
                        report.add("Incomplete Mac folder totals", label.into());
                        continue;
                    }
                };
                self.objects += list.objects.len();
                report.skipped += list.skipped.len();
                for item in list.objects {
                    if item.is_folder() {
                        todo.push(item.handle);
                    } else {
                        bytes = bytes.checked_add(item.size).context("Invalid size")?;
                        count += 1;
                    }
                }
            }
            if bytes > 0 {
                report.files += count;
                report.insert(
                    0,
                    &Entry {
                        name: label.to_owned(),
                        size: bytes,
                        id: None,
                        folder: false,
                    },
                );
                *report
                    .categories
                    .entry("Mac system folders".into())
                    .or_default() += bytes;
            }
        }
        Ok(())
    }
    // Object handles expire on CloseSession. Rebuild only the ancestor paths needed
    // by the remaining queue, caching siblings from each directory listing.
    async fn lookup(&mut self, rel: &str, token: &mtp_rs::CancelToken) -> Result<ObjectHandle> {
        let fs = Fs::Remote(self.store.as_ref().context("Storage closed")?);
        let mut at = resolve(&fs, &[]).await?;
        let mut prefix = String::new();
        for part in rel.trim_end_matches('/').split('/') {
            let next = format!("{prefix}{part}/");
            if !self.handles.contains_key(&next) {
                let entries = list_with_cancel(&fs, &at, Some(token)).await?;
                self.objects += entries.len();
                for e in entries.into_iter().filter(|e| e.folder) {
                    if let Some(id) = e.id {
                        self.handles.insert(format!("{prefix}{}/", e.name), id);
                    }
                }
            }
            at.parent = Some(
                *self
                    .handles
                    .get(&next)
                    .context("Folder changed during scan")?,
            );
            prefix = next;
        }
        at.parent.context("Missing folder")
    }
}

enum ScanInput<'a> {
    Fixed(&'a Fs<'a>),
    Batches(&'a mut MapReader),
}
impl ScanInput<'_> {
    fn fs(&self) -> Result<Fs<'_>> {
        match self {
            Self::Fixed(fs) => Ok(**fs),
            Self::Batches(reader) => Ok(Fs::Remote(
                reader.store.as_ref().context("USB storage closed")?,
            )),
        }
    }
}

async fn scan(fs: &Fs<'_>, drive: &Drive, deep: bool, p: &Progress<'_>) -> Result<Report> {
    scan_tree(ScanInput::Fixed(fs), drive, deep, p).await
}
async fn scan_tree(
    mut input: ScanInput<'_>,
    drive: &Drive,
    deep: bool,
    p: &Progress<'_>,
) -> Result<Report> {
    let fs = &input.fs()?;
    let mut r = Report {
        nodes: vec![Node {
            folder: true,
            ..Default::default()
        }],
        capacity: drive.capacity,
        free: drive.free,
        deep,
        filesystem: filesystem(fs),
        ..Default::default()
    };
    let direct = manage::app_root(fs).is_empty();
    let mut todo =
        std::collections::VecDeque::from([(resolve(fs, &[]).await?, String::new(), 0, 0)]);
    let mut seen = HashSet::new();
    let mut sizes: HashMap<u64, Vec<(Folder, Entry, String)>> = HashMap::new();
    let mut paths = HashSet::new();
    let mut libs = vec![];
    let mut large = vec![];
    let mut apps = vec![];
    let mut last = Instant::now();
    let token = mtp_rs::CancelToken::from_arc(p.cancel.clone());
    while let Some((mut dir, rel, depth, parent)) = todo.pop_front() {
        p.check()?;
        if last.elapsed() >= Duration::from_millis(150) {
            (p.update)(format!(
                "Scanning · {} files · {} folders",
                r.files, r.folders
            ));
            last = Instant::now();
        }
        #[cfg(test)]
        if std::env::var_os("ORBIT_TRACE_SCAN").is_some() {
            eprintln!("directory {} {} {rel}", r.files, r.folders);
        }
        if let ScanInput::Batches(reader) = &mut input {
            if reader.objects >= REFRESH_AFTER {
                reader.renew(drive).await?;
                seen.clear();
                dir.parent = None;
                for (folder, ..) in &mut todo {
                    folder.parent = None;
                }
            }
            if depth > 0 && dir.parent.is_none() {
                dir.parent = Some(reader.lookup(&rel, &token).await?);
            }
        }
        let fs = &input.fs()?;
        let mut listing = list_with_cancel(fs, &dir, Some(&token)).await;
        let usb = matches!(fs, Fs::Remote(_));
        if usb && depth > 0 && listing.as_ref().is_err_and(folder_error) {
            p.check()?;
            listing = list_with_cancel(fs, &dir, Some(&token)).await;
        }
        let entries = match listing {
            Ok(e) => e,
            Err(err)
                if depth > 0
                    && usb
                    && matches!(
                        err.downcast_ref::<mtp_rs::Error>(),
                        Some(mtp_rs::Error::Timeout)
                    ) =>
            {
                p.check()?;
                r.add("Unreadable", format!("{rel} · USB timed out"));
                r.add(
                    "Not scanned after timeout",
                    format!("{} folders pending", todo.len()),
                );
                r.skipped += 1 + todo.len();
                for pending in std::iter::once(parent).chain(todo.iter().map(|t| t.3)) {
                    let container = r.nodes[pending].parent;
                    r.nodes[container].children.retain(|&id| id != pending);
                }
                r.finish_map();
                r.interrupted = true;
                r.deep = false;
                return Ok(r);
            }
            Err(err) if depth > 0 && (!usb || folder_error(&err)) => {
                #[cfg(test)]
                if std::env::var_os("ORBIT_TRACE_SCAN").is_some() {
                    eprintln!("failed {rel} {err}");
                }
                p.check()?;
                // Never show an unreadable directory as an empty one.
                let container = r.nodes[parent].parent;
                r.nodes[container].children.retain(|&id| id != parent);
                r.skipped += 1;
                r.add("Unreadable", format!("{rel} · {err}"));
                continue;
            }
            Err(err) => return Err(err),
        };
        if let ScanInput::Batches(reader) = &mut input {
            reader.objects += entries.len();
        }
        let fs = &input.fs()?;
        let mut empty = entries.is_empty();
        if matches!(fs, Fs::Local(_)) {
            if hidden(&dir, &rel, &mut r).is_err() {
                r.skipped += 1;
            }
            if empty {
                empty = fs::read_dir(&dir.local)?.next().is_none();
            }
        }
        let logical = if direct {
            format!("switch/{rel}")
        } else {
            rel.clone()
        }
        .to_lowercase();
        let sizes_only = matches!(input, ScanInput::Batches(_)) && registered_path(&logical);
        if !sizes_only && empty && depth > 0 {
            r.add("Empty folders", rel.clone());
        }
        if !sizes_only
            && logical.starts_with("switch/")
            && logical.matches('/').count() == 2
            && !entries.iter().any(Entry::is_app)
        {
            r.add("App folders without NRO", rel.clone());
        }
        for entry in entries {
            p.check()?;
            if entry.name.eq_ignore_ascii_case("Create cache storage") {
                r.skipped += 1;
                continue;
            }
            let path = format!("{rel}{}", entry.name);
            let lower = format!("{logical}{}", entry.name.to_lowercase());
            if entry.folder {
                if matches!(fs, Fs::Remote(_)) && archive_path(&lower) {
                    r.skipped += 1;
                    r.add(
                        "Large archives · use Orbit on the console or a card reader",
                        path,
                    );
                    continue;
                }
                if depth == 0
                    && matches!(input, ScanInput::Batches(_))
                    && matches!(lower.as_str(), "emummc" | "backup")
                {
                    continue;
                }
                if depth >= 64
                    || entry.id.is_some_and(|id| !seen.insert(id))
                    || protected(&entry.name)
                        && (depth == 0 || entry.name.eq_ignore_ascii_case("Create cache storage"))
                    || lower.ends_with("/contents/registered")
                        && !(matches!(input, ScanInput::Batches(_)) && registered_path(&lower))
                {
                    r.skipped += 1;
                    r.add("Excluded folders", path);
                    continue;
                }
                if lower.starts_with("switch/") {
                    paths.insert(lower.clone());
                }
                r.folders += 1;
                todo.push_back((
                    Folder {
                        local: dir.local.join(&entry.name),
                        parent: entry.id,
                    },
                    format!("{path}/"),
                    depth + 1,
                    r.insert(parent, &entry),
                ));
                continue;
            }
            r.insert(parent, &entry);
            r.files += 1;
            if sizes_only {
                let category = "Nintendo registered content";
                *r.categories.entry(category.into()).or_default() += entry.size;
                continue;
            }
            let group = category(&lower);
            *r.categories.entry(group.into()).or_default() += entry.size;
            if group == "Configuration" {
                r.config.push(path.clone());
            }
            if lower.starts_with("switch/") || lower.starts_with("kaihen/lib/") {
                paths.insert(lower.clone());
            }
            if entry.is_app() {
                apps.push(lower.clone());
                let header = if entry.size >= 128 {
                    Some(inventory::slice(fs, &dir, &entry, 0, 128).await)
                } else {
                    None
                };
                let ok = header
                    .as_ref()
                    .and_then(|v| v.as_ref().ok())
                    .is_some_and(|buf| {
                        &buf[16..20] == b"NRO0"
                            && (128..=entry.size).contains(
                                &(u32::from_le_bytes(buf[24..28].try_into().unwrap()) as u64),
                            )
                    });
                if ok && deep && !direct {
                    (p.update)(format!("Checking libraries · {path}"));
                    match references(fs, &dir, &entry, p).await {
                        Ok(names) => {
                            for name in names {
                                libs.push((path.clone(), name));
                            }
                        }
                        Err(_) => {
                            p.check()?;
                            r.add("Library check unavailable", path.clone());
                        }
                    }
                }
                if matches!(header, Some(Err(_))) {
                    r.add("NRO header check unavailable", path.clone());
                } else if !ok {
                    r.add("Invalid NRO headers", path.clone());
                }
                if entry.size > 0 && r.sample.as_ref().is_none_or(|(_, e)| entry.size > e.size) {
                    r.sample = Some((dir.clone(), entry.clone()));
                }
            }
            if lower.ends_with(".part")
                || lower.ends_with(".partial")
                || lower.ends_with(".crdownload")
                || (entry.name.starts_with("orbit-") && lower.ends_with(".old"))
            {
                r.add("Possible interrupted transfers", path.clone());
            }
            if entry.size >= 100_000_000 {
                large.push((entry.size, path.clone()));
            }
            if deep && entry.size > 0 {
                sizes
                    .entry(entry.size)
                    .or_default()
                    .push((dir.clone(), entry, path));
            }
        }
    }
    p.check()?;
    if let ScanInput::Batches(reader) = &mut input {
        reader.renew(drive).await?;
        if let Err(e) = reader.mac_sizes(&mut r, &token, p).await {
            p.check()?;
            if !matches!(
                e.downcast_ref::<mtp_rs::Error>(),
                Some(mtp_rs::Error::Timeout)
            ) {
                return Err(e);
            }
            r.add("Unreadable", "Mac system folders · USB timed out".into());
            r.interrupted = true;
            r.skipped += 1;
            r.finish_map();
            return Ok(r);
        }
        if let Err(e) = reader.system_sizes(drive, &mut r, &token, p).await {
            p.check()?;
            r.skipped += 1;
            r.interrupted = true;
            r.add("Incomplete system folder totals", e.to_string());
        }
    }
    r.finish_map();
    large.sort_by(|a, b| b.cmp(a));
    for (size, path) in large {
        r.add("Large files · 100 MB+", format!("{} · {path}", units(size)));
    }
    libs.sort();
    for (file, name) in libs {
        let lib = format!("kaihen/lib/{name}");
        if !paths.contains(&lib.to_lowercase()) {
            r.add(
                "Possible missing shared libraries",
                format!("{file} · {lib}"),
            );
        }
    }
    for app in apps {
        for expected in crate::homebrew::asset_hints(&app) {
            if !paths.contains(&expected.to_lowercase()) {
                r.add("Possible missing package assets", expected);
            }
        }
    }
    let mut files = HashMap::<String, Entry>::new();
    for (size, group) in sizes.into_iter().filter(|(_, g)| g.len() > 1) {
        let mut hashes: HashMap<String, Vec<String>> = HashMap::new();
        for (mut dir, mut e, path) in group {
            p.check()?;
            // Hash only current handles after a session change, and reject
            // files whose name or size changed since the inventory pass.
            if let ScanInput::Batches(reader) = &mut input {
                if reader.objects >= REFRESH_AFTER {
                    reader.renew(drive).await?;
                    files.clear();
                }
                dir.parent = match path.rsplit_once('/') {
                    None => None,
                    Some((rel, _)) => Some(reader.lookup(rel, &token).await?),
                };
                if !files.contains_key(&path) {
                    let fs = Fs::Remote(reader.store.as_ref().context("USB storage closed")?);
                    let entries = list_with_cancel(&fs, &dir, Some(&token)).await?;
                    reader.objects += entries.len();
                    let prefix = &path[..path.len() - e.name.len()];
                    for item in entries.into_iter().filter(|item| !item.folder) {
                        files.insert(format!("{prefix}{}", item.name), item);
                    }
                }
                e = files
                    .remove(&path)
                    .filter(|item| item.size == size)
                    .context("File changed during scan")?;
            }
            let update = |msg: String| (p.update)(format!("Duplicates · {path} · {msg}"));
            let sha = inventory::checksum(
                &input.fs()?,
                &dir,
                &e,
                &Progress {
                    cancel: p.cancel,
                    update: &update,
                },
            )
            .await?;
            hashes.entry(sha).or_default().push(path);
        }
        for names in hashes.values().filter(|v| v.len() > 1) {
            r.duplicates += size * (names.len() as u64 - 1);
            r.add(
                "Identical contents",
                format!("{} each · {}", units(size), names.join("  =  ")),
            );
        }
    }
    r.metadata.sort_by(|a, b| a.path.cmp(&b.path));
    r.config.sort();
    Ok(r)
}
fn quarantine(root: &Path, items: &[Metadata], dest: &Path, p: &Progress<'_>) -> Result<String> {
    ensure!(!items.is_empty(), "Nothing selected");
    let ancestor = dest
        .ancestors()
        .find(|a| a.exists())
        .context("Missing recovery location")?;
    ensure!(
        !ancestor.canonicalize()?.starts_with(root.canonicalize()?),
        "Recovery must be outside the scan root"
    );
    fs::create_dir_all(dest)?;
    ensure!(
        !dest.canonicalize()?.starts_with(root.canonicalize()?),
        "Choose a backup folder outside the scan root"
    );
    let batch = tempfile::Builder::new()
        .prefix("Orbit Metadata ")
        .tempdir_in(dest)?;
    let mut files = vec![];
    for item in items {
        p.check()?;
        let parts = item.path.split('/').map(String::from).collect::<Vec<_>>();
        let (name, parents) = parts.split_last().context("Missing filename")?;
        ensure!(
            is_metadata(name) && valid_name(name) && parents.iter().all(|n| allowed_name(n)),
            "Invalid cleanup selection"
        );
        let file = local_folder(root, parents)?.join(name);
        ensure!(
            metadata_file(&file, item.path.clone())?.digest == item.digest,
            "Metadata changed. Scan again."
        );
        let backup = batch.path().join(&item.path);
        fs::create_dir_all(backup.parent().unwrap())?;
        Upload::open(&file)?.write_new(&backup, p)?;
        ensure!(manage::digest(&backup)? == item.digest, "Backup mismatch");
        files.push((file, item));
    }
    p.check()?;
    let vault = batch.keep();
    for (file, item) in files {
        ensure!(
            manage::digest(&file)? == item.digest,
            "Metadata changed. Recovery at {}",
            vault.display()
        );
        fs::remove_file(file).with_context(|| format!("Recovery at {}", vault.display()))?;
    }
    Ok(format!(
        "Moved {} metadata files to {}",
        items.len(),
        vault.display()
    ))
}
async fn config(fs: &Fs<'_>, drive: &Drive, dest: &Path, p: &Progress<'_>) -> Result<String> {
    if let Fs::Local(root) = fs {
        ensure!(
            !dest.canonicalize()?.starts_with(root.canonicalize()?),
            "Select a separate destination"
        );
    }
    let report = scan(fs, drive, false, p).await?;
    ensure!(
        !report.findings.contains_key("Unreadable"),
        "Some folders could not be read. Check Findings before backing up settings."
    );
    let files = report.config;
    ensure!(!files.is_empty(), "No configuration files found");
    let temp = tempfile::Builder::new()
        .prefix("Orbit Configuration ")
        .tempdir_in(dest)?;
    let mut hashes = BTreeMap::new();
    for path in &files {
        p.check()?;
        let mut parts = path.split('/').map(String::from).collect::<Vec<_>>();
        let name = parts.pop().unwrap();
        let dir = resolve(fs, &parts).await?;
        let entry = list(fs, &dir)
            .await?
            .into_iter()
            .find(|e| e.name == name && !e.folder)
            .context("Configuration changed")?;
        let sha = inventory::checksum(fs, &dir, &entry, p).await?;
        let file = temp.path().join(path);
        let parent = file.parent().unwrap();
        fs::create_dir_all(parent)?;
        export(fs, &dir, entry, parent.to_owned(), p).await?;
        ensure!(
            manage::digest(&file)? == sha,
            "Configuration readback mismatch"
        );
        hashes.insert(path, sha);
    }
    serde_json::to_writer_pretty(
        fs::File::create_new(temp.path().join("SHA256.json"))?,
        &hashes,
    )?;
    let dir = temp.keep();
    let _ = (|| -> Result<()> {
        let index = crate::config().with_file_name("Configuration Backups");
        fs::create_dir_all(&index)?;
        serde_json::to_writer(
            fs::File::create_new(index.join(dir.file_name().unwrap()))?,
            &dir,
        )?;
        Ok(())
    })();
    Ok(format!(
        "Verified {} settings files · {}",
        files.len(),
        dir.display()
    ))
}
fn speed(bytes: u64, t: Instant) -> String {
    format!(
        "{}/s",
        units((bytes as f64 / t.elapsed().as_secs_f64().max(0.001)) as u64)
    )
}
async fn benchmark(fs: &Fs<'_>, drive: &Drive, p: &Progress<'_>) -> Result<String> {
    if let Fs::Local(root) = fs
        && drive.writable
    {
        ensure!(
            fs2::available_space(root)? > 128 * 1024 * 1024,
            "Need 128 MiB free for this temporary test"
        );
        let mut temp = tempfile::NamedTempFile::new_in(root)?;
        let mut bytes = vec![0u8; CHUNK];
        getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("No sample data"))?;
        let start = Instant::now();
        for _ in 0..32 {
            p.check()?;
            temp.write_all(&bytes)?;
        }
        temp.as_file().sync_all()?;
        let write = speed(32 * CHUNK as u64, start);
        temp.rewind()?;
        let mut buf = vec![0u8; CHUNK];
        let start = Instant::now();
        for _ in 0..32 {
            p.check()?;
            temp.read_exact(&mut buf)?;
            ensure!(buf == bytes, "Readback mismatch");
        }
        return Ok(format!(
            "32 MiB verified · write {write} · read {} · cache may affect results",
            speed(32 * CHUNK as u64, start)
        ));
    }
    let (dir, e) = if matches!(fs, Fs::Remote(_)) {
        let root = resolve(fs, &manage::app_root(fs)).await?;
        let apps = inventory::scan(fs, root, &[], p).await?;
        let app = apps
            .iter()
            .max_by_key(|app| app.size)
            .context("No accessible NRO for a read test")?;
        let mut parts = app
            .path
            .trim_start_matches('/')
            .split('/')
            .map(String::from)
            .collect::<Vec<_>>();
        let name = parts.pop().context("Missing name")?;
        let dir = resolve(fs, &parts).await?;
        let entry = list(fs, &dir)
            .await?
            .into_iter()
            .find(|e| e.name == name && !e.folder)
            .context("App changed")?;
        (dir, entry)
    } else {
        scan(fs, drive, false, p)
            .await?
            .sample
            .context("No accessible NRO for a read test")?
    };
    let t = Instant::now();
    inventory::checksum(fs, &dir, &e, p).await?;
    Ok(format!(
        "Read and hash · {} · {}",
        units(e.size),
        speed(e.size, t)
    ))
}
pub fn ejectable(root: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::MetadataExt;
        root.parent() == Some(Path::new("/Volumes"))
            && fs::metadata(root)
                .is_ok_and(|m| fs::metadata("/Volumes").is_ok_and(|v| v.dev() != m.dev()))
            && root.canonicalize().is_ok_and(|p| p == root)
    }
    #[cfg(not(target_os = "macos"))]
    {
        root.canonicalize().is_ok_and(|p| p == root)
            && ["/mnt", "/media", "/run/media"]
                .iter()
                .any(|dir| root.starts_with(dir))
            && Command::new("mountpoint")
                .arg("-q")
                .arg(root)
                .status()
                .is_ok_and(|s| s.success())
    }
}
fn eject(root: &Path) -> Result<()> {
    ensure!(
        ejectable(root),
        "Choose the root of a mounted external card"
    );
    #[cfg(target_os = "macos")]
    let out = Command::new("/usr/sbin/diskutil")
        .arg("eject")
        .arg(root)
        .output()?;
    #[cfg(not(target_os = "macos"))]
    let out = Command::new("umount").arg(root).output()?;
    ensure!(
        out.status.success(),
        "Could not eject. Close open files and retry. {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(())
}
pub(super) async fn run(
    fs: &Fs<'_>,
    drive: Drive,
    op: Request,
    p: &Progress<'_>,
) -> Result<Output> {
    if matches!(fs, Fs::Remote(_)) {
        ensure!(
            drive.is_sd(),
            "Select the microSD volume. Virtual storage is excluded."
        );
    }
    let msg = match op {
        Request::Scan(deep) => {
            return Ok(Output::Storage(
                drive.clone(),
                Box::new(scan(fs, &drive, deep, p).await?),
            ));
        }
        Request::Config(path) => config(fs, &drive, &path, p).await?,
        Request::Benchmark => benchmark(fs, &drive, p).await?,
        Request::Quarantine(items) => {
            let Fs::Local(root) = fs else {
                bail!("Use a card reader for metadata cleanup")
            };
            ensure!(drive.writable, "Read-only volume");
            quarantine(
                root,
                &items,
                &crate::config().with_file_name("Metadata Recovery"),
                p,
            )?
        }
        Request::Eject => {
            let Fs::Local(root) = fs else {
                bail!("Use the Finder volume controls")
            };
            eject(root)?;
            return Ok(Output::Ejected);
        }
    };
    Ok(Output::StorageResult(msg))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn size_buckets_hide_individual_names() {
        for (path, group) in [
            (
                "emuMMC/SD00/Nintendo/Contents/registered/000000de/",
                "emuMMC/Installed content",
            ),
            ("emuMMC/RAW1/Nintendo/Album/2026/", "emuMMC/Captures"),
            ("emuMMC/SD00/Nintendo/save/", "emuMMC/Save storage"),
            ("emuMMC/SD00/", "emuMMC/System image and settings"),
            ("backup/serial/", "Backup/System backups"),
        ] {
            assert_eq!(system_group(path), group);
        }
    }
    #[test]
    fn folder_errors_exclude_transport_failures() {
        use mtp_rs::Error;
        assert!(folder_error(
            &Error::Other {
                detail: "GeneralError".into()
            }
            .into()
        ));
        assert!(!folder_error(&Error::Disconnected.into()));
        assert!(!folder_error(&Error::Cancelled.into()));
    }
    #[test]
    fn archive_metadata_scope() {
        assert!(archive_path("switch/KaiDump/dumps"));
        assert!(archive_path("switch/KaiDump/dumps/test/file"));
        assert!(!archive_path("switch/kaidump/dumps-other"));
        assert!(!registered_path("nintendo/contents/registered-other"));
    }
    #[test]
    fn diagnostics_and_backup() -> Result<()> {
        let card = tempfile::tempdir()?;
        let mac = tempfile::tempdir()?;
        let root = card.path();
        fs::create_dir_all(root.join("switch/empty"))?;
        fs::create_dir_all(root.join("switch/test"))?;
        fs::create_dir_all(root.join("JKSV/game"))?;
        fs::write(root.join("JKSV/game/export"), b"save")?;
        fs::write(root.join("switch/test/settings.ini"), b"abc")?;
        fs::write(root.join("switch/test/damaged.nro"), b"bad")?;
        let mut nro = [0; 128];
        nro[16..20].copy_from_slice(b"NRO0");
        nro[24] = 128;
        nro[40..52].copy_from_slice(b"libSDL3.so.0");
        fs::write(root.join("switch/test/test.nro"), nro)?;
        fs::write(root.join("test.part"), b"abc")?;
        fs::File::create(root.join("big.bin"))?.set_len(100_000_001)?;
        std::os::unix::fs::symlink(mac.path(), root.join("external"))?;
        fs::write(mac.path().join("outside.nro"), b"abc")?;
        let flag = Cancel::default();
        let p = Progress {
            cancel: &flag,
            update: &|_| {},
        };
        let run = |op| perform(Source::Local(root.into()), None, Task::Storage(op), &p);
        let Output::Storage(_, report) = run(Request::Scan(true))? else {
            panic!()
        };
        assert_eq!(
            report.nodes[0].bytes,
            report.categories.values().sum::<u64>()
        );
        let first = &report.nodes[report.nodes[0].children[0]];
        assert_eq!(first.name, "big.bin");
        let switch = report.nodes.iter().find(|n| n.name == "switch").unwrap();
        assert_eq!(switch.bytes, 134);
        assert_eq!(report.duplicates, 3);
        assert_eq!(
            report.findings["Possible missing shared libraries"].len(),
            1
        );
        assert_eq!(report.categories["Save exports"], 4);
        assert_eq!(
            report.findings["Invalid NRO headers"],
            ["switch/test/damaged.nro"]
        );
        for group in [
            "Empty folders",
            "Possible interrupted transfers",
            "Large files · 100 MB+",
            "App folders without NRO",
        ] {
            assert_eq!(report.findings[group].len(), 1);
        }
        assert!(run(Request::Config(root.to_owned())).is_err());
        run(Request::Config(mac.path().into()))?;
        let dir = fs::read_dir(mac.path())?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.is_dir())
            .unwrap();
        let path = "switch/test/settings.ini";
        let manifest: BTreeMap<String, String> =
            serde_json::from_reader(fs::File::open(dir.join("SHA256.json"))?)?;
        assert_eq!(manifest[path], manage::digest(&root.join(path))?);
        assert_eq!(fs::read(dir.join(path))?, b"abc");
        let before = fs::read_dir(root)?.count();
        run(Request::Benchmark)?;
        assert_eq!(before, fs::read_dir(root)?.count());
        assert_eq!(fs::read(root.join("test.part"))?, b"abc");
        Ok(())
    }
    #[test]
    fn cleanup_requires_unchanged_metadata_and_recovery() -> Result<()> {
        let card = tempfile::tempdir()?;
        let mac = tempfile::tempdir()?;
        let root = card.path();
        let file = root.join(".DS_Store");
        let data = b"\0\0\0\x01Bud1contents";
        fs::write(&file, data)?;
        let mut m = metadata_file(&file, ".DS_Store".into())?;
        let flag = Cancel::default();
        let p = Progress {
            cancel: &flag,
            update: &|_| {},
        };
        let clean = |item: &Metadata, d: &Path| quarantine(root, std::slice::from_ref(item), d, &p);
        assert!(clean(&m, &root.join("invalid")).is_err());
        assert!(!root.join("invalid").exists());
        fs::write(&file, b"\0\0\0\x01Bud1modified")?;
        assert!(clean(&m, mac.path()).is_err());
        fs::write(&file, data)?;
        fs::write(root.join("._unknown"), b"ordinary file")?;
        assert!(metadata_file(&root.join("._unknown"), "._unknown".into()).is_err());
        std::os::unix::fs::symlink(root, root.join("link"))?;
        for name in ["../.DS_Store", "link/.DS_Store", "other"] {
            m.path = name.into();
            assert!(clean(&m, mac.path()).is_err());
        }
        m.path = ".DS_Store".into();
        clean(&m, mac.path())?;
        assert!(!file.exists());
        let dir = fs::read_dir(mac.path())?.next().unwrap()?.path();
        assert_eq!(fs::read(dir.join(".DS_Store"))?, data);
        Ok(())
    }
}
