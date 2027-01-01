use crate::library::{self, Drive, Entry, Output, Progress, Task};
use anyhow::Result;
use bytes::{Buf, Bytes};
use dav_server::{DavHandler, DavMethodSet, body::Body, davpath::DavPath, fs::*, memls::MemLs};
use hyper::{Response, StatusCode, server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use std::{
    collections::HashMap,
    convert::Infallible,
    io::SeekFrom,
    net::TcpListener,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

type Path = Vec<String>;

fn visible(name: &str) -> bool {
    library::allowed_name(name)
        && !matches!(
            name.to_ascii_lowercase().as_str(),
            "orbit-drive.key"
                | "pairing.bin"
                | "receipt.bin"
                | "directory.bin"
                | "undone.bin"
                | "install.part"
        )
}
fn components(path: &DavPath) -> FsResult<Path> {
    let names = path
        .as_rel_ospath()
        .iter()
        .map(|v| {
            v.to_str()
                .filter(|n| visible(n))
                .map(crate::dockless::nfc)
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
type Runner = Arc<dyn Fn(Drive, Task) -> Result<Output> + Send + Sync>;
#[derive(Clone)]
struct Card {
    drive: Drive,
    runner: Runner,
    started: SystemTime,
    stopped: Arc<AtomicBool>,
    index: Arc<Mutex<Index>>,
    serial: Arc<tokio::sync::Mutex<()>>,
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
        let _guard = self.serial.lock().await;
        let drive = self.drive.clone();
        let runner = self.runner.clone();
        tokio::task::spawn_blocking(move || runner(drive, task))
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
        let Output::Folder(mut f) = self.run(Task::List(path.clone())).await? else {
            return Err(FsError::GeneralFailure);
        };
        f.entries.retain(|row| visible(&row.name));
        self.index.lock().unwrap().last = Some((path.clone(), Instant::now(), f.entries.clone()));
        Ok(f.entries)
    }
    async fn entry(&self, path: &Path) -> FsResult<Option<Entry>> {
        let mut parent = path.clone();
        let name = parent.pop().ok_or(FsError::Forbidden)?;
        let rows=self.list(&parent).await?;
        let mut matches=rows.into_iter().filter(|e|crate::dockless::nfc(&e.name).eq_ignore_ascii_case(&crate::dockless::nfc(&name)));
        let first=matches.next();
        if matches.next().is_some(){return Err(FsError::Forbidden);}
        Ok(first)
    }
    // A new zero-length file has no second PUT on macOS. Commit it only
    // after a successful unlock, never during preflight or an aborted body.
    async fn finish_empty(&self, mut path: Path) -> FsResult<()> {
        if !self.drive.writable
            || !self.pending(&path)
            || self.index.lock().unwrap().reserved.remove(&path).is_none()
        {
            return Ok(());
        }
        let name = path.pop().ok_or(FsError::Forbidden)?;
        let tmp = tempfile::Builder::new().prefix("orbit-empty-").tempdir()?;
        let file = tmp.path().join(name);
        std::fs::File::create_new(&file)?;
        self.run(Task::Upload(path, vec![file])).await?;
        self.index.lock().unwrap().last = None;
        Ok(())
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
            if self.drive.capacity == 0 {
                return Err(FsError::NotImplemented);
            }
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
                // A data PUT supersedes the preliminary reservation, including
                // when the new request is cancelled or its body is truncated.
                self.index.lock().unwrap().reserved.remove(&names);
                (tokio::fs::File::create(&disk).await?, 0)
            } else {
                let entry = entry.filter(|e| !e.folder).ok_or(FsError::NotFound)?;
                let size = entry.size;
                if fs2::available_space(tmp.path())? < size {
                    return Err(FsError::InsufficientStorage);
                }
                let disk=tmp.path().join(&entry.name);
                self.run(Task::Export(
                    names[..names.len() - 1].to_vec(),
                    entry,
                    tmp.path().to_owned(),
                ))
                .await?;
                let opened=tokio::fs::File::open(&disk).await?;
                if opened.metadata().await?.len()!=size{return Err(FsError::GeneralFailure);}
                (opened,size)
            };
            Ok(Box::new(Transfer {
                card: self.clone(),
                path: names,
                node: self.node(name, false, size),
                file,
                dir: tmp,
                position:0,
                writing: options.write,
                expected: options.size,
            }) as Box<dyn DavFile>)
        })
    }
}
struct Transfer {
    card: Card,
    path: Path,
    node: Node,
    file: tokio::fs::File,
    dir: tempfile::TempDir,
    position:u64,
    writing: bool,
    expected: Option<u64>,
}
impl std::fmt::Debug for Transfer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Orbit DAV transfer")
    }
}
impl DavFile for Transfer {
    fn metadata(&mut self) -> FsFuture<'_, Box<dyn DavMetaData>> {
        Box::pin(async move { Ok(Box::new(self.node.clone()) as Box<dyn DavMetaData>) })
    }
    fn read_bytes(&mut self, count: usize) -> FsFuture<'_, Bytes> {
        Box::pin(async move {
            // dav-server pads an unexpected EOF with zeroes. Fail the request
            // instead. Read the exact requested range from the verified stage.
            let n=(count.min(crate::transfer::CHUNK) as u64).min(self.node.size.saturating_sub(self.position)) as usize;
            if n==0 && count>0{return Err(FsError::GeneralFailure);}
            let mut data=vec![0;n];
            self.file.read_exact(&mut data).await.map_err(|_|FsError::GeneralFailure)?;
            self.position+=n as u64;
            Ok(data.into())
        })
    }
    fn seek(&mut self, pos: SeekFrom) -> FsFuture<'_, u64> {
        Box::pin(async move {
            if self.writing {
                return Err(FsError::Forbidden);
            }
            self.position=self.file.seek(pos).await?;
            Ok(self.position)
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

pub(super) struct Bridge {
    pub(super) url: String,
    worker: Option<thread::JoinHandle<()>>,
    stopped: Arc<AtomicBool>,
}
impl Bridge {
    pub(super) fn start(drive: Drive) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        Self::listen(
            drive,
            Arc::new(move |drive, task| {
                anyhow::ensure!(!cancel.load(Ordering::Acquire), "Volume ejected");
                if let library::Source::Orbit(token) = &drive.source {
                    return crate::dockless::finder_task(token, &drive, task);
                }
                library::perform(
                    drive.source.clone(),
                    Some(drive),
                    task,
                    &Progress {
                        cancel: &cancel,
                        update: &|_| {},
                    },
                )
            }),
            stop,
        )
    }
    #[cfg(all(test, target_os = "macos"))]
    pub(super) fn with_runner(drive: Drive, runner: Runner) -> Result<Self> {
        Self::listen(drive, runner, Default::default())
    }
    fn listen(drive: Drive, runner: Runner, stopped: Arc<AtomicBool>) -> Result<Self> {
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
        let card = Card {
            runner,
            drive: drive.clone(),
            started: SystemTime::now(),
            stopped: stopped.clone(),
            index: Default::default(),
            serial: Default::default(),
        };
        let builder = DavHandler::builder()
            .filesystem(Box::new(card.clone()))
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
        let worker = thread::Builder::new()
            .name("orbit-volume".into())
            .spawn(move || {
                rt.block_on(async move {
                    while !stop.load(Ordering::Acquire) {
                        let Ok(Ok((stream, _))) =
                            tokio::time::timeout(Duration::from_millis(80), listener.accept())
                                .await
                        else {
                            continue;
                        };
                        let card = card.clone();
                        let handler = handler.clone();
                        let host = authority.clone();
                        let prefix = prefix.clone();
                        tokio::spawn(async move {
                            let task =
                                service_fn(move |req: hyper::Request<hyper::body::Incoming>| {
                                    #[cfg(test)]
                                    let method = req.method().clone();
                                    #[cfg(windows)] let debug=std::env::args().nth(1).as_deref()==Some("--check-explorer");
                                    #[cfg(windows)] let op=req.method().clone();
                                    #[cfg(windows)]
                                    let discovery = req.uri().path()=="/" && req.headers().get("host").is_some_and(|v| v==host.as_str()) && !req.headers().contains_key("origin") && matches!(req.method().as_str(),"OPTIONS"|"PROPFIND");
                                    let valid =
                                        req.headers()
                                            .get("host")
                                            .is_some_and(|v| v == host.as_str())
                                            && !req.headers().contains_key("origin")
                                            && req.uri().path().strip_prefix(&prefix).is_some_and(
                                                |s| s.is_empty() || s.starts_with('/'),
                                            );
                                    // macOS can report a successful close even when a late PUT
                                    // is refused. Reject the initial write lock on existing files.
                                    let lock = valid && req.method().as_str() == "LOCK";
                                    let unlock = valid && req.method().as_str() == "UNLOCK";
                                    let target = (lock || unlock).then(|| {
                                        let mut path = DavPath::from_uri(req.uri()).ok()?;
                                        path.set_prefix(&prefix).ok()?;
                                        components(&path).ok()
                                    });
                                    let card = card.clone();
                                    let server = handler.clone();
                                    async move {
                                        #[cfg(windows)]
                                        if discovery {
                                            if debug {eprintln!("Explorer discovery {}",op)}
                                            // The redirector probes the server root. Never enumerate
                                            // mounts or expose the random card prefix on this route.
                                            let mut r=Response::builder().header("DAV","1, 2").header("MS-Author-Via","DAV").header("Allow","OPTIONS, PROPFIND, GET, HEAD");
                                            let body=if req.method()=="PROPFIND"{
                                                r=r.status(207).header("Content-Type","application/xml; charset=utf-8");
                                                Body::from(r#"<?xml version="1.0" encoding="utf-8"?><D:multistatus xmlns:D="DAV:"><D:response><D:href>/</D:href><D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response></D:multistatus>"#)
                                            }else{Body::empty()};
                                            return Ok::<_, Infallible>(r.body(body).unwrap());
                                        }
                                        let deny = match &target {
                                            Some(Some(path)) if !path.is_empty() => {
                                                lock && !matches!(card.entry(path).await, Ok(None))
                                            }
                                            Some(_) => true,
                                            None => false,
                                        };
                                        let mut result = if deny {
                                            let mut r = Response::new(Body::empty());
                                            *r.status_mut() = StatusCode::FORBIDDEN;
                                            r
                                        } else if valid && !card.stopped.load(Ordering::Acquire) {
                                            server.handle(req).await
                                        } else {
                                            let mut r = Response::new(Body::empty());
                                            *r.status_mut() = StatusCode::NOT_FOUND;
                                            r
                                        };
                                        if unlock
                                            && result.status().is_success()
                                            && let Some(Some(path)) = target
                                            && card.finish_empty(path).await.is_err()
                                        {
                                            *result.status_mut() =
                                                StatusCode::INTERNAL_SERVER_ERROR;
                                        }
                                        #[cfg(test)]
                                        eprintln!("DAV {} {}", method, result.status());
                                        #[cfg(windows)] if debug{eprintln!("Explorer {} valid {} HTTP {}",op,valid,result.status())}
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
        Ok(Self {
            url,
            stopped,
            worker: Some(worker),
        })
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    fn request(
        bridge: &Bridge,
        method: &str,
        path: &str,
        host: &str,
        extra: &str,
    ) -> Result<String> {
        let (address, prefix) = bridge
            .url
            .strip_prefix("http://")
            .unwrap()
            .split_once('/')
            .unwrap();
        let mut stream = std::net::TcpStream::connect(address)?;
        stream.set_read_timeout(Some(Duration::from_secs(4)))?;
        let authority = if host.is_empty() { address } else { host };
        let path = path.replace("TOKEN", prefix);
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\nDepth: 1\r\nContent-Length: 0\r\n{extra}\r\n"
        )?;
        let mut reply = String::new();
        stream.read_to_string(&mut reply)?;
        Ok(reply)
    }
    #[test]
    fn private_and_read_only() -> Result<()> {
        let root = tempfile::tempdir()?;
        for name in [
            "allowed.txt",
            "orbit-drive.key",
            "Pairing.bin",
            "sample.keys",
            ".hidden",
        ] {
            std::fs::write(root.path().join(name), b"private test")?;
        }
        let drive = Drive {
            source: library::Source::Local(root.path().into()),
            title: "microSD".into(),
            capacity: fs2::total_space(root.path())?,
            free: fs2::available_space(root.path())?,
            writable: false,
            id: 0,
        };
        let bridge = Bridge::start(drive)?;
        assert!(bridge.url.starts_with("http://127.0.0.1:"));
        let listing = request(&bridge, "PROPFIND", "/TOKEN", "", "")?;
        assert!(listing.starts_with("HTTP/1.1 207") && listing.contains("allowed.txt"));
        assert!(!listing.contains("orbit-drive.key") && !listing.contains("Pairing.bin"));
        for (path, host, extra) in [
            ("/", "", ""),
            ("/TOKENallowed.txt", "foreign.invalid", ""),
            (
                "/TOKENallowed.txt",
                "",
                "Origin: http://example.invalid\r\n",
            ),
            ("/TOKENorbit-drive.key", "", ""),
            ("/TOKENPairing.bin", "", ""),
        ] {
            let response = request(&bridge, "GET", path, host, extra)?;
            assert!(response.starts_with("HTTP/1.1 4") && !response.contains("private test"));
        }
        for method in ["DELETE", "PUT", "MKCOL"] {
            assert!(
                request(&bridge, method, "/TOKENallowed.txt", "", "")?.starts_with("HTTP/1.1 4")
            );
        }
        assert_eq!(
            std::fs::read(root.path().join("allowed.txt"))?,
            b"private test"
        );
        let addr = bridge.url.split('/').nth(2).unwrap().to_owned();
        drop(bridge);
        assert!(std::net::TcpStream::connect(addr).is_err());
        Ok(())
    }
}
