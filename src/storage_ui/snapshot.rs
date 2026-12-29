// A console snapshot is display-only. It never becomes a Drive or a transfer path.
use super::*;
use anyhow::{Context, Result, ensure};
use library::storage::Node;
use std::sync::atomic::Ordering;
use std::thread::JoinHandle;

// Workers own their USB endpoints and temporary files. Native Quit can skip
// ordinary window-close handling, so finish the in-flight call and join.
struct Pending<T> {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<Result<T>>>,
}
impl<T: Send + 'static> Pending<T> {
    fn start(job: impl FnOnce(&AtomicBool) -> Result<T> + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let worker = std::thread::spawn(move || job(&cancel));
        Self {
            stop,
            worker: Some(worker),
        }
    }
    fn poll(&mut self, ctx: &egui::Context) -> Option<Result<T>> {
        if !self.worker.as_ref()?.is_finished() {
            ctx.request_repaint_after(Duration::from_millis(80));
            return None;
        }
        Some(
            self.worker
                .take()?
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("USB worker stopped"))),
        )
    }
}
impl<T> Drop for Pending<T> {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            self.stop.store(true, Ordering::Release);
            let _ = worker.join();
        }
    }
}

use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct Viewer {
    titles: titles::Browser,
    exchange: exchange::Exchange,
    pending: Option<Pending<Snapshot>>,
    current: Option<Snapshot>,
    message: String,
    map: map::Map,
    show_allocation: bool,
}
pub(crate) mod exchange;
mod titles;
struct Snapshot {
    exchange_device: Option<nusb::DeviceId>,
    library: Option<titles::Library>,
    source: &'static str,
    large_files: usize,
    high_bytes: u64,
    logical: Report,
    estimate: Option<(usize, Report)>,
}
fn word(b: &[u8], i: usize) -> usize {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize
}
fn size(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}
fn receive(cancel: &AtomicBool) -> Result<Snapshot> {
    let session = link::Session::open()?;
    let mut endpoint = session.input(link::STORAGE)?;
    let start = Instant::now();
    let mut data = Vec::new();
    while start.elapsed() < Duration::from_secs(30) {
        ensure!(!cancel.load(Ordering::Acquire), "Storage read cancelled");
        endpoint.submit(endpoint.allocate(4096));
        let packet = endpoint
            .wait_next_complete(Duration::from_secs(3))
            .context("No USB response")?;
        packet
            .status
            .map_err(|_| anyhow::anyhow!("USB transfer stopped"))?;
        ensure!(packet.actual_len == 4096, "Short USB page");
        let page = &packet.buffer[..4096];
        ensure!(&page[..4] == b"ORBS", "Unknown storage response");
        let index = word(page, 4);
        let count = word(page, 8);
        ensure!(
            (1..=20480).contains(&count) && index < count,
            "Invalid folder count"
        );
        if index == 0 {
            data.clear();
            data.extend_from_slice(&page[..128]);
        }
        if data.is_empty() {
            continue;
        }
        ensure!(
            data.len() == (index + 1) * 128 && data[8..112] == page[8..112],
            "Storage snapshot changed. Try again."
        );
        data.extend_from_slice(&page[128..128 + 128 * (count - index).min(31)]);
        if data.len() == (count + 1) * 128 {
            let mut s = decode(&data)?;
            drop(endpoint);
            if &data[112..116] == b"ORBF" {
                s.exchange_device = Some(session.id());
                if let Some(lib) = &mut s.library
                    && let Err(e) = exchange::covers(lib, &session, cancel)
                {
                    eprintln!("Artwork unavailable. {e}");
                }
            }
            return Ok(s);
        }
    }
    anyhow::bail!("Storage transfer timed out")
}
fn decode(data: &[u8]) -> Result<Snapshot> {
    ensure!(
        data.len() >= 256 && data.len() == (word(data, 8) + 1) * 128,
        "Incomplete snapshot"
    );
    let has_titles = &data[88..92] == b"OG01";
    let folders = if has_titles {
        word(data, 92)
    } else {
        word(data, 8)
    };
    ensure!(
        (1..=16384).contains(&folders) && folders <= word(data, 8),
        "Invalid folder table"
    );
    let (data, extra) = data.split_at((folders + 1) * 128);
    let library = if has_titles {
        Some(titles::Library::decode(data, extra)?)
    } else {
        None
    };
    let capacity = size(data, 24);
    let free = size(data, 32);
    ensure!(free <= capacity && capacity > 0, "Invalid volume size");
    let used = capacity - free;
    let mut totals = [0u64; 6];
    let mut count = 0usize;
    for (id, row) in data[128..].as_chunks::<128>().0.iter().enumerate() {
        ensure!(word(row, 0) < id.max(1), "Invalid parent");
        count += word(row, 4);
        for (n, t) in totals.iter_mut().enumerate() {
            let bytes = size(row, 8 + n * 8);
            ensure!(bytes >= size(row, 8), "Invalid allocation");
            *t = t.checked_add(bytes).context("Invalid total")?;
        }
    }
    ensure!(count == word(data, 20), "Incomplete file count");
    let report = |n: usize| {
        let mut r = Report::default();
        r.capacity = capacity;
        r.free = free;
        r.skipped = word(data, 12);
        r.folders = word(data, 16);
        r.files = count;
        for (id, row) in data[128..].as_chunks::<128>().0.iter().enumerate() {
            let parent = word(row, 0);
            let raw = row[56..].split(|b| *b == 0).next().unwrap_or_default();
            let name = String::from_utf8_lossy(raw).replace(char::is_control, " ");
            r.nodes.push(Node {
                parent,
                name,
                folder: true,
                ..Default::default()
            });
            if id != 0 {
                r.nodes[parent].children.push(id);
            }
        }
        for (id, row) in data[128..].as_chunks::<128>().0.iter().enumerate() {
            let files = word(row, 4);
            let bytes = size(row, 8 + n * 8);
            if files > 0 {
                let k = r.nodes.len();
                r.nodes[id].children.push(k);
                r.nodes.push(Node {
                    parent: id,
                    name: format!("Files ({files})"),
                    bytes,
                    ..Default::default()
                });
            }
        }
        r.finish_map();
        r
    };
    #[cfg(test)]
    println!(
        "rounding {:?} diagnostics {:?}",
        totals,
        (64..88)
            .step_by(4)
            .map(|i| word(data, i))
            .collect::<Vec<_>>()
    );
    // Show a separate model only when rounded file sizes explain almost all used space.
    let fit = (1..6)
        .rev()
        .find(|&i| totals[i] > totals[0] && totals[i] <= used && used - totals[i] <= used / 100);
    let extended = &data[40..44] == b"OS02";
    let (source, large_files, high_bytes) = if extended {
        let model = match data[44] {
            1 => "Switch",
            2 => "Switch 2",
            _ => anyhow::bail!("Unknown console"),
        };
        let large = word(data, 48);
        let high = size(data, 56);
        ensure!(
            large <= count
                && high <= totals[0]
                && high.is_multiple_of(1u64 << 32)
                && (high >> 32) >= large as u64,
            "Invalid large-file totals"
        );
        (model, large, high)
    } else {
        ("USB", 0, 0)
    };
    Ok(Snapshot {
        exchange_device: None,
        library,
        source,
        large_files,
        high_bytes,
        logical: report(0),
        estimate: fit.map(|i| (32usize << (i - 1), report(i))),
    })
}
// Only treat registered content inside Nintendo/Contents as installed
// content. A similarly named homebrew or backup folder is unrelated.
fn installed_groups(report: &Report) -> Vec<(usize, &'static str)> {
    let nodes = &report.nodes;
    let mut found = Vec::new();
    for (id, node) in nodes.iter().enumerate() {
        if !node.folder || !node.name.eq_ignore_ascii_case("registered") {
            continue;
        }
        let contents = &nodes[node.parent];
        let nintendo = &nodes[contents.parent];
        if !contents.name.eq_ignore_ascii_case("Contents")
            || !nintendo.name.eq_ignore_ascii_case("Nintendo")
        {
            continue;
        }
        if nintendo.parent == 0 {
            found.push((id, "Nintendo"));
        } else {
            let profile = &nodes[nintendo.parent];
            let root = &nodes[profile.parent];
            if root.parent == 0 && root.name.eq_ignore_ascii_case("emuMMC") {
                found.push((id, "emuMMC"));
            }
        }
    }
    found.sort_by_key(|&(i, _)| std::cmp::Reverse(nodes[i].bytes));
    found
}
impl Viewer {
    pub(crate) fn tools(&mut self, ui: &mut Ui) {
        if self.pending.is_some() || self.exchange.busy() {
            ui.spinner();
            return;
        }
        if image_button(ui, "refresh-cw", "Read snapshot again") {
            self.read(ui.ctx());
        }
        ui.menu_button("Tools", |ui| {
            if ui.button("Close snapshot").clicked() {
                *self = Self::default();
                ui.close();
            }
            if self
                .current
                .as_ref()
                .is_some_and(|s| s.exchange_device.is_some())
                && ui.button("USB file exchange").clicked()
            {
                self.exchange.toggle();
                ui.close();
            }
        });
    }

