use super::*;
use nusb::{
    Endpoint,
    descriptors::TransferType,
    transfer::{Bulk, Direction, In, Out},
};
use std::{
    io::{Read, Write},
    path::PathBuf,
};
// USB bulk transports a single fixed-size message. The helper assembles
// the same bytes from 64 page-aligned transfers without a short packet.
const SIZE: usize = 64 * 4096;
const DATA: usize = 256;
type Listing = Vec<(String, u64)>;
#[derive(Default)]
pub(crate) struct Exchange {
    pending: Option<Pending<Listing>>,
    files: Listing,
    message: String,
    visible: bool,
}
enum Job {
    List,
    Send(PathBuf),
    Save(String, u64, PathBuf),
}
struct Pipe {
    input: Endpoint<Bulk, In>,
    output: Endpoint<Bulk, Out>,
    seq: u32,
}
fn valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() < 224
        && !name.starts_with('.')
        && !name.ends_with([' ', '.'])
        && !name
            .chars()
            .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
}
fn parse(data: &[u8]) -> Result<Listing> {
    ensure!(data.len().is_multiple_of(232), "Invalid file list");
    data.as_chunks::<232>()
        .0
        .iter()
        .map(|r| {
            let n = r[8..]
                .iter()
                .position(|&v| v == 0)
                .context("Invalid name")?;
            let name = std::str::from_utf8(&r[8..8 + n])?;
            ensure!(valid(name), "Invalid file name");
            Ok((name.to_owned(), size(r, 0)))
        })
        .collect()
}
fn request(
    p: &mut [u8],
    seq: u32,
    op: u32,
    name: &str,
    total: u64,
    offset: u64,
    data: &[u8],
) -> Result<()> {
    ensure!(
        matches!(op, 1 | 4) || valid(name),
        "Choose a short file name without special characters"
    );
    ensure!(
        p.len() == SIZE && name.len() < 224 && data.len() <= SIZE - DATA,
        "Invalid exchange request size"
    );
    p[..4].copy_from_slice(b"ORBF");
    p[4..8].copy_from_slice(&op.to_le_bytes());
    p[8..12].copy_from_slice(&seq.to_le_bytes());
    p[12..16].copy_from_slice(&(data.len() as u32).to_le_bytes());
    p[16..24].copy_from_slice(&offset.to_le_bytes());
    p[24..32].copy_from_slice(&total.to_le_bytes());
    p[32..32 + name.len()].copy_from_slice(name.as_bytes());
    p[DATA..DATA + data.len()].copy_from_slice(data);
    Ok(())
}

