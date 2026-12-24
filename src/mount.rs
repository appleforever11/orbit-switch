//! Export one MTP storage to the OS, using only a private loopback WebDAV
//! endpoint. The library revalidates the storage on every USB operation.
use crate::library::{self, Drive, Entry, Output, Progress, Task};
use anyhow::{Context, Result, ensure};
use bytes::{Buf, Bytes};
use dav_server::{DavHandler, DavMethodSet, body::Body, davpath::DavPath, fs::*, memls::MemLs};
use hyper::{Response, StatusCode, server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use std::{
    collections::HashMap,
    convert::Infallible,
    io::SeekFrom,
    net::TcpListener,
    path::PathBuf,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

#[cfg(target_os = "macos")]
pub const MANAGER: &str = "Finder";
#[cfg(target_os = "linux")]
pub const MANAGER: &str = "Files";
type Path = Vec<String>;

fn components(path: &DavPath) -> FsResult<Path> {
    let names = path
        .as_rel_ospath()
        .iter()
        .map(|v| {
            v.to_str()
                .filter(|n| library::allowed_name(n))
                .map(str::to_owned)
                .ok_or(FsError::NotFound)
        })
        .collect::<FsResult<Path>>()?;
    if names.len() > 80 {
        return Err(FsError::PathTooLong);
    }
    Ok(names)
}
#[derive(Clone, Debug)]
struct Node {
    name: String,
    directory: bool,
    size: u64,
    time: SystemTime,
}
impl DavMetaData for Node {
    fn is_symlink(&self) -> bool {
        false
    }
    fn len(&self) -> u64 {
        self.size
    }
    fn modified(&self) -> FsResult<SystemTime> {
        Ok(self.time)
    }
    fn is_dir(&self) -> bool {
        self.directory
    }
}
impl DavDirEntry for Node {
    fn name(&self) -> Vec<u8> {
        self.name.as_bytes().to_owned()
    }
    fn metadata(&self) -> FsFuture<'_, Box<dyn DavMetaData>> {
        Box::pin(async move { Ok(Box::new(self.clone()) as Box<dyn DavMetaData>) })
    }
}
#[derive(Default, Debug)]
struct Index {
    last: Option<(Path, Instant, Vec<Entry>)>,
    // Finder reserves a filename with an empty PUT before sending its data.
    // Never create or replace a real file for those preliminary requests.
    reserved: HashMap<Path, Instant>,
}
#[derive(Clone, Debug)]
struct Card {
    drive: Drive,
    started: SystemTime,
    stopped: Arc<AtomicBool>,
    index: Arc<Mutex<Index>>,
}
impl Card {
    fn node(&self, name: String, directory: bool, size: u64) -> Node {
        Node {
            name,
            directory,
            size,
            time: self.started,
        }
    }
    async fn run(&self, task: Task) -> FsResult<Output> {
        let drive = self.drive.clone();
        let stop = self.stopped.clone();
        tokio::task::spawn_blocking(move || {
            library::perform(
                drive.source.clone(),
                Some(drive),
                task,
                &Progress {
                    cancel: &stop,
                    update: &|_| {},
                },
            )
        })
        .await
        .map_err(|_| FsError::GeneralFailure)?
        .map_err(|_| FsError::GeneralFailure)
    }
    async fn list(&self, path: &Path) -> FsResult<Vec<Entry>> {
        if let Some((last, t, items)) = &self.index.lock().unwrap().last
            && last == path
            && t.elapsed() < Duration::from_millis(1450)
        {
            return Ok(items.clone());
        }
        let Output::Folder(f) = self.run(Task::List(path.clone())).await? else {
            return Err(FsError::GeneralFailure);
        };
        self.index.lock().unwrap().last = Some((path.clone(), Instant::now(), f.entries.clone()));
        Ok(f.entries)
    }
    async fn entry(&self, path: &Path) -> FsResult<Option<Entry>> {
        let mut parent = path.clone();
        let name = parent.pop().ok_or(FsError::Forbidden)?;
        Ok(self
            .list(&parent)
            .await?
            .into_iter()
            .find(|e| e.name.eq_ignore_ascii_case(&name)))
    }
    fn pending(&self, path: &Path) -> bool {
        let mut state = self.index.lock().unwrap();
        state
            .reserved
            .retain(|_, time| time.elapsed() < Duration::from_secs(90));
        state.reserved.contains_key(path)
    }
}
impl DavFileSystem for Card {
    fn metadata<'a>(&'a self, path: &'a DavPath) -> FsFuture<'a, Box<dyn DavMetaData>> {
        Box::pin(async move {
            let names = components(path)?;
            let meta = if names.is_empty() {
                self.node(String::new(), true, 0)
            } else if let Some(e) = self.entry(&names).await? {
                self.node(e.name, e.folder, e.size)
            } else if self.pending(&names) {
                self.node(names.last().unwrap().clone(), false, 0)
            } else {
                return Err(FsError::NotFound);
            };
            Ok(Box::new(meta) as Box<dyn DavMetaData>)
        })
    }
    fn symlink_metadata<'a>(&'a self, path: &'a DavPath) -> FsFuture<'a, Box<dyn DavMetaData>> {
        DavFileSystem::metadata(self, path)
    }
    fn get_quota(&self) -> FsFuture<'_, (u64, Option<u64>)> {
        Box::pin(async move {
            Ok((
                self.drive.capacity.saturating_sub(self.drive.free),
                Some(self.drive.capacity),
            ))
        })
    }
    fn read_dir<'a>(
        &'a self,
        path: &'a DavPath,
        _: ReadDirMeta,
    ) -> FsFuture<'a, FsStream<Box<dyn DavDirEntry>>> {
        Box::pin(async move {
            let entries = self.list(&components(path)?).await?;
            let time = self.started;
            let items = entries.into_iter().map(move |e| {
                Ok(Box::new(Node {
                    name: e.name,
                    directory: e.folder,
                    size: e.size,
                    time,
                }) as Box<dyn DavDirEntry>)
            });
            Ok(Box::pin(futures_lite::stream::iter(items)) as FsStream<Box<dyn DavDirEntry>>)
        })
    }
    fn create_dir<'a>(&'a self, path: &'a DavPath) -> FsFuture<'a, ()> {
        Box::pin(async move {
            if !self.drive.writable {
                return Err(FsError::Forbidden);
            }
            let mut parts = components(path)?;
            let name = parts.pop().ok_or(FsError::Forbidden)?;
            self.run(Task::CreateDir(parts, name)).await?;
            self.index.lock().unwrap().last = None;
            Ok(())
        })
    }
    fn open<'a>(
        &'a self,
        path: &'a DavPath,
        options: OpenOptions,
    ) -> FsFuture<'a, Box<dyn DavFile>> {
        Box::pin(async move {
            let names = components(path)?;
            let name = names.last().ok_or(FsError::Forbidden)?.clone();
            let entry = self.entry(&names).await?;
            let tmp = tempfile::Builder::new().prefix("orbit-file-").tempdir()?;
            let disk = tmp.path().join(&name);
            let (file, size) = if options.write {
                if !self.drive.writable || options.append || entry.is_some() {
                    return Err(FsError::Forbidden);
                }
                if let Some(size) = options.size
                    && fs2::available_space(tmp.path())? < size
                {
                    return Err(FsError::InsufficientStorage);
                }
                if !options.create && !self.pending(&names) {
                    return Err(FsError::NotFound);
                }
                (tokio::fs::File::create(&disk).await?, 0)
            } else {
                let entry = entry.filter(|e| !e.folder).ok_or(FsError::NotFound)?;
                let size = entry.size;
                if fs2::available_space(tmp.path())? < size {
                    return Err(FsError::InsufficientStorage);
                }
                self.run(Task::Export(
                    names[..names.len() - 1].to_vec(),
                    entry,
                    tmp.path().to_owned(),
                ))
                .await?;
                (tokio::fs::File::open(&disk).await?, size)
            };
            Ok(Box::new(Transfer {
                card: self.clone(),
                path: names,
                node: self.node(name, false, size),
                file,
                dir: tmp,
                writing: options.write,
                expected: options.size,
            }) as Box<dyn DavFile>)
        })
    }
}
#[derive(Debug)]
struct Transfer {
    card: Card,
    path: Path,
    node: Node,
    file: tokio::fs::File,
    dir: tempfile::TempDir,
    writing: bool,
    expected: Option<u64>,
}
impl DavFile for Transfer {
    fn metadata(&mut self) -> FsFuture<'_, Box<dyn DavMetaData>> {
        Box::pin(async move { Ok(Box::new(self.node.clone()) as Box<dyn DavMetaData>) })
    }
    fn read_bytes(&mut self, count: usize) -> FsFuture<'_, Bytes> {
        Box::pin(async move {
            let mut data = vec![0; count.min(crate::transfer::CHUNK)];
            let n = self.file.read(&mut data).await?;
            data.truncate(n);
            Ok(data.into())
        })
    }
    fn seek(&mut self, pos: SeekFrom) -> FsFuture<'_, u64> {
        Box::pin(async move {
            if self.writing {
                return Err(FsError::Forbidden);
            }
            Ok(self.file.seek(pos).await?)
        })
    }
    fn write_buf(&mut self, mut buf: Box<dyn Buf + Send>) -> FsFuture<'_, ()> {
        Box::pin(async move {
            while buf.has_remaining() {
                let count = buf.remaining().min(crate::transfer::CHUNK);
                self.write_bytes(buf.copy_to_bytes(count)).await?;
            }
            Ok(())
        })
    }
    fn write_bytes(&mut self, data: Bytes) -> FsFuture<'_, ()> {
        Box::pin(async move {
            if !self.writing {
                return Err(FsError::Forbidden);
            }
            let size = self
                .node
                .size
                .checked_add(data.len() as u64)
                .ok_or(FsError::TooLarge)?;
            if self.expected.is_some_and(|n| size > n) {
                return Err(FsError::GeneralFailure);
            }
            self.file.write_all(&data).await?;
            self.node.size = size;
            Ok(())
        })
    }
    fn flush(&mut self) -> FsFuture<'_, ()> {
        Box::pin(async move {
            if !self.writing {
                return Ok(());
            }
            if self.expected.is_some_and(|n| n != self.node.size) {
                return Err(FsError::GeneralFailure);
            }
            self.file.flush().await?;
            if self.node.size == 0 {
                self.card
                    .index
                    .lock()
                    .unwrap()
                    .reserved
                    .insert(self.path.clone(), Instant::now());
            } else {
                let parent = self.path[..self.path.len() - 1].to_owned();
                let disk = self.dir.path().join(&self.node.name);
                self.card.run(Task::Upload(parent, vec![disk])).await?;
                let mut state = self.card.index.lock().unwrap();
                state.last = None;
                state.reserved.remove(&self.path);
            }
            self.writing = false;
            Ok(())
        })
    }
}