    fn read(&mut self, ctx: &egui::Context) {
        self.pending = Some(Pending::start(receive));
        ctx.request_repaint();
    }
    pub(crate) fn shutdown(&mut self) {
        *self = Self::default();
    }
    pub(crate) fn exchange_busy(&self) -> bool {
        self.exchange.busy()
    }
    pub(crate) fn active(&self) -> bool {
        self.pending.is_some() || self.current.is_some()
    }
    pub(crate) fn open(&mut self, ctx: &egui::Context) {
        if self.pending.is_none() && !self.exchange.busy() && link::storage_ready() {
            self.read(ctx);
        }
    }
    pub(crate) fn show(&mut self, ui: &mut Ui) -> bool {
        if let Some(job) = &mut self.pending {
            match job.poll(ui.ctx()) {
                Some(Ok(s)) => {
                    self.exchange = Default::default();
                    self.titles = titles::Browser::open(s.library.as_ref());
                    self.current = Some(s);
                    self.map = Default::default();
                    self.show_allocation = false;
                    self.message.clear();
                }
                Some(Err(e)) => self.message = e.to_string(),
                None => {
                    ui.spinner();
                    ui.label("Reading storage and artwork from the console…");
                    return true;
                }
            }
            self.pending = None;
        }
        if self.current.is_none() || !self.message.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if self.current.is_none() && ui.button("Read Orbit snapshot").clicked() {
                    self.read(ui.ctx());
                }
                if self.current.is_none() {
                    note(
                        ui,
                        "Launch Orbit from the Homebrew Menu and wait for USB connected.",
                    );
                }
            });
            if !self.message.is_empty() {
                ui.colored_label(CORAL, &self.message);
            }
        }
        if let Some(id) = self.current.as_ref().and_then(|s| s.exchange_device) {
            self.exchange.show(ui, id);
        }
        let Some(s) = &self.current else { return false };
        if let Some(lib) = &s.library
            && self.titles.show(ui, lib)
        {
            return true;
        }
        let mut report = &s.logical;
        ui.horizontal_wrapped(|ui|{
            note(ui,format!("{} snapshot · {} files · {} folders · {} skipped",s.source,report.files,report.folders,report.skipped));
            if s.large_files>0 {ui.label(format!("{} large files",s.large_files)).on_hover_text(format!("These files exceed 4 GiB. USB services that report only the low 32 bits of file sizes can miss {}.",library::units(s.high_bytes)));}
            if let Some((k,estimated))=&s.estimate{
                if ui.checkbox(&mut self.show_allocation,format!("Estimate disk usage ({k} KiB blocks)")).on_hover_text("Rounds each file to a possible block size inferred from used space. The actual allocation size is unknown.").changed(){self.map=Default::default();}
                if self.show_allocation {report=estimated;}
            }
        });
        let groups = installed_groups(report);
        if !groups.is_empty() {
            ui.horizontal_wrapped(|ui| {
                let bytes = groups.iter().map(|&(i, _)| report.nodes[i].bytes).sum();
                ui.strong(format!("Installed content · {}", units(bytes)));
                for (i, label) in groups {
                    if ui
                        .link(format!("{label} · {}", units(report.nodes[i].bytes)))
                        .on_hover_text("Show the registered content folder in the map")
                        .clicked()
                    {
                        self.map.focus_folder(i);
                    }
                }
            });
        }
        self.map.show(ui, report, "microSD snapshot", true);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Vec<u8> {
        let mut d = vec![0; 384];
        d[8] = 2;
        d[20] = 1;
        d[24..32].copy_from_slice(&131072u64.to_le_bytes());
        d[260] = 1;
        d[264] = 12;
        for i in 0..5 {
            let a = 272 + i * 8;
            d[a..a + 8].copy_from_slice(&(32768u64 << i).to_le_bytes());
        }
        d[312..316].copy_from_slice(b"Data");
        d
    }
    #[test]
    fn shutdown_signals_and_joins_usb_workers() {
        let finished = Arc::new(AtomicBool::new(false));
        let flag = finished.clone();
        let pending = Pending::start(move |stop| {
            while !stop.load(Ordering::Acquire) {
                std::thread::yield_now();
            }
            flag.store(true, Ordering::Release);
            Ok(())
        });
        drop(pending);
        assert!(finished.load(Ordering::Acquire));
    }
    #[test]
    fn logical_sizes_and_possible_overhead_stay_separate() {
        let s = decode(&fixture()).unwrap();
        assert_eq!(s.logical.nodes[0].bytes, 12);
        assert_eq!(s.logical.nodes[1].name, "Data");
        let (k, r) = s.estimate.unwrap();
        assert_eq!(k, 128);
        assert_eq!(r.nodes[0].bytes, 131072);
    }
    #[test]
    fn installed_totals_exclude_unrelated_folders() {
        let mut r = Report::default();
        for (parent, name) in [
            (0, ""),
            (0, "Nintendo"),
            (1, "Contents"),
            (2, "registered"),
            (0, "emuMMC"),
            (4, "SD00"),
            (5, "Nintendo"),
            (6, "Contents"),
            (7, "registered"),
            (0, "backup"),
            (9, "Nintendo"),
            (10, "Contents"),
            (11, "registered"),
        ] {
            r.nodes.push(Node {
                parent,
                name: name.into(),
                folder: true,
                ..Default::default()
            });
        }
        r.nodes[8].bytes = 10_000_000_000;
        assert_eq!(installed_groups(&r), vec![(8, "emuMMC"), (3, "Nintendo")]);
    }
    #[test]
    fn helper_preserves_large_file_totals() {
        let mut d = fixture();
        d[40..44].copy_from_slice(b"OS02");
        d[44] = 1;
        d[48] = 1;
        d[56..64].copy_from_slice(&(8u64 << 30).to_le_bytes());
        let bytes = (8u64 << 30) + 12;
        d[24..32].copy_from_slice(&(bytes + 65536).to_le_bytes());
        for i in 0..6 {
            d[264 + i * 8..272 + i * 8].copy_from_slice(&bytes.to_le_bytes());
        }
        let s = decode(&d).unwrap();
        assert_eq!(s.source, "Switch");
        assert_eq!(s.logical.nodes[0].bytes, bytes);
        assert_eq!(s.large_files, 1);
        d[56] = 1;
        assert!(decode(&d).is_err());
    }
    #[test]
    fn reject_broken_snapshot() {
        let mut d = fixture();
        assert!(decode(&d[..383]).is_err());
        d[128] = 99;
        assert!(decode(&d).is_err());
        d[128] = 0;
        d[256] = 1;
        assert!(decode(&d).is_err());
        d[256] = 0;
        d[20] = 2;
        assert!(decode(&d).is_err());
    }
}