fn reply(p: &[u8], seq: u32) -> Result<Vec<u8>> {
    ensure!(
        p.len() == SIZE && &p[..4] == b"ORBF" && word(p, 8) == seq as usize,
        "Unexpected USB reply"
    );
    ensure!(
        word(p, 4) != 2,
        "Press X in Orbit on the console to enable /Orbit exchange"
    );
    ensure!(
        word(p, 4) == 0,
        "Exchange failed. Check free space, folder access and duplicate names."
    );
    let n = word(p, 12);
    ensure!(n <= SIZE - DATA, "Invalid reply size");
    Ok(p[DATA..DATA + n].to_vec())
}
impl Pipe {
    fn open(session: &link::Session) -> Result<Self> {
        let i = session.claim(link::EXCHANGE)?;
        let addr = |dir| {
            i.descriptor()?
                .endpoints()
                .find(|e| e.direction() == dir && e.transfer_type() == TransferType::Bulk)
                .map(|e| e.address())
        };
        Ok(Self {
            input: i.endpoint(addr(Direction::In).context("Missing input")?)?,
            output: i.endpoint(addr(Direction::Out).context("Missing output")?)?,
            seq: getrandom::u32().map_err(|_| anyhow::anyhow!("Sequence unavailable"))?,
        })
    }
    fn call(
        &mut self,
        op: u32,
        name: &str,
        total: u64,
        offset: u64,
        data: &[u8],
    ) -> Result<Vec<u8>> {
        self.seq = self.seq.wrapping_add(1);
        let mut b = self.output.allocate(SIZE);
        request(
            b.extend_fill(SIZE, 0),
            self.seq,
            op,
            name,
            total,
            offset,
            data,
        )?;
        self.output.submit(b);
        let timeout = Duration::from_secs(10);
        let sent = self
            .output
            .wait_next_complete(timeout)
            .context("USB send timed out. Reconnect and read a fresh snapshot.")?;
        sent.status
            .context("USB interrupted. Reconnect the console and read a fresh snapshot.")?;
        ensure!(sent.actual_len == SIZE, "Incomplete USB write");
        self.input.submit(self.input.allocate(SIZE));
        let r = self
            .input
            .wait_next_complete(timeout)
            .context("USB reply timed out. Reconnect and check /Orbit before retrying.")?;
        r.status
            .context("USB interrupted. Check /Orbit before retrying a sent file.")?;
        let p = &r.buffer[..r.actual_len];
        reply(p, self.seq)
    }
    fn run(mut self, job: Job, stop: &AtomicBool) -> Result<Listing> {
        let completed = match job {
            Job::List => "Could not refresh file list",
            Job::Send(path) => {
                let name = path
                    .file_name()
                    .and_then(|v| v.to_str())
                    .context("Invalid name")?;
                ensure!(path.symlink_metadata()?.is_file(), "Select a regular file");
                let mut f = std::fs::File::open(&path)?;
                let total = f.metadata()?.len();
                ensure!(
                    total <= u32::MAX as u64,
                    "Exchange files must be smaller than 4 GiB"
                );
                let mut buf = vec![0; SIZE - DATA];
                let mut pos = 0;
                loop {
                    ensure!(!stop.load(Ordering::Acquire), "Exchange stopped");
                    let n = buf.len().min((total - pos) as usize);
                    f.read_exact(&mut buf[..n])?;
                    self.call(3, name, total, pos, &buf[..n])?;
                    pos += n as u64;
                    if pos == total {
                        break;
                    }
                }
                "Sent. Refresh the file list to see the new file"
            }
            Job::Save(name, total, path) => {
                ensure!(!path.try_exists()?, "Choose an unused file name");
                let mut f =
                    tempfile::NamedTempFile::new_in(path.parent().context("Missing destination")?)?;
                let mut pos = 0;
                loop {
                    ensure!(!stop.load(Ordering::Acquire), "Exchange stopped");
                    let bytes = self.call(2, &name, total, pos, &[])?;
                    ensure!(
                        bytes.len() as u64 == (total - pos).min((SIZE - DATA) as u64),
                        "Incomplete file"
                    );
                    f.write_all(&bytes)?;
                    pos += bytes.len() as u64;
                    if pos == total {
                        break;
                    }
                }
                f.as_file().sync_all()?;
                f.persist_noclobber(path)?;
                "File saved. Refresh the file list to continue"
            }
        };
        ensure!(!stop.load(Ordering::Acquire), "Exchange stopped");
        self.call(1, "", 0, 0, &[])
            .and_then(|data| parse(&data))
            .context(completed)
    }
}
impl Exchange {
    pub(crate) fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub(crate) fn toggle(&mut self) {
        self.visible = !self.visible;
    }
    pub(super) fn show(&mut self, ui: &mut Ui, snapshot_device: nusb::DeviceId) {
        self.render(ui, snapshot_device, false)
    }
    fn render(&mut self, ui: &mut Ui, snapshot_device: nusb::DeviceId, combo: bool) {
        if let Some(job) = &mut self.pending {
            match job.poll(ui.ctx()) {
                Some(Ok(list)) => {
                    self.files = list;
                    self.message = format!("{} files in /Orbit", self.files.len());
                }
                Some(Err(e)) => {
                    self.files.clear();
                    self.message = format!("{e:#}");
                }
                None => {
                    ui.spinner();
                    ui.label("USB exchange in progress. Leave Orbit open.");
                    return;
                }
            }
            self.pending = None;
        }
        let mut job = None;
        if !self.visible {
            return;
        }
        if ui.button("Hide file exchange").clicked() {
            self.visible = false;
        }
        note(
            ui,
            if combo {
                "Transfer files in /Orbit while video and controls stay connected. Only new files are accepted."
            } else {
                "Press X on the console to enable /Orbit. Only new files are accepted. Folder totals reflect launch time."
            },
        );
        ui.horizontal_wrapped(|ui| {
            if ui.button("Refresh files").clicked() {
                job = Some(Job::List);
            }
            if ui.button("Send new file to /Orbit…").clicked()
                && let Some(p) = FileDialog::new().pick_file()
            {
                job = Some(Job::Send(p));
            }
            ui.label(&self.message);
        });
        ScrollArea::vertical()
            .id_salt("exchange")
            .max_height(160.)
            .show(ui, |ui| {
                for (name, n) in &self.files {
                    ui.horizontal(|ui| {
                        if ui.button("Save as…").clicked()
                            && let Some(p) = FileDialog::new().set_file_name(name).save_file()
                        {
                            job = Some(Job::Save(name.clone(), *n, p));
                        }
                        ui.label(format!("{}  ·  {}", name, units(*n)));
                    });
                }
            });
        if let Some(j) = job {
            self.pending = Some(Pending::start(move |stop| {
                if combo {
                    return Pipe::open(&link::Session::combo(snapshot_device)?)?.run(j, stop);
                }
                let session = link::Session::open()?;
                ensure!(
                    session.id() == snapshot_device,
                    "Console changed. Read a fresh snapshot before exchanging files."
                );
                Pipe::open(&session)?.run(j, stop)
            }));
            ui.ctx().request_repaint();
        }
    }
}
#[test]
fn exchange_paths_and_records() {
    for name in ["", "../game", "a/b", "a\\b", ".incoming", "bad:dir", "bad."] {
        assert!(!valid(name));
    }
    let mut r = [0; 232];
    r[..8].copy_from_slice(&5000000000u64.to_le_bytes());
    r[8..13].copy_from_slice(b"a.txt");
    assert_eq!(parse(&r).unwrap(), vec![("a.txt".to_string(), 5000000000)]);
    assert!(parse(&r[1..]).is_err());
    r[8] = b'/';
    assert!(parse(&r).is_err());
}