struct Bridge {
    url: String,
    stopped: Arc<AtomicBool>,
}
impl Bridge {
    fn start(drive: Drive) -> Result<Self> {
        let socket = TcpListener::bind(("127.0.0.1", 0))?;
        socket.set_nonblocking(true)?;
        let authority = socket.local_addr()?.to_string();
        let mut nonce = [0u8; 24];
        getrandom::fill(&mut nonce)
            .map_err(|_| anyhow::anyhow!("Could not allocate a private mount address"))?;
        let prefix = format!(
            "/orbit-{}",
            nonce.iter().map(|v| format!("{v:02x}")).collect::<String>()
        );
        let url = format!("http://{authority}{prefix}/");
        let stopped = Arc::new(AtomicBool::new(false));
        let card = Card {
            drive: drive.clone(),
            started: SystemTime::now(),
            stopped: stopped.clone(),
            index: Default::default(),
        };
        let builder = DavHandler::builder()
            .filesystem(Box::new(card))
            .strip_prefix(&prefix);
        let handler = if drive.writable {
            builder
                .locksystem(MemLs::new())
                .methods(DavMethodSet::from_vec(vec![
                    "webdav-ro",
                    "put",
                    "lock",
                    "unlock",
                    "mkcol",
                ])?)
        } else {
            builder.methods(DavMethodSet::WEBDAV_RO)
        }
        .build_handler();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let listener = {
            let _enter = rt.enter();
            tokio::net::TcpListener::from_std(socket)?
        };
        let stop = stopped.clone();
        thread::Builder::new()
            .name("orbit-volume".into())
            .spawn(move || {
                rt.block_on(async move {
                    while !stop.load(Ordering::Acquire) {
                        let Ok(Ok((stream, _))) =
                            tokio::time::timeout(Duration::from_millis(300), listener.accept())
                                .await
                        else {
                            continue;
                        };
                        let handler = handler.clone();
                        let host = authority.clone();
                        let prefix = prefix.clone();
                        tokio::spawn(async move {
                            let task =
                                service_fn(move |req: hyper::Request<hyper::body::Incoming>| {
                                    let valid =
                                        req.headers()
                                            .get("host")
                                            .is_some_and(|v| v == host.as_str())
                                            && !req.headers().contains_key("origin")
                                            && req.uri().path().strip_prefix(&prefix).is_some_and(
                                                |s| s.is_empty() || s.starts_with('/'),
                                            );
                                    let server = handler.clone();
                                    async move {
                                        let result = if valid {
                                            server.handle(req).await
                                        } else {
                                            let mut r = Response::new(Body::empty());
                                            *r.status_mut() = StatusCode::NOT_FOUND;
                                            r
                                        };
                                        Ok::<_, Infallible>(result)
                                    }
                                });
                            let _ = http1::Builder::new()
                                .serve_connection(TokioIo::new(stream), task)
                                .await;
                        });
                    }
                });
                rt.shutdown_timeout(Duration::from_secs(3));
            })?;
        Ok(Self { url, stopped })
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
    }
}

