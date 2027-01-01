//! Serialize MTP operations. Reuse the session for a Finder mount, but always
//! revalidate the selected storage and resolve paths on every request.
#[cfg(target_os = "macos")]
mod camera;
mod companion_install;
mod inventory;
pub mod manage;
mod orbit;
pub mod package;
pub mod queue;
pub mod storage;
use crate::transfer::{CHUNK, Upload, add_app, meter, upload_new, valid_name};
use anyhow::{Context, Result, bail, ensure};
use mtp_rs::mtp::{ByteRange, MtpDevice, ObjectHandle, Storage, StorageId};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[derive(Clone, PartialEq, Eq)]
pub enum Source {
    Orbit(String),
    Local(PathBuf),
    Usb {
        location: u64,
        product: String,
        pid: u16,
    },
}
// Session tokens are attachment identifiers, not user-facing drive names.
impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Orbit(_) => f.write_str("Orbit(USB-C)"),
            Self::Local(p) => f.debug_tuple("Local").field(p).finish(),
            Self::Usb {
                location,
                product,
                pid,
            } => f
                .debug_struct("Usb")
                .field("location", location)
                .field("product", product)
                .field("pid", pid)
                .finish(),
        }
    }
}
impl Source {
    // Haze and Switch 2 can both report 057e:201d. The PID cannot select an NRO.
    pub fn generation(&self) -> Option<crate::model::Generation> {
        use crate::model::Generation;
        match self {
            Self::Usb { product, .. } if product == "Nintendo Switch" => Some(Generation::Switch),
            Self::Usb { product, .. } if product == "Nintendo Switch 2" => Some(Generation::Two),
            Self::Orbit(_) => Some(Generation::Two),
            _ => None,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Local(p) => p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            Self::Usb { product, .. } => format!("{product} · USB"),
            Self::Orbit(_) => "Switch 2 · Orbit microSD".into(),
        }
    }
}

