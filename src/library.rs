//! An MTP session is scoped to one operation. Always reopen the selected
//! device and resolve the path again since handles can change on reconnect.
use crate::transfer::{add_app, homebrew, upload_new, valid_name};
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Local(PathBuf),
    Usb {
        location: u64,
        product: String,
        pid: u16,
    },
}
impl Source {
    pub fn label(&self) -> String {
        match self {
            Self::Local(p) => p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            Self::Usb { product, .. } => format!("{product} · USB"),
        }
    }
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
                "Nintendo Switch".into()
            } else {
                product
            },
            pid: d.product_id,
        });
    }
    let mut roots = vec![PathBuf::from("/Volumes")];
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
    pub drive: Drive,
    pub path: Vec<String>,
    pub entries: Vec<Entry>,
}
#[derive(Clone, Debug)]
pub enum Task {
    Probe,
    List(Vec<String>),
    Export(Vec<String>, Entry, PathBuf),
    Install(PathBuf),
    Upload(Vec<String>, PathBuf),
    CreateDir(Vec<String>, String),
}
#[derive(Debug)]
pub enum Output {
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
    fn check(&self) -> Result<()> {
        ensure!(
            !self.cancel.load(Ordering::Relaxed),
            "Copy stopped. Completed files were kept."
        );
        Ok(())
    }
}
enum Fs<'a> {
    Local(&'a Path),
    Remote(&'a Storage),
}
#[derive(Clone)]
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
    let mut v = vec![];
    match fs {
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
            for f in s.list_objects(at.parent).await? {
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
        (progress.update)(format!("Copying {}  ·  {} complete", entry.name, count));
        let mut out = tempfile::NamedTempFile::new_in(parent)?;
        let mut size = 0;
        match fs {
            Fs::Local(_) => {
                let path = folder.local.join(&entry.name);
                ensure!(
                    path.symlink_metadata()?.file_type().is_file(),
                    "Not a regular file"
                );
                let mut f = fs::File::open(path)?;
                let mut buf = vec![0; 1024 * 1024];
                loop {
                    progress.check()?;
                    let n = f.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    out.write_all(&buf[..n])?;
                    size += n as u64;
                }
            }
            Fs::Remote(s) => {
                let mut dl = s
                    .download(
                        entry.id.context("Missing USB file handle")?,
                        ByteRange::Full,
                    )
                    .await?;
                while let Some(chunk) = dl.next_chunk().await {
                    let chunk = chunk?;
                    if progress.check().is_err() {
                        let _ = dl.cancel(Duration::from_secs(2)).await;
                        progress.check()?;
                    }
                    out.write_all(&chunk)?;
                    size += chunk.len() as u64;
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
fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().context("Invalid destination")?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path)?;
    ensure!(fs::read(path)? == bytes, "Readback failed");
    Ok(())
}
async fn operation(
    fs: Fs<'_>,
    drive: Drive,
    task: Task,
    progress: &Progress<'_>,
) -> Result<Output> {
    progress.check()?;
    match task {
        Task::Probe => Ok(Output::Drives(vec![drive])),
        Task::List(path) => {
            let here = resolve(&fs, &path).await?;
            let entries = list(&fs, &here).await?;
            Ok(Output::Folder(Listing {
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
            export(&fs, &here, current, dest, progress).await
        }
        Task::Install(file) => {
            ensure!(drive.writable, "Read-only storage");
            let name = file
                .file_stem()
                .and_then(|n| n.to_str())
                .context("Missing name")?;
            let app = if name.starts_with("OrbitLink-Switch") {
                "OrbitLink"
            } else {
                name
            };
            ensure!(allowed_name(app), "Invalid app name");
            let data = homebrew(&file)?;
            match fs {
                Fs::Remote(s) => add_app(s, app, data).await?,
                Fs::Local(root) => {
                    let dir = local_folder(root, &["switch".to_owned()])?.join(app);
                    ensure!(
                        !dir.with_extension("nro").try_exists()?,
                        "Homebrew already exists"
                    );
                    fs::create_dir(&dir)
                        .context("Create a new app directory. Existing apps are kept.")?;
                    write_new(&dir.join(format!("{app}.nro")), &data)?;
                }
            }
            Ok(Output::Saved(format!("Verified /switch/{app}/{app}.nro")))
        }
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
            }
            Ok(Output::Saved("Folder created".into()))
        }
        Task::Upload(path, file) => {
            ensure!(drive.writable, "This storage is read-only");
            let name = file
                .file_name()
                .and_then(|n| n.to_str())
                .context("Missing name")?;
            ensure!(allowed_name(name), "Unsupported name");
            let mut data = vec![];
            fs::File::open(&file)?
                .take(128 * 1024 * 1024 + 1)
                .read_to_end(&mut data)?;
            ensure!(
                data.len() <= 128 * 1024 * 1024,
                "Sending is limited to 128 MB per file"
            );
            let folder = resolve(&fs, &path).await?;
            match fs {
                Fs::Remote(s) => upload_new(s, folder.parent, name, data).await?,
                Fs::Local(_) => write_new(&folder.local.join(name), &data)?,
            }
            Ok(Output::Saved(format!("Sent and verified {name}")))
        }
    }
}

pub fn perform(
    source: Source,
    drive: Option<Drive>,
    task: Task,
    progress: &Progress<'_>,
) -> Result<Output> {
    // Most MTP responders allow one session at a time. Share that session
    // boundary between Orbit's browser and all file-manager requests.
    static USB: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _usb =
        matches!(source, Source::Usb { .. }).then(|| USB.lock().unwrap_or_else(|e| e.into_inner()));
    progress.check()?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(async {
        match &source {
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
                operation(Fs::Local(p), local, task, progress).await
            }
            Source::Usb { location, .. } => {
                ensure!(discover()?.contains(&source), "USB device disconnected");
                let device = MtpDevice::builder()
                    .timeout(Duration::from_secs(15))
                    .open_by_location(*location)
                    .await
                    .context("Cannot open USB. Close other transfer apps, then retry.")?;
                let result = async {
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
                    operation(Fs::Remote(storage), now, task, progress).await
                }
                .await;
                let close = device.close().await;
                let out = result?;
                close.context("Session ended unexpectedly. Refresh before retrying.")?;
                Ok(out)
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfer::valid_name;
    use mtp_rs::virtual_device::{VirtualDeviceConfig, VirtualStorageConfig};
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
        let up = Task::Upload(vec!["JKSV".into()], f);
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
                add_app(s, "OrbitTest", data.clone()).await.unwrap();
                assert!(add_app(s, "OrbitTest", data.clone()).await.is_err());
                let path = vec!["switch".into(), "OrbitTest".into()];
                let Output::Folder(list) =
                    operation(Fs::Remote(s), drive.clone(), Task::List(path.clone()), &p)
                        .await
                        .unwrap()
                else {
                    panic!()
                };
                operation(
                    Fs::Remote(s),
                    drive,
                    Task::Export(path, list.entries[0].clone(), mac.path().to_owned()),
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
    #[ignore = "Requires Orbit Link already on the connected Switch 2 SD card"]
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
        let path = vec!["switch".into(), "OrbitLink".into()];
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
            .find(|e| e.name == "OrbitLink.nro")
            .context("No Orbit Link")?;
        let target = tempfile::tempdir()?;
        perform(
            src,
            Some(drive),
            Task::Export(path, file, target.path().into()),
            &progress,
        )?;
        ensure!(
            fs::read(target.path().join("OrbitLink.nro"))?
                == fs::read(
                    std::env::var_os("ORBIT_LINK_EXPECTED")
                        .map(PathBuf::from)
                        .unwrap_or_else(|| PathBuf::from(
                            "target/companions/OrbitLink-Switch2.nro"
                        ))
                )?,
            "Unexpected file contents"
        );
        Ok(())
    }
}