pub struct Mount {
    pub drive: Drive,
    _bridge: Bridge,
    lease: Option<library::FinderLease>,
    path: PathBuf,
    active: bool,
}
impl Mount {
    #[cfg(test)]
    pub fn new(drive: Drive) -> Result<Self> {
        Self::with_lease(drive, None)
    }
    pub fn with_lease(drive: Drive, lease: Option<library::FinderLease>) -> Result<Self> {
        ensure!(drive.is_sd(), "Choose the console’s microSD card");
        let lease = match lease {
            Some(active) => Some(active),
            None => library::FinderLease::acquire(&drive.source)?,
        };
        if lease.is_some() {
            let cancel = Default::default();
            let progress = Progress {
                cancel: &cancel,
                update: &|_| {},
            };
            library::perform(
                drive.source.clone(),
                Some(drive.clone()),
                Task::List(vec![]),
                &progress,
            )?;
        }
        let bridge = Bridge::start(drive.clone())?;
        #[cfg(target_os = "macos")]
        let path = {
            let path = tempfile::Builder::new()
                .prefix("Orbit-microSD-")
                .tempdir()?
                .keep();
            let options = if drive.writable {
                "nodev,nosuid,noexec"
            } else {
                "nodev,nosuid,noexec,rdonly"
            };
            let output = Command::new("/sbin/mount_webdav")
                .args(["-S", "-v", "Orbit microSD", "-o", options, &bridge.url])
                .arg(&path)
                .output()
                .context("Could not start the Finder mount service")?;
            if !output.status.success() {
                let _ = std::fs::remove_dir(&path);
                anyhow::bail!(
                    "Finder could not mount the card ({}). Check USB and retry.",
                    output.status
                );
            }
            path
        };
        #[cfg(target_os = "linux")]
        let path = {
            let uri = bridge.url.replacen("http://", "dav://", 1);
            let output = Command::new("gio")
                .args(["mount", &uri])
                .stdin(std::process::Stdio::null())
                .output()
                .context("Install gio and the GVfs WebDAV backend")?;
            ensure!(
                output.status.success(),
                "Files could not mount the card. Check your desktop session and install gvfs-backends."
            );
            PathBuf::from(uri)
        };
        Ok(Self {
            drive,
            _bridge: bridge,
            lease,
            path,
            active: true,
        })
    }
    pub fn show(&self) -> Result<()> {
        #[cfg(target_os = "macos")]
        let status = Command::new("/usr/bin/open").arg(&self.path).status()?;
        #[cfg(target_os = "linux")]
        let status = Command::new("gio").arg("open").arg(&self.path).status()?;
        ensure!(status.success(), "Could not open {MANAGER}");
        Ok(())
    }
    pub fn unmount(&mut self) -> Result<()> {
        if !self.active {
            return Ok(());
        }
        #[cfg(target_os = "macos")]
        {
            use std::os::unix::fs::MetadataExt;
            let parent = self.path.parent().context("No mount parent")?;
            if self.path.metadata()?.dev() != parent.metadata()?.dev() {
                let status = Command::new("/sbin/umount").arg(&self.path).status()?;
                ensure!(
                    status.success(),
                    "Close open files on the card and try ejecting again."
                );
            }
            let _ = std::fs::remove_dir(&self.path);
        }
        #[cfg(target_os = "linux")]
        {
            ensure!(
                Command::new("gio")
                    .args(["mount", "-u"])
                    .arg(&self.path)
                    .output()?
                    .status
                    .success(),
                "Files could not eject the card."
            );
        }
        self.active = false;
        self.lease.take();
        Ok(())
    }
}
impl Drop for Mount {
    fn drop(&mut self) {
        let _ = self.unmount();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use library::Source;
    fn local_card(root: &std::path::Path) -> Drive {
        Drive {
            source: Source::Local(root.to_owned()),
            id: 0,
            title: "!SD Card".to_owned(),
            writable: true,
            capacity: fs2::total_space(root).unwrap(),
            free: fs2::available_space(root).unwrap(),
        }
    }
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "Uses the Finder mount service with a temporary large file"]
    fn mounted_large_file() -> Result<()> {
        mounted_copy(128 * 1024 * 1024 + 12345)
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "Uses the Finder mount service and multiple GiB of temporary disk space"]
    fn mounted_past_four_gib() -> Result<()> {
        mounted_copy((1u64 << 32) + 12345)
    }

