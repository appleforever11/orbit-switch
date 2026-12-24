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

pub(super) struct Bridge {
    pub(super) url: String,
    stopped: Arc<AtomicBool>,
}
impl Bridge {
    pub(super) fn start(drive: Drive) -> Result<Self> {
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