// Keep the hotplug monitor from reporting a temporary detach during recovery.
#[cfg(target_os = "macos")]
static RECONNECT: std::sync::Mutex<()> = std::sync::Mutex::new(());
pub fn poll_sources() -> Result<Vec<Source>> {
    #[cfg(target_os = "macos")]
    let _guard = RECONNECT.lock().unwrap_or_else(|e| e.into_inner());
    discover()
}
pub fn discover() -> Result<Vec<Source>> {
    let mut sources = Vec::new();
    for d in MtpDevice::list_devices()? {
        if d.vendor_id != 0x057e {
            continue;
        }
        let product = d.product.unwrap_or_default();
        if d.product_id != 0x201d && !product.to_lowercase().contains("switch") {
            continue;
        }
        sources.push(Source::Usb {
            location: d.location_id,
            product: if product.is_empty() {
                "Nintendo USB".into()
            } else {
                product
            },
            pid: d.product_id,
        });
    }
    #[cfg(windows)]
    for letter in 'D'..='Z'{
        let path=PathBuf::from(format!("{letter}:\\"));
        if crate::platform::marker(&path).is_ok() && (path.join("switch").is_dir()||path.join("Nintendo/Album").is_dir()){
            sources.push(Source::Local(path));
        }
    }
    let mut roots = if cfg!(windows){Vec::new()}else{vec![PathBuf::from("/Volumes")]};
    if cfg!(target_os = "linux") {
        roots = vec![PathBuf::from("/media"), PathBuf::from("/mnt")];
        if let Some(name) = std::env::var_os("USER") {
            for base in ["/run/media", "/media"] {
                roots.push(Path::new(base).join(&name));
            }
        }
    }
    for volume in roots
        .iter()
        .filter_map(|r| fs::read_dir(r).ok())
        .flatten()
        .flatten()
    {
        if !volume.file_type().is_ok_and(|v| v.is_dir()) {
            continue;
        }
        let p = volume.path();
        if p.join("switch").is_dir()
            || p.join("Nintendo/Album").is_dir()
            || p.join("Nintendo/Contents").is_dir()
        {
            sources.push(Source::Local(p))
        }
    }
    Ok(sources)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    pub source: Source,
    pub id: u64,
    pub title: String,
    pub capacity: u64,
    pub free: u64,
    pub writable: bool,
}
impl Drive {
    pub fn is_sd(&self) -> bool {
        let label: String = self
            .title
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        matches!(
            label.as_str(),
            "sd" | "sdcard"
                | "microsd"
                | "microsdcard"
                | "sdmc"
                | "sdcard1"
                | "1sdcard"
                | "1sdmc"
                | "microsdexpress"
                | "sdcardexpress"
        )
    }
    pub fn name(&self) -> &str {
        if self.is_sd() {
            "microSD card"
        } else {
            &self.title
        }
    }
}
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub folder: bool,
    pub size: u64,
    id: Option<ObjectHandle>,
}
impl Entry {
    pub(crate) fn orbit(name: String, folder: bool, size: u64) -> Self {
        Self {
            name,
            folder,
            size,
            id: None,
        }
    }
    pub fn is_app(&self) -> bool {
        self.name.to_lowercase().ends_with(".nro")
    }
    pub fn is_media(&self) -> bool {
        let n = self.name.to_lowercase();
        [".png", ".jpg", ".jpeg", ".mp4", ".mov"]
            .iter()
            .any(|s| n.ends_with(s))
    }
}
#[derive(Debug, Clone)]
pub struct Listing {
    pub installed: Option<Vec<crate::homebrew::Installed>>,
    pub drive: Drive,
    pub path: Vec<String>,
    pub entries: Vec<Entry>,
}
#[derive(Clone, Debug)]
pub enum Task {
    Package(package::Job),
    Storage(storage::Request),
    Queue(queue::Batch),
    Manage(Vec<manage::Change>, bool, manage::VerifiedCount),
    Inventory(Vec<crate::homebrew::Package>),
    Probe,
    List(Vec<String>),
    Export(Vec<String>, Entry, PathBuf),
    Install(PathBuf),
    Companion(crate::model::Generation),
    Upload(Vec<String>, Vec<PathBuf>),
    CreateDir(Vec<String>, String),
}
#[derive(Debug)]
pub enum Output {
    Review(Box<package::Plan>),
    Storage(Drive, Box<storage::Report>),
    StorageResult(String),
    Ejected,
    Drives(Vec<Drive>),
    Folder(Listing),
    Saved(String),
}
pub type Cancel = Arc<AtomicBool>;
pub struct Progress<'a> {
    pub cancel: &'a Cancel,
    pub update: &'a dyn Fn(String),
}
impl Progress<'_> {
    pub(crate) fn check(&self) -> Result<()> {
        ensure!(
            !self.cancel.load(Ordering::Relaxed),
            "Copy stopped. Completed files were kept."
        );
        Ok(())
    }
}
#[derive(Clone, Copy)]
enum Fs<'a> {
    Orbit(&'a crate::dockless::Homebrew),
    Local(&'a Path),
    Remote(&'a Storage),
}
#[derive(Clone, Debug)]
struct Folder {
    local: PathBuf,
    parent: Option<ObjectHandle>,
}
fn local_folder(root: &Path, path: &[String]) -> Result<PathBuf> {
    let mut out = root.to_path_buf();
    ensure!(root.is_dir(), "Storage disconnected");
    for name in path {
        ensure!(valid_name(name), "Invalid folder name");
        out.push(name);
        ensure!(
            out.symlink_metadata()?.file_type().is_dir(),
            "Links and non-folder paths are not followed"
        );
    }
    Ok(out)
}
pub(crate) fn allowed_name(name: &str) -> bool {
    valid_name(name) && !name.starts_with('.') && !name.to_lowercase().ends_with(".keys")
}
async fn list(fs: &Fs<'_>, at: &Folder) -> Result<Vec<Entry>> {
    list_with_cancel(fs, at, None).await
}
async fn list_with_cancel(
    fs: &Fs<'_>,
    at: &Folder,
    cancel: Option<&mtp_rs::CancelToken>,
) -> Result<Vec<Entry>> {
    let mut v = vec![];
    match fs {
        Fs::Orbit(link) => {
            let path = at.local.to_str().context("Invalid Orbit USB path")?;
            v = link.list(path)?;
            v.retain(|e| allowed_name(&e.name));
        }
        Fs::Local(_) => {
            for f in fs::read_dir(&at.local)? {
                let f = f?;
                let name = f.file_name();
                let Some(name) = name.to_str() else { continue };
                if !allowed_name(name) {
                    continue;
                }
                let ty = f.file_type()?;
                if ty.is_file() || ty.is_dir() {
                    v.push(Entry {
                        name: name.to_owned(),
                        folder: ty.is_dir(),
                        size: if ty.is_dir() { 0 } else { f.metadata()?.len() },
                        id: None,
                    });
                }
            }
        }
        Fs::Remote(s) => {
            for f in s.list_objects_with_cancel(at.parent, cancel).await? {
                if !allowed_name(&f.filename) {
                    continue;
                }
                v.push(Entry {
                    folder: f.is_folder(),
                    name: f.filename,
                    size: f.size,
                    id: Some(f.handle),
                });
            }
        }
    }
    v.sort_by_cached_key(|f| (!f.folder, f.name.to_lowercase()));
    Ok(v)
}
async fn resolve(fs: &Fs<'_>, path: &[String]) -> Result<Folder> {
    let mut folder = Folder {
        local: PathBuf::new(),
        parent: None,
    };
    match fs {
        Fs::Local(root) => folder.local = local_folder(root, path)?,
        Fs::Orbit(_) => {
            folder.local = PathBuf::from("/");
            for name in path {
                ensure!(allowed_name(name), "Invalid Orbit USB folder");
                let mut rows = list(fs, &folder)
                    .await?
                    .into_iter()
                    .filter(|e| e.name.eq_ignore_ascii_case(name));
                let found = rows
                    .next()
                    .with_context(|| format!("Missing folder {name}"))?;
                ensure!(
                    found.folder && rows.next().is_none(),
                    "Ambiguous USB folder {name}"
                );
                folder.local.push(found.name);
            }
        }
        Fs::Remote(_) => {
            for name in path {
                ensure!(allowed_name(name), "Invalid directory");
                folder.parent = list(fs, &folder)
                    .await?
                    .into_iter()
                    .find(|e| e.folder && e.name.eq_ignore_ascii_case(name))
                    .with_context(|| format!("Could not find {name}"))?
                    .id;
            }
        }
    }
    Ok(folder)
}
async fn export(
    fs: &Fs<'_>,
    at: &Folder,
    file: Entry,
    dest: PathBuf,
    progress: &Progress<'_>,
) -> Result<Output> {
    if let Fs::Local(root) = fs {
        ensure!(
            !dest.canonicalize()?.starts_with(root.canonicalize()?),
            "Choose a folder outside the source volume"
        );
    }
    let mut queue = vec![(at.clone(), file, dest, 0)];
    let mut count = 0u64;
    let mut bytes = 0u64;
    let mut visited = std::collections::HashSet::new();
    while let Some((folder, entry, parent, depth)) = queue.pop() {
        progress.check()?;
        ensure!(
            allowed_name(&entry.name) && depth < 60,
            "Invalid or deeply nested path"
        );
        let dest = parent.join(&entry.name);
        ensure!(
            !dest.try_exists()?,
            "{} already exists. Choose an empty destination.",
            entry.name
        );
        if entry.folder {
            if let Some(h) = entry.id {
                ensure!(visited.insert(h), "Repeated USB directory");
            }
            let next = Folder {
                parent: entry.id,
                local: folder.local.join(&entry.name),
            };
            let files = list(fs, &next).await?;
            fs::create_dir(&dest)?;
            for e in files {
                queue.push((next.clone(), e, dest.clone(), depth + 1));
            }
            continue;
        }
        if let Fs::Orbit(link) = fs {
            let src = orbit::path(&folder, &entry.name)?;
            (progress.update)(format!("Saving original {src}"));
            link.get(&src, &dest)?;
            ensure!(
                dest.symlink_metadata()?.is_file() && dest.metadata()?.len() == entry.size,
                "File changed during USB copy"
            );
            progress.check()?;
            count += 1;
            bytes += entry.size;
            continue;
        }
        let mut report = meter(progress, "Copying", entry.size);
        let mut out = tempfile::NamedTempFile::new_in(parent)?;
        let mut size = 0;
        match fs {
            Fs::Orbit(_) => unreachable!("Orbit exports streamed above"),
            Fs::Local(_) => {
                let path = folder.local.join(&entry.name);
                ensure!(
                    path.symlink_metadata()?.file_type().is_file(),
                    "Not a regular file"
                );
                let mut f = fs::File::open(path)?;
                let mut buf = vec![0; CHUNK];
                loop {
                    progress.check()?;
                    let n = f.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    out.write_all(&buf[..n])?;
                    size += n as u64;
                    report(size);
                }
            }
            Fs::Remote(s) => {
                let mut dl =
                    crate::transfer::whole(s, entry.id.context("Missing USB file handle")?).await?;
                while let Some(chunk) = dl.next_chunk().await {
                    let chunk = chunk?;
                    if progress.check().is_err() {
                        let _ = dl.cancel(Duration::from_secs(2)).await;
                        progress.check()?;
                    }
                    out.write_all(&chunk)?;
                    size += chunk.len() as u64;
                    report(size);
                }
            }
        }
        ensure!(size == entry.size, "File changed during copy");
        out.as_file().sync_all()?;
        out.persist_noclobber(&dest)?;
        count += 1;
        bytes += size;
    }
    Ok(Output::Saved(format!(
        "Copied {count} files to this computer  ·  {}",
        units(bytes)
    )))
}
pub fn units(bytes: u64) -> String {
    for (f, s) in [(1_000_000_000, "GB"), (1_000_000, "MB"), (1_000, "KB")] {
        if bytes >= f {
            return format!("{:.1} {s}", bytes as f64 / f as f64);
        }
    }
    format!("{bytes} B")
}
async fn operation(
    fs: Fs<'_>,
    drive: Drive,
    task: Task,
    can_rename: bool,
    progress: &Progress<'_>,
) -> Result<Output> {
    progress.check()?;
    match task {
        Task::Package(job) => package::run(&fs, drive, job, progress).await,
        Task::Storage(req) => storage::run(&fs, drive, req, progress).await,
        Task::Manage(changes, keep, verified) => {
            if keep {
                manage::run(&fs, &drive, &changes, &manage::vault(), &verified, progress).await
            } else {
                let tmp = tempfile::tempdir()?;
                let result =
                    manage::run(&fs, &drive, &changes, tmp.path(), &verified, progress).await;
                if result.is_err() && fs::read_dir(tmp.path())?.next().is_some() {
                    let path = tmp.keep();
                    return result.with_context(|| {
                        format!("Temporary recovery files kept at {}", path.display())
                    });
                }
                result
            }
        }
        Task::Probe => Ok(Output::Drives(vec![drive])),
        Task::Inventory(catalog) => {
            let path = manage::app_root(&fs);
            let root = resolve(&fs, &path).await?;
            let installed = inventory::scan(&fs, root, &catalog, progress).await?;
            Ok(Output::Folder(Listing {
                drive,
                path,
                entries: vec![],
                installed: Some(installed),
            }))
        }
        Task::List(path) => {
            let here = resolve(&fs, &path).await?;
            let entries = list(&fs, &here).await?;
            Ok(Output::Folder(Listing {
                installed: None,
                drive,
                path,
                entries,
            }))
        }
        Task::Export(path, entry, dest) => {
            let here = resolve(&fs, &path).await?;
            let current = list(&fs, &here)
                .await?
                .into_iter()
                .find(|e| e.name == entry.name && e.folder == entry.folder && e.size == entry.size)
                .context("File changed. Refresh this folder.")?;
            if current.folder {
                let name = current.name.clone();
                ensure!(
                    !dest.join(&name).try_exists()?,
                    "Destination already exists"
                );
                let stage = tempfile::tempdir_in(&dest)?;
                let output = export(&fs, &here, current, stage.path().into(), progress).await?;
                progress.check()?;
                ensure!(
                    !dest.join(&name).try_exists()?,
                    "Destination already exists"
                );
                fs::rename(stage.path().join(&name), dest.join(name))?;
                Ok(output)
            } else {
                ensure!(
                    fs2::available_space(&dest)? >= current.size,
                    "Not enough space on this computer"
                );
                export(&fs, &here, current, dest, progress).await
            }
        }
        Task::Companion(model) => {
            let file = crate::companion::bundled(model)
                .context("Orbit companion is missing. Reinstall the desktop app.")?;
            companion_install::install(
                fs,
                &drive,
                model,
                can_rename,
                &file,
                &manage::vault(),
                progress,
            )
            .await
        }
        Task::Install(file) => companion_install::manual(fs, &drive, &file, progress).await,
        Task::CreateDir(path, name) => {
            ensure!(
                drive.writable && allowed_name(&name),
                "Folder creation is unavailable"
            );
            let folder = resolve(&fs, &path).await?;
            ensure!(
                !list(&fs, &folder)
                    .await?
                    .iter()
                    .any(|e| e.name.eq_ignore_ascii_case(&name)),
                "Folder already exists"
            );
            match fs {
                Fs::Remote(s) => {
                    s.create_folder(folder.parent, &name).await?;
                }
                Fs::Local(_) => fs::create_dir(folder.local.join(&name))?,
                Fs::Orbit(_) => bail!("{}", orbit::UNSUPPORTED),
            }
            Ok(Output::Saved("Folder created".into()))
        }
        Task::Upload(path, files) => {
            queue::send(
                &fs,
                &drive,
                queue::Batch {
                    path,
                    files,
                    ..Default::default()
                },
                progress,
            )
            .await
        }
        Task::Queue(batch) => queue::send(&fs, &drive, batch, progress).await,
    }
}

// Finder issues separate metadata and file reads. Closing the interface
// between them lets Image Capture acquire it halfway through a copy.
struct Session {
    source: Source,
    rt: tokio::runtime::Runtime,
    device: MtpDevice,
}
impl Session {
    fn close(self) -> Result<()> {
        self.rt
            .block_on(self.device.close())
            .context("Session ended unexpectedly. Refresh before retrying.")
    }
}
#[derive(Default)]
struct LinkState {
    owner: Option<Source>,
    session: Option<Session>,
}
static USB: std::sync::Mutex<LinkState> = std::sync::Mutex::new(LinkState {
    owner: None,
    session: None,
});
pub struct FinderLease(Source);
impl FinderLease {
    pub fn acquire(source: &Source) -> Result<Option<Self>> {
        if !cfg!(target_os = "macos") || !matches!(source, Source::Usb { .. }) {
            return Ok(None);
        }
        let mut state = USB.lock().unwrap_or_else(|e| e.into_inner());
        ensure!(
            state.owner.is_none(),
            "Eject the previous USB volume first."
        );
        state.owner = Some(source.clone());
        Ok(Some(Self(source.clone())))
    }
}
impl Drop for FinderLease {
    fn drop(&mut self) {
        let mut state = USB.lock().unwrap_or_else(|e| e.into_inner());
        if state.owner.as_ref() == Some(&self.0) {
            state.owner = None;
            if let Some(session) = state.session.take() {
                let _ = session.close();
            }
        }
    }
}

pub fn perform(
    source: Source,
    drive: Option<Drive>,
    task: Task,
    progress: &Progress<'_>,
) -> Result<Output> {
    if matches!(source, Source::Orbit(_)) {
        orbit::authorize(&task, &source, drive.as_ref())?;
    }
    let mut task = task;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    if let Task::Package(job) = &mut task {
        rt.block_on(package::prepare(job, &source, progress))?;
    }
    if let Task::Manage(changes, ..) = &mut task {
        rt.block_on(manage::prepare(changes, progress))?;
    }
    progress.check()?;
    match &source {
        Source::Orbit(token) => {
            let link = crate::dockless::Homebrew::new(token)?;
            // Combo does not report volume geometry. Zero represents unknown
            // space throughout the library, never a guessed capacity.
            let current = Drive {
                source: source.clone(),
                id: 0,
                title: "microSD".into(),
                capacity: 0,
                free: 0,
                writable: true,
            };
            if matches!(task, Task::Probe) {
                ensure!(
                    link.list("/")?
                        .iter()
                        .any(|e| e.folder && e.name.eq_ignore_ascii_case("switch")),
                    "Orbit USB cannot see the switch folder."
                );
            }
            let mut output=rt.block_on(operation(Fs::Orbit(&link),current,task,true,progress))?;
            if let Output::Saved(ref mut message)=output{
                progress.check()?;
                let count=link.commit_install().context("Install finished. Verify Recovery before retrying cleanup")?;
                if count>0{message.push_str(&format!(" · {count} rollback copies retained. Check settings or update OrbitDrive."));}
            }
            Ok(output)
        }
        Source::Local(p) => {
            let local = Drive {
                source: source.clone(),
                id: 0,
                title: source.label(),
                capacity: fs2::total_space(p)?,
                free: fs2::available_space(p)?,
                writable: !p.metadata()?.permissions().readonly(),
            };
            if let Some(old) = drive {
                ensure!(
                    old.source == source && old.capacity == local.capacity,
                    "Storage changed. Refresh the list."
                );
            }
            rt.block_on(operation(Fs::Local(p), local, task, true, progress))
        }
        Source::Usb { location, .. } => {
            let mut state = USB.lock().unwrap_or_else(|e| e.into_inner());
            progress.check()?;
            ensure!(
                state.owner.as_ref().is_none_or(|s| s == &source),
                "Eject the mounted USB volume first."
            );
            ensure!(discover()?.contains(&source), "USB device disconnected");
            if matches!(task, Task::Storage(storage::Request::Scan(_)))
                && let Some(existing) = state.session.take()
            {
                existing.close()?;
                progress.check()?;
            }
            let session = if let Some(existing) = state.session.take() {
                ensure!(existing.source == source, "USB source changed");
                existing
            } else {
                let open = || {
                    rt.block_on(
                        MtpDevice::builder()
                            .timeout(Duration::from_secs(15))
                            .open_by_location(*location),
                    )
                };
                let opened = open();
                #[cfg(target_os = "macos")]
                let opened = if matches!(opened, Err(mtp_rs::mtp::Error::ExclusiveAccess))
                    && matches!(task, Task::Probe)
                    && drive.is_none()
                    && state.owner.as_ref() == Some(&source)
                    && camera::reconnect(&source, progress).is_some()
                {
                    progress.check()?;
                    open()
                } else {
                    opened
                };
                let device = opened
                    .map_err(|err| {
                        #[cfg(target_os = "macos")]
                        if matches!(err, mtp_rs::mtp::Error::ExclusiveAccess) {
                            return anyhow::Error::new(err).context(
                                "USB is busy. Quit Photos, Image Capture and other transfer apps. Select the console again to retry."
                            );
                        }
                        anyhow::Error::new(err).context("Cannot open USB. Check the data cable and USB file mode, then retry.")
                    })?;
                Session {
                    source: source.clone(),
                    rt,
                    device,
                }
            };
            // A full map can outgrow a console's per-session MTP object table.
            // Keep the USB mutex across batches so Finder cannot interleave requests.
            if let Task::Storage(storage::Request::Scan(deep)) = task {
                let Session { rt, device, .. } = session;
                let mut reader = storage::MapReader::new(device);
                let result =
                    rt.block_on(reader.run(drive.context("Choose storage first")?, deep, progress));
                if let Some(device) = reader.finish() {
                    if state.owner.is_some()
                        && matches!(&result,Ok(Output::Storage(_,report)) if !report.interrupted)
                    {
                        state.session = Some(Session { rt, device, source });
                    } else {
                        rt.block_on(device.close())?;
                    }
                }
                return result;
            }
            let device = &session.device;
            let result = session.rt.block_on(async {
                    if let Task::Manage(changes,..)=&task
                        && changes.iter().any(|c|c.current.is_some()&&!matches!(c.action,manage::Action::Backup|manage::Action::Remove)){
                        ensure!(device.supports_rename(),"This USB service cannot safely swap files. Use a card reader or local backup.");
                    }
                    if let Task::Package(package::Job::Apply(plan))=&task
                        && plan.rows.iter().any(|row|row.selected && row.old.is_some() && row.new.is_some()){
                        ensure!(device.supports_rename(),"USB replacement requires rename support. Choose a card reader or select only new files.");
                    }
                    let stores = device.storages().await?;
                    let drives: Vec<_> = stores
                        .iter()
                        .map(|s| {
                            let i = s.info();
                            Drive {
                                source: source.clone(),
                                id: s.id().0,
                                title: if i.description.trim().is_empty() {
                                    source.label()
                                } else {
                                    i.description.clone()
                                },
                                capacity: i.total_capacity,
                                free: i.free_space,
                                writable: i.is_writable
                                    && !["user", "internal", "nand", "system", "bis"].iter().any(
                                        |part| i.description.to_ascii_lowercase().contains(part),
                                    ),
                            }
                        })
                        .collect();
                    if matches!(task, Task::Probe) {
                        return Ok(Output::Drives(drives));
                    }
                    let old = drive.context("Choose storage first")?;
                    let Some((storage, now)) = stores.iter().zip(drives).find(|(s, d)| {
                        s.id() == StorageId(old.id)
                            && d.source == old.source
                            && d.title == old.title
                            && old.capacity == d.capacity
                    }) else {
                        bail!("Storage changed. Reconnect and refresh.")
                    };
                    operation(Fs::Remote(storage), now, task, device.supports_rename(), progress).await
                });
            if state.owner.is_some() && result.is_ok() {
                state.session = Some(session);
            } else {
                let closed = session.close();
                if result.is_ok() {
                    closed?;
                }
            }
            result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfer::valid_name;
    use mtp_rs::virtual_device::{VirtualDeviceConfig, VirtualStorageConfig};
    #[test]
    fn shared_usb_pid_does_not_select_generation() {
        use crate::model::Generation;
        let usb = |product: &str| Source::Usb {
            product: product.into(),
            pid: 0x201d,
            location: 42,
        };
        assert_eq!(
            usb("Nintendo Switch").generation(),
            Some(Generation::Switch)
        );
        assert_eq!(usb("Nintendo Switch 2").generation(), Some(Generation::Two));
        assert_eq!(usb("Nintendo USB").generation(), None);
        assert_eq!(Source::Local("switch".into()).generation(), None);
    }
    fn local(temp: &tempfile::TempDir) -> Source {
        Source::Local(temp.path().to_owned())
    }
    fn info(source: &Source) -> Drive {
        let flag = Cancel::default();
        let Output::Drives(d) = perform(
            source.clone(),
            None,
            Task::Probe,
            &Progress {
                cancel: &flag,
                update: &|_| {},
            },
        )
        .unwrap() else {
            panic!()
        };
        d.into_iter().next().unwrap()
    }
    fn perform_local(src: &Source, task: Task) -> Result<Output> {
        let flag = Cancel::default();
        perform(
            src.clone(),
            Some(info(src)),
            task,
            &Progress {
                cancel: &flag,
                update: &|_| {},
            },
        )
    }
    #[test]
    fn paths_are_single_components() {
        for bad in [
            "../App",
            "..",
            ".",
            "",
            "x/y",
            "x\\y",
            "bad\0name",
            "a:b",
            "a.",
            "bad\nname",
        ] {
            assert!(!valid_name(bad))
        }
        assert!(valid_name("Mon île 2026"));
    }
    #[test]
    fn local_roundtrip_and_no_clobber() {
        let card = tempfile::tempdir().unwrap();
        let mac = tempfile::tempdir().unwrap();
        let src = local(&card);
        fs::create_dir(card.path().join("JKSV")).unwrap();
        let f = mac.path().join("2026.zip");
        fs::write(&f, b"sample").unwrap();
        let up = Task::Upload(vec!["JKSV".into()], vec![f]);
        perform_local(&src, up.clone()).unwrap();
        assert!(perform_local(&src, up).is_err());
        let Output::Folder(root) = perform_local(&src, Task::List(vec![])).unwrap() else {
            panic!()
        };
        let save = Task::Export(vec![], root.entries[0].clone(), mac.path().to_owned());
        perform_local(&src, save.clone()).unwrap();
        assert_eq!(
            fs::read(mac.path().join("JKSV/2026.zip")).unwrap(),
            b"sample"
        );
        assert!(perform_local(&src, save).is_err());
    }
    fn copy_fixture(size: u64) -> Result<()> {
        let card = tempfile::tempdir()?;
        let mac = tempfile::tempdir()?;
        let file = mac.path().join("larger.bin");
        crate::transfer::fixture(&file, size)?;
        let task = Task::Upload(vec![], vec![file]);
        perform_local(&local(&card), task.clone())?;
        assert!(perform_local(&local(&card), task).is_err());
        let target = card.path().join("larger.bin");
        crate::transfer::check_fixture(&target, size)?;
        Ok(())
    }
    #[test]
    fn upload_past_old_limit_and_preserve_existing_files() -> Result<()> {
        copy_fixture(128 * 1024 * 1024 + 1)
    }
    #[test]
    #[ignore = "Writes and verifies a temporary file larger than four GiB"]
    fn upload_past_four_gib() -> Result<()> {
        copy_fixture((1u64 << 32) + 12345)
    }
    #[test]
    fn cancel_during_verification_leaves_no_local_copy() -> Result<()> {
        let card = tempfile::tempdir()?;
        let mac = tempfile::tempdir()?;
        let file = mac.path().join("cancel.bin");
        crate::transfer::fixture(&file, CHUNK as u64 * 3)?;
        let flag = Cancel::default();
        let on_progress = |s: String| {
            if s.starts_with("Verifying") {
                flag.store(true, Ordering::Relaxed);
            }
        };
        let source = local(&card);
        let result = perform(
            source.clone(),
            Some(info(&source)),
            Task::Upload(vec![], vec![file]),
            &Progress {
                cancel: &flag,
                update: &on_progress,
            },
        );
        assert!(format!("{:#}", result.unwrap_err()).contains("stopped"));
        assert_eq!(fs::read_dir(card.path())?.count(), 0);
        Ok(())
    }
    #[test]
    fn batch_checks_for_conflicts_before_copying() -> Result<()> {
        let card = tempfile::tempdir()?;
        let mac = tempfile::tempdir()?;
        let a = mac.path().join("one.txt");
        let b = mac.path().join("two.txt");
        fs::write(&a, b"one")?;
        fs::write(&b, b"two")?;
        let src = local(&card);
        fs::write(card.path().join("two.txt"), b"old")?;
        let task = Task::Upload(vec![], vec![a.clone(), b.clone()]);
        assert!(perform_local(&src, task.clone()).is_err());
        assert!(!card.path().join("one.txt").exists());
        assert_eq!(fs::read(card.path().join("two.txt"))?, b"old");
        fs::remove_file(card.path().join("two.txt"))?;
        assert!(perform_local(&src, Task::Upload(vec![], vec![a.clone(), a])).is_err());
        perform_local(&src, task)?;
        assert_eq!(fs::read(card.path().join("one.txt"))?, b"one");
        assert_eq!(fs::read(card.path().join("two.txt"))?, b"two");
        Ok(())
    }
    #[test]
    fn inventory_reads_flat_and_nested_without_following_links() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("switch");
        fs::create_dir_all(root.join("Test"))?;
        fs::write(root.join("no-metadata.NRO"), b"short")?;
        let mut image = vec![0u8; 128 + 56 + 16384];
        image[16..20].copy_from_slice(b"NRO0");
        image[24..28].copy_from_slice(&128u32.to_le_bytes());
        image[128..132].copy_from_slice(b"ASET");
        image[152..160].copy_from_slice(&56u64.to_le_bytes());
        image[160..168].copy_from_slice(&16384u64.to_le_bytes());
        image[184..188].copy_from_slice(b"Test");
        image[184 + 0x3060..184 + 0x3065].copy_from_slice(b"1.2.3");
        fs::write(root.join("Test/app.nro"), image)?;
        std::os::unix::fs::symlink(&root, root.join("loop"))?;
        let Output::Folder(f) = perform_local(&local(&temp), Task::Inventory(vec![]))? else {
            panic!()
        };
        let apps = f.installed.unwrap();
        assert_eq!(apps.len(), 2);
        assert!(
            apps.iter()
                .any(|a| a.title == "Test" && a.version == "1.2.3")
        );
        Ok(())
    }
    #[test]
    fn skips_symlinks_and_protected_files() {
        let card = tempfile::tempdir().unwrap();
        let src = local(&card);
        std::os::unix::fs::symlink("/tmp", card.path().join("escape")).unwrap();
        fs::write(card.path().join("example.keys"), b"").unwrap();
        let Output::Folder(f) = perform_local(&src, Task::List(vec![])).unwrap() else {
            panic!()
        };
        assert!(f.entries.is_empty());
        assert!(perform_local(&src, Task::List(vec!["escape".into()])).is_err());
        assert!(perform_local(&src, Task::List(vec!["..".into()])).is_err());
    }
    #[test]
    fn cancel_and_invalid_nro_leave_files_alone() {
        let card = tempfile::tempdir().unwrap();
        let src = local(&card);
        let path = card.path().join("bad.nro");
        fs::write(&path, b"garbage").unwrap();
        assert!(perform_local(&src, Task::Install(path)).is_err());
        let flag = Arc::new(AtomicBool::new(true));
        assert!(
            perform(
                src,
                None,
                Task::List(vec![]),
                &Progress {
                    cancel: &flag,
                    update: &|_| {}
                }
            )
            .is_err()
        );
    }
    #[cfg(target_os="macos")]
    #[test]
    #[ignore="Uses built-in WebDAV with a virtual MTP card"]
    fn finder_usb_mount()->Result<()>{
        let card=tempfile::tempdir()?;
        let rt=tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let device=rt.block_on(async{
            MtpDevice::builder().open_virtual(VirtualDeviceConfig{
                storages:vec![VirtualStorageConfig{description:"microSD".into(),capacity:1<<29,read_only:false,backing_dir:card.path().to_owned()}],
                watch_backing_dirs:false,..Default::default()
            }).await
        })?;
        let rt=rt.handle().clone();
        crate::mount::check_dav_backend(card.path(),move|d,task|{
            rt.block_on(async{
                let stores=device.storages().await?;
                let cancel=Cancel::default();
                operation(Fs::Remote(&stores[0]),d,task,device.supports_rename(),&Progress{cancel:&cancel,update:&|_|{}}).await
            })
        })
    }
    #[test]
    fn usb_virtual_two_way() {
        let card = tempfile::tempdir().unwrap();
        let mac = tempfile::tempdir().unwrap();
        fs::create_dir(card.path().join("switch")).unwrap();
        let drive = info(&local(&card));
        let cancel = Cancel::default();
        let p = Progress {
            cancel: &cancel,
            update: &|_| {},
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let device = MtpDevice::builder()
                .open_virtual(VirtualDeviceConfig {
                    storages: vec![VirtualStorageConfig {
                        description: "Switch".into(),
                        capacity: 1 << 29,
                        read_only: false,
                        backing_dir: card.path().to_owned(),
                    }],
                    watch_backing_dirs: false,
                    ..Default::default()
                })
                .await
                .unwrap();
            {
                let stores = device.storages().await.unwrap();
                let s = &stores[0];
                let data = vec![45; 340_234];
                let input = mac.path().join("source.bin");
                fs::write(&input, &data).unwrap();
                add_app(s, "OrbitTest", Upload::open(&input).unwrap(), &p)
                    .await
                    .unwrap();
                assert!(
                    add_app(s, "OrbitTest", Upload::open(&input).unwrap(), &p)
                        .await
                        .is_err()
                );
                let path = vec!["switch".into(), "OrbitTest".into()];
                let Output::Folder(list) = operation(
                    Fs::Remote(s),
                    drive.clone(),
                    Task::List(path.clone()),
                    device.supports_rename(),
                    &p,
                )
                .await
                .unwrap() else {
                    panic!()
                };
                operation(
                    Fs::Remote(s),
                    drive,
                    Task::Export(path, list.entries[0].clone(), mac.path().to_owned()),
                    device.supports_rename(),
                    &p,
                )
                .await
                .unwrap();
                assert_eq!(fs::read(mac.path().join("OrbitTest.nro")).unwrap(), data);
            }
            device.close().await.unwrap();
        });
    }
    #[test]
    #[ignore = "The virtual MTP device buffers a whole large object in its test transport"]
    fn virtual_mtp_large_upload() -> Result<()> {
        let card = tempfile::tempdir()?;
        let mac = tempfile::tempdir()?;
        let size = 128 * 1024 * 1024 + 12345;
        let file = mac.path().join("large.bin");
        crate::transfer::fixture(&file, size)?;
        let drive = info(&local(&card));
        let flag = Cancel::default();
        let p = Progress {
            cancel: &flag,
            update: &|_| {},
        };
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async {
                let device = MtpDevice::builder()
                    .open_virtual(VirtualDeviceConfig {
                        storages: vec![VirtualStorageConfig {
                            description: "SD Card".into(),
                            capacity: 1 << 30,
                            read_only: false,
                            backing_dir: card.path().to_owned(),
                        }],
                        watch_backing_dirs: false,
                        ..Default::default()
                    })
                    .await?;
                {
                    let stores = device.storages().await?;
                    operation(
                        Fs::Remote(&stores[0]),
                        drive,
                        Task::Upload(vec![], vec![file]),
                        device.supports_rename(),
                        &p,
                    )
                    .await?;
                }
                device.close().await?;
                crate::transfer::check_fixture(&card.path().join("large.bin"), size)
            })
    }
    #[test]
    #[ignore = "Requires Orbit already on the connected Switch 2 SD card"]
    fn physical_readback() -> Result<()> {
        let src = discover()?
            .into_iter()
            .find(|s| matches!(s,Source::Usb{product,..} if product=="Nintendo Switch 2"))
            .context("No Switch 2 connected")?;
        let drive = info(&src);
        let stop = Cancel::default();
        let progress = Progress {
            cancel: &stop,
            update: &|_| {},
        };
        let path = vec!["switch".into(), crate::companion::DIRECTORY.into()];
        let Output::Folder(f) = perform(
            src.clone(),
            Some(drive.clone()),
            Task::List(path.clone()),
            &progress,
        )?
        else {
            bail!("No folder")
        };
        let file = f
            .entries
            .into_iter()
            .find(|e| e.name == "OrbitStorage.nro")
            .context("No Orbit companion")?;
        let target = tempfile::tempdir()?;
        perform(
            src,
            Some(drive),
            Task::Export(path, file, target.path().into()),
            &progress,
        )?;
        ensure!(
            fs::read(target.path().join("OrbitStorage.nro"))?
                == fs::read(
                    std::env::var_os("ORBIT_COMPANION_EXPECTED")
                        .map(PathBuf::from)
                        .unwrap_or_else(|| PathBuf::from("target/companions/Orbit-Switch2.nro"))
                )?,
            "Unexpected file contents"
        );
        Ok(())
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
#[ignore = "Creates and verifies a new disposable file on a connected Switch 2 via FSKit"]
fn connected_native_copy() -> Result<()> {
    ensure!(
        std::env::var("ORBIT_QA_WRITE").as_deref() == Ok("isolated"),
        "Hardware write opt-in required"
    );
    let devices = discover()?
        .into_iter()
        .filter(|s| matches!(s,Source::Usb{product,..} if product=="Nintendo Switch 2"))
        .collect::<Vec<_>>();
    let [source] = devices.as_slice() else {
        bail!("Connect exactly one Switch 2")
    };
    let lease = FinderLease::acquire(source)?;
    let flag = Cancel::default();
    let p = Progress {
        cancel: &flag,
        update: &|_| {},
    };
    let Output::Drives(drives) = perform(source.clone(), None, Task::Probe, &p)? else {
        bail!("No drives")
    };
    let sd = drives
        .into_iter()
        .find(|d| d.is_sd() && d.writable)
        .context("No writable SD")?;
    let mut mount = crate::mount::Mount::with_lease(sd.clone(), lease)?;
    let temp = tempfile::tempdir()?;
    let input = temp.path().join("test.bin");
    let size = 128 * 1024 * 1024 + 12345;
    crate::transfer::fixture(&input, size)?;
    let sum = manage::digest(&input)?;
    let name = format!(
        "OrbitFSQA-{:016x}.bin",
        getrandom::u64().map_err(|_| anyhow::anyhow!("No randomness"))?
    );
    let path = mount.path.join("switch").join(&name);
    println!("Isolated test file {name}");
    {
        let mut dest = fs::File::create_new(&path)?;
        ensure!(std::io::copy(&mut fs::File::open(&input)?, &mut dest)? == size);
    }
    let state = USB.lock().unwrap();
    let session = state.session.as_ref().context("No USB session")?;
    session.rt.block_on(async {
        let stores = session.device.storages().await?;
        let store = stores
            .iter()
            .find(|s| s.id().0 == sd.id)
            .context("Storage disconnected")?;
        let fs = Fs::Remote(store);
        let dir = resolve(&fs, &["switch".to_string()]).await?;
        let entry = list(&fs, &dir)
            .await?
            .into_iter()
            .find(|e| e.name == name)
            .context("No file on card")?;
        ensure!(
            entry.size == size && inventory::checksum(&fs, &dir, &entry, &p).await? == sum,
            "Unexpected contents, left untouched"
        );
        println!("Verified {size} bytes via direct USB SHA-256");
        manage::remove(&fs, &dir, &entry).await?;
        ensure!(!list(&fs, &dir).await?.iter().any(|e| e.name == name));
        println!("Verified cleanup");
        Ok::<_, anyhow::Error>(())
    })?;
    drop(state);
    mount.unmount()
}

#[cfg(test)]
mod quick_update_test;