    #[cfg(target_os = "macos")]
    fn mounted_copy(size: u64) -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mac = tempfile::tempdir()?;
        ensure!(
            fs2::available_space(tmp.path())? > 4 * size,
            "Need space for the mount cache and copies"
        );

        let input = mac.path().join("input.bin");
        crate::transfer::fixture(&input, size)?;
        let mut mount = Mount::new(local_card(tmp.path()))?;
        let name = "Orbit large copy.bin";
        let mut source = std::fs::File::open(&input)?;
        {
            let mut dest = std::fs::File::create_new(mount.path.join(name))
                .context("opening a new file through the Finder mount")?;
            ensure!(
                std::io::copy(&mut source, &mut dest).context("writing to the Finder mount")?
                    == size
            );
            // WebDAV commits on close. macOS F_FULLFSYNC is for local disks.
            std::io::Write::flush(&mut dest)?;
        }
        mount.unmount()?;
        let output = tmp.path().join(name);
        crate::transfer::check_fixture(&output, size)?;
        ensure!(
            Command::new("/usr/bin/cmp")
                .arg(&input)
                .arg(&output)
                .status()?
                .success()
        );
        Ok(())
    }

    #[test]
    #[ignore = "Uses the logged-in desktop’s WebDAV mount service and a temporary fixture"]
    fn mounted_fixture() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let read = "Orbit copy 1.txt";
        let write = "Orbit copy 2.txt";
        std::fs::write(tmp.path().join(read), b"from card")?;
        let mut m = Mount::new(local_card(tmp.path()))?;
        #[cfg(target_os = "macos")]
        {
            ensure!(std::fs::read(m.path.join(read))? == b"from card");
            std::fs::write(m.path.join(write), b"from desktop")?;
        }
        #[cfg(target_os = "linux")]
        {
            let uri = m.path.to_string_lossy();
            let output = Command::new("gio")
                .args(["cat", &format!("{uri}Orbit%20copy%201.txt")])
                .output()?;
            ensure!(output.stdout == b"from card");
            let file = tmp.path().join("send.txt");
            std::fs::write(&file, b"from desktop")?;
            ensure!(
                Command::new("gio")
                    .arg("copy")
                    .arg(file)
                    .arg(format!("{uri}Orbit%20copy%202.txt"))
                    .status()?
                    .success()
            );
        }
        ensure!(std::fs::read(tmp.path().join(write))? == b"from desktop");
        m.unmount()?;
        Ok(())
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
#[ignore = "Read-only check of an already-installed Orbit Link via the mounted Switch 2 card"]
fn connected_card() -> Result<()> {
    let source = library::discover()?
        .into_iter()
        .find(|s| matches!(s,library::Source::Usb{product,..} if product.contains("Switch 2")))
        .context("Connect Switch 2")?;
    let flag = library::Cancel::default();
    let progress = Progress {
        cancel: &flag,
        update: &|_| {},
    };
    let lease = library::FinderLease::acquire(&source)?;
    let Output::Drives(drives) = library::perform(source.clone(), None, Task::Probe, &progress)?
    else {
        anyhow::bail!("No storage")
    };
    let sd = drives
        .into_iter()
        .find(Drive::is_sd)
        .context("No SD volume")?;
    let mut mount = Mount::with_lease(sd.clone(), lease)?;
    if std::env::var_os("ORBIT_TEST_IDLE").is_some() {
        println!("Mounted. Waiting for camera discovery and Finder cache expiry.");
        std::thread::sleep(Duration::from_secs(14));
    }
    let from_mount = std::fs::read(mount.path.join("switch/OrbitLink/OrbitLink.nro"))?;
    let tmp = tempfile::tempdir()?;
    let folder = vec!["switch".to_owned(), "OrbitLink".to_owned()];
    let Output::Folder(list) = library::perform(
        source.clone(),
        Some(sd.clone()),
        Task::List(folder.clone()),
        &progress,
    )?
    else {
        anyhow::bail!("No card listing")
    };
    let e = list
        .entries
        .into_iter()
        .find(|e| e.name == "OrbitLink.nro")
        .context("No companion installed")?;
    library::perform(
        source,
        Some(sd),
        Task::Export(folder, e, tmp.path().to_owned()),
        &progress,
    )?;
    ensure!(from_mount == std::fs::read(tmp.path().join("OrbitLink.nro"))?);
    println!("Matched {} bytes across both readers", from_mount.len());
    mount.unmount()?;
    Ok(())
}