pub(super) fn covers(
    lib: &mut titles::Library,
    session: &link::Session,
    cancel: &AtomicBool,
) -> Result<()> {
    let mut pipe = Pipe::open(session)?;
    let ids = lib
        .items
        .iter()
        .filter(|i| i.kind != 0xf0 && i.app != 0)
        .map(|i| i.app)
        .collect::<std::collections::BTreeSet<_>>();
    for id in ids.into_iter().take(512) {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        let bytes = pipe.call(4, "", id, 0, &[])?;
        if bytes.is_empty() {
            continue;
        }
        let mut reader =
            image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Jpeg);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(1024);
        limits.max_image_height = Some(1024);
        limits.max_alloc = Some(8_000_000);
        reader.limits(limits);
        if let Ok(art) = reader.decode() {
            let pixels = art.thumbnail(144, 144).into_rgba8();
            lib.art.insert(
                id,
                ColorImage::from_rgba_unmultiplied(
                    [pixels.width() as usize, pixels.height() as usize],
                    pixels.as_raw(),
                ),
            );
        }
    }
    Ok(())
}

#[test]
fn exchange_wire_pages_and_replies() -> Result<()> {
    let bytes = vec![0x5a; SIZE - DATA];
    let mut frame = vec![0; SIZE];
    request(&mut frame, 7, 3, "a.txt", bytes.len() as u64, 0, &bytes)?;
    assert_eq!(&frame[..4], b"ORBF");
    assert_eq!(word(&frame, 4), 3);
    assert_eq!(word(&frame, 12), bytes.len());
    assert_eq!(&frame[32..38], b"a.txt\0");
    assert_eq!(size(&frame, 24), bytes.len() as u64);
    let (blocks, remainder) = frame.as_chunks::<4096>();
    assert!(remainder.is_empty());
    let mut pages = blocks.iter();
    assert_eq!(pages.len(), 64);
    assert_eq!(&pages.next().unwrap()[DATA..], &bytes[..4096 - DATA]);
    for page in pages {
        assert!(page.iter().all(|b| *b == 0x5a));
    }
    frame[4] = 0;
    assert_eq!(reply(&frame, 7)?, bytes);
    assert!(reply(&frame, 6).is_err());
    assert!(reply(&frame[..4096], 7).is_err());
    frame[4] = 2;
    assert!(
        reply(&frame, 7)
            .unwrap_err()
            .to_string()
            .contains("Press X")
    );
    frame[4] = 0;
    frame[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(reply(&frame, 7).is_err());
    assert!(request(&mut frame, 8, 3, "file", SIZE as u64, 0, &vec![0; SIZE]).is_err());
    Ok(())
}