#[cfg(test)]
#[test]
#[ignore = "Read-only USB folder totals from Orbit on one connected Switch"]
fn connected_snapshot() -> Result<()> {
    let snapshot = receive(&AtomicBool::new(false))?;
    if let Some(lib) = &snapshot.library {
        println!("Covers {}", lib.art.len());
        println!("Metadata {:?} {} items", lib.status, lib.items.len());
        if let Ok(out) = std::env::var("ORBIT_TITLE_REPORT") {
            std::fs::write(out, serde_json::to_vec_pretty(lib)?)?;
        }
    }
    let r = &snapshot.logical;
    for (id, node) in r.nodes.iter().enumerate() {
        if node.parent == 0
            || node.name.eq_ignore_ascii_case("SD00")
            || node.name.eq_ignore_ascii_case("registered")
            || node.name.eq_ignore_ascii_case("Album")
            || node.name == "Contents"
        {
            println!(
                "id {id} {} {} counts {} {}",
                node.name,
                node.bytes,
                node.children.len(),
                node.children
                    .iter()
                    .filter(|&&i| r.nodes[i].bytes == 0)
                    .count()
            );
        }
    }
    println!(
        "{} large files {} upper bytes {}",
        snapshot.source, snapshot.large_files, snapshot.high_bytes
    );
    for node in &r.nodes {
        if matches!(
            node.name.to_ascii_lowercase().as_str(),
            "emummc"
                | "sd00"
                | "nintendo"
                | "contents"
                | "registered"
                | "album"
                | "save"
                | "backup"
                | "switch"
        ) {
            println!("{} {} parent {}", node.name, node.bytes, node.parent);
        }
    }
    println!(
        "capacity {} free {} used {} folders {} files {} skipped {}",
        r.capacity,
        r.free,
        r.capacity - r.free,
        r.folders,
        r.files,
        r.skipped
    );
    for report in std::iter::once(r).chain(snapshot.estimate.as_ref().map(|(_, e)| e)) {
        let nodes = &report.nodes;
        println!(
            "total {} outside {}",
            nodes[0].bytes,
            (r.capacity - r.free).saturating_sub(nodes[0].bytes)
        );
        ensure!(
            nodes[0].bytes
                == nodes[0]
                    .children
                    .iter()
                    .map(|&id| nodes[id].bytes)
                    .sum::<u64>(),
            "Map total mismatch"
        );
    }
    if let Some((_, estimate)) = &snapshot.estimate {
        ensure!(
            estimate.nodes[0].bytes >= r.nodes[0].bytes
                && estimate.nodes[0].bytes <= r.capacity - r.free,
            "Allocation estimate outside bounds"
        );
    }
    Ok(())
}
