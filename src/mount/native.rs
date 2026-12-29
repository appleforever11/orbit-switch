//! Private per-mount FSKit transport. The extension has no direct USB access.
//! Each frame is a JSON request line and optional bytes, answered with an
//! i32 big-endian payload length (negative errno for failures) and raw bytes.
use super::*;
use crate::library::{Cancel, Output};
use anyhow::bail;
use std::{
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    net::{TcpListener, TcpStream},
    sync::atomic::Ordering,
    thread,
    time::Duration,
};

pub(super) struct Bridge {
    pub(super) url: String,
    cancel: Cancel,
    address: std::net::SocketAddr,
}
#[derive(serde::Deserialize)]
struct Request {
    key: String,
    op: String,
    path: Vec<String>,
    offset: u64,
    count: usize,
    bytes: usize,
}
// The kernel can deliver dirty pages out of order. A sparse file's
// length alone cannot show that every byte arrived.
#[derive(Default)]
struct Coverage(Vec<(u64, u64)>);
impl Coverage {
    fn record(&mut self, mut start: u64, mut end: u64) {
        self.0.retain(|&(a, b)| {
            if b < start || a > end {
                return true;
            }
            start = start.min(a);
            end = end.max(b);
            false
        });
        self.0.push((start, end));
    }
    fn complete(&self, len: u64) -> bool {
        len > 0 && self.0 == [(0, len)]
    }
}
#[test]
fn reordered_pages_require_full_coverage() {
    let mut c = Coverage::default();
    c.record(8, 12);
    c.record(0, 4);
    c.record(0, 3);
    assert!(!c.complete(12));
    c.record(4, 8);
    assert!(c.complete(12));
    assert!(!c.complete(13));
}
struct Server {
    drive: Drive,
    cancel: Cancel,
    key: String,
    pending: std::collections::HashMap<Vec<String>, (tempfile::TempDir, Coverage)>,
    cached: Option<(Vec<String>, tempfile::TempDir)>,
}
impl Server {
    fn run(&self, task: Task) -> Result<Output> {
        library::perform(
            self.drive.source.clone(),
            Some(self.drive.clone()),
            task,
            &Progress {
                cancel: &self.cancel,
                update: &|_| {},
            },
        )
    }
    fn request(&mut self, socket: &TcpStream) -> Result<Vec<u8>> {
        let mut input = BufReader::new(socket);
        let mut line = Vec::new();
        input.by_ref().take(65536).read_until(b'\n', &mut line)?;
        ensure!(line.last() == Some(&b'\n'), "Invalid frame");
        let req: Request = serde_json::from_slice(&line)?;
        ensure!(
            req.key == self.key
                && req.path.len() <= 80
                && req.path.iter().all(|n| library::allowed_name(n))
                && req.count <= 4194304
                && req.bytes <= 4194304,
            "Invalid request"
        );
        match req.op.as_str() {
            "info" => Ok(serde_json::to_vec(&[self.drive.capacity, self.drive.free])?),
            "list" => {
                let Output::Folder(list) = self.run(Task::List(req.path))? else {
                    bail!("No directory")
                };
                let entries = list
                    .entries
                    .iter()
                    .filter(|e| library::allowed_name(&e.name))
                    .map(|e| serde_json::json!({"name":e.name,"size":e.size,"folder":e.folder}))
                    .collect::<Vec<_>>();
                Ok(serde_json::to_vec(&entries)?)
            }
            "mkdir" | "write" | "commit" | "discard" => {
                ensure!(self.drive.writable, "Read-only storage");
                let (name, parent) = req.path.split_last().context("Missing name")?;
                match req.op.as_str() {
                    "mkdir" => {
                        self.run(Task::CreateDir(parent.to_owned(), name.clone()))?;
                    }
                    "write" => {
                        if !self.pending.contains_key(&req.path) {
                            self.pending.insert(
                                req.path.clone(),
                                (tempfile::tempdir()?, Coverage::default()),
                            );
                        }
                        let (dir, coverage) = self.pending.get_mut(&req.path).unwrap();
                        let path = dir.path().join(name);
                        let end = req
                            .offset
                            .checked_add(req.bytes as u64)
                            .context("Invalid offset")?;
                        let mut file = std::fs::OpenOptions::new()
                            .write(true)
                            .create(true)
                            .truncate(false)
                            .open(path)?;

                        file.seek(SeekFrom::Start(req.offset))?;
                        let mut data = vec![0; req.bytes];
                        input.read_exact(&mut data)?;
                        file.write_all(&data)?;
                        coverage.record(req.offset, end);
                    }
                    "commit" => {
                        let (dir, coverage) =
                            self.pending.get(&req.path).context("No staged file")?;
                        let path = dir.path().join(name);
                        ensure!(
                            coverage.complete(req.offset) && path.metadata()?.len() == req.offset,
                            "Incomplete upload"
                        );
                        self.run(Task::Upload(parent.to_vec(), vec![path]))?;
                        self.pending.remove(&req.path);
                        self.cached = None;
                    }
                    _ => {
                        self.pending.remove(&req.path);
                    }
                }
                Ok(Vec::new())
            }
            "read" => {
                let (name, parent) = req.path.split_last().context("Missing file")?;
                if let Some((dir, _)) = self.pending.get(&req.path) {
                    let mut file = std::fs::File::open(dir.path().join(name))?;
                    file.seek(SeekFrom::Start(req.offset))?;
                    let mut data = Vec::new();
                    file.take(req.count as u64).read_to_end(&mut data)?;
                    return Ok(data);
                }
                if self
                    .cached
                    .as_ref()
                    .is_none_or(|(path, _)| path != &req.path)
                {
                    self.cached = None;
                    let Output::Folder(list) = self.run(Task::List(parent.to_vec()))? else {
                        bail!("No directory")
                    };
                    let entry = list
                        .entries
                        .into_iter()
                        .find(|e| !e.folder && e.name == *name)
                        .context("File missing")?;
                    let temp = tempfile::tempdir()?;
                    ensure!(
                        fs2::available_space(temp.path())? >= entry.size,
                        "Insufficient temporary space"
                    );
                    self.run(Task::Export(parent.to_vec(), entry, temp.path().to_owned()))?;
                    self.cached = Some((req.path.clone(), temp));
                }
                let mut file =
                    std::fs::File::open(self.cached.as_ref().unwrap().1.path().join(name))?;
                file.seek(SeekFrom::Start(req.offset))?;
                let mut data = Vec::with_capacity(req.count);
                file.take(req.count as u64).read_to_end(&mut data)?;
                Ok(data)
            }
            _ => bail!("Unsupported operation"),
        }
    }
    fn serve(mut self, listener: TcpListener) {
        for stream in listener.incoming() {
            if self.cancel.load(Ordering::Acquire) {
                break;
            }
            let Ok(mut socket) = stream else { break };
            let timeout = Some(Duration::from_secs(5));
            if socket.set_read_timeout(timeout).is_err()
                || socket.set_write_timeout(timeout).is_err()
            {
                continue;
            }
            match self.request(&socket) {
                Ok(data) if data.len() <= 16777216 => {
                    if socket.write_all(&(data.len() as i32).to_be_bytes()).is_ok() {
                        let _ = socket.write_all(&data);
                    }
                }
                _ => {
                    let _ = socket.write_all(&(-5i32).to_be_bytes());
                }
            }
        }
    }
}
impl Bridge {
    pub(super) fn start(drive: Drive) -> Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let address = listener.local_addr()?;
        let mut nonce = [0u8; 24];
        getrandom::fill(&mut nonce).map_err(|_| anyhow::anyhow!("Could not create mount key"))?;
        let key = nonce.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let model = drive.source.generation().map_or(0, |g| g.index() + 1);
        let url = format!("orbitfs://{address}/{model}/{key}");
        let cancel = Cancel::default();
        let server = Server {
            drive,
            cancel: cancel.clone(),
            key,
            cached: None,
            pending: Default::default(),
        };
        thread::Builder::new()
            .name("OrbitFS".into())
            .spawn(move || server.serve(listener))?;
        Ok(Self {
            url,
            cancel,
            address,
        })
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_millis(100));
    }
}
