use anyhow::{Context, Result, bail, ensure};
use nusb::{
    Endpoint, MaybeFuture,
    transfer::{Bulk, In, Out},
};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
const SIZE: usize = 262144;
const DATA: usize = 2048;
const CHUNK: usize = SIZE - DATA;
#[cfg(windows)]
pub fn key() -> Result<[u8; 32]> { crate::pairing_key() }
#[cfg(unix)]
pub fn key() -> Result<[u8; 32]> {
    let p = PathBuf::from(std::env::var_os("HOME").context("Missing home")?)
        .join(".orbit-usb/orbit-drive.key");
    let b = std::fs::read(p).context("Missing this computer’s Orbit pairing key")?;
    b.try_into()
        .map_err(|_| anyhow::anyhow!("Invalid pairing key"))
}
fn num(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}
fn word(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
pub(super) fn valid(s: &str) -> bool {
    s == "/"
        || (s.starts_with('/')
            && s.len() < 769
            && s[1..].split('/').all(|n| {
                !n.is_empty()
                    && !n.ends_with([' ', '.'])
                    && !n
                        .chars()
                        .any(|c| c.is_control() || "\\:*?\"<>|".contains(c))
            }))
}
pub fn join(parent: &str, name: &str) -> Result<String> {
    let path = format!("{}/{}", parent.trim_end_matches('/'), name);
    ensure!(
        !name.contains('/') && !name.is_empty() && valid(&path),
        "Invalid file name"
    );
    Ok(path)
}
fn tag(key: &[u8; 32], sid: &str, p: &[u8]) -> [u8; 32] {
    use aws_lc_rs::hmac;
    let key = hmac::Key::new(hmac::HMAC_SHA256, key);
    let mut ctx = hmac::Context::with_key(&key);
    ctx.update(sid.as_bytes());
    ctx.update(p);
    ctx.sign().as_ref().try_into().expect("HMAC SHA-256 output")
}
#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
}
pub fn exchange_path(path: &str) -> bool {
    path == "/Orbit"
        || path.strip_prefix("/Orbit/").is_some_and(|name| {
            !name.is_empty()
                && !name.contains('/')
                && name.len() < 224
                && !name.starts_with('.')
                && !name.to_ascii_lowercase().starts_with("orbitdrive")
                && valid(path)
        })
}
// Only the process that presented the file picker opens the selected host file.
// Downloads stay private until the full transfer succeeds. A competing destination
// created during the transfer must never be replaced.
pub(super) fn destination(out: &Path) -> Result<tempfile::NamedTempFile> {
    ensure!(!out.try_exists()?, "Destination already exists");
    Ok(tempfile::NamedTempFile::new_in(
        out.parent().context("Missing destination")?,
    )?)
}
pub(super) fn save(f: tempfile::NamedTempFile, out: &Path) -> Result<()> {
    f.as_file().sync_all()?;
    f.persist_noclobber(out)?;
    Ok(())
}
pub(super) fn source(src: &Path) -> Result<(std::fs::File, u64)> {
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt;
    #[cfg(windows)]
    use std::os::windows::fs::OpenOptionsExt;
    #[cfg(unix)]
    let flags = libc::O_NOFOLLOW | libc::O_NONBLOCK;
    #[cfg(windows)]
    let flags = 0x00200000; // FILE_FLAG_OPEN_REPARSE_POINT
    ensure!(src.symlink_metadata()?.is_file(), "Choose a regular file");
    let f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(flags)
        .open(src)?;
    let metadata = f.metadata()?;
    ensure!(metadata.is_file(), "Choose a regular file");
    Ok((f, metadata.len()))
}
enum Transport {
    Usb {
        input: Endpoint<Bulk, In>,
        output: Endpoint<Bulk, Out>,
    },
    Wireless(Box<super::wire::Wire>),
}
pub struct Drive {
    hints: Option<PathBuf>,
    pub(super) verified_service: bool,
    exchange: bool,
    transport: Transport,
    seq: u32,
    key: [u8; 32],
    extended: bool,
    #[cfg(unix)]
    pacing: Option<std::sync::Weak<super::Inner>>,
    pub progress: Option<Box<dyn Fn(u64, u64) + Send>>,
    check: Option<Box<dyn Fn() -> bool + Send>>,
    sid: Option<String>,
}
impl Drive {
    pub(super) fn wireless(ip: std::net::Ipv4Addr, session: [u8; 32], full: bool) -> Result<Self> {
        Ok(Self {
            transport: Transport::Wireless(Box::new(super::wire::Wire::connect(
                ip, session, full,
            )?)),
            exchange: false,
            seq: 0,
            key: [0; 32],
            extended: false,
            verified_service: false,
            hints: super::names::location(),
            #[cfg(unix)]
            pacing: None,
            progress: None,
            check: None,
            sid: None,
        })
    }
    pub fn authorize(&mut self, extended: bool, check: impl Fn() -> bool + Send + 'static) {
        self.extended = extended;
        self.check = Some(Box::new(check));
    }
    #[cfg(unix)]
    pub(super) fn pace(&mut self, s: &super::Shared) {
        self.verified_service = matches!(s.data.lock().unwrap().service_revision, 6 | 0x108);
        self.pacing = Some(std::sync::Arc::downgrade(s));
    }
    pub fn probe(&mut self) -> Result<()> {
        let mut pattern = [0; 32];
        getrandom::fill(&mut pattern)
            .map_err(|_| anyhow::anyhow!("Probe random source unavailable"))?;
        let (_, reply) = self.call(9, "/", "", 0, 0, &pattern)?;
        ensure!(reply == pattern, "Card test mismatch");
        Ok(())
    }
    pub(super) fn checksum(&mut self, path: &str) -> Result<[u8; 32]> {
        if self.verified_service {
            return self
                .call(11, path, "", 0, 0, &[])?
                .1
                .try_into()
                .map_err(|_| anyhow::anyhow!("Bad card checksum"));
        }
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        let size = self.file_size(path)?;
        self.download_to(path, size, &mut h)?;
        Ok(h.finalize().into())
    }
    pub(super) fn purge(&mut self, path: &str, hash: &[u8; 32]) -> Result<()> {
        ensure!(
            self.verified_service,
            "Update OrbitDrive to use verified cleanup"
        );
        self.call(10, path, "", 0, 0, hash)?;
        Ok(())
    }
    pub fn archive(&mut self, path: &str, to: &str, hash: &[u8; 32]) -> Result<()> {
        self.call(8, path, to, 0, 0, hash)?;
        Ok(())
    }
    pub fn open_for(id: Option<nusb::DeviceId>, prefer_exchange: bool) -> Result<Self> {
        let list: Vec<_> = nusb::list_devices()
            .wait()?
            .filter(|d| {
                (d.vendor_id(), d.product_id()) == (0x1209, 0xbeeb)
                    && id.is_none_or(|x| d.id() == x)
                    && matches!(d.product_string(), Some("Orbit Combo 1" | "Orbit Combo 2"))
            })
            .collect();
        let [d] = list.as_slice() else {
            bail!("Connect one Orbit Combo console")
        };
        ensure!(
            d.interfaces().any(
                |i| (i.interface_number(), i.class(), i.subclass(), i.protocol())
                    == (1, 255, 82, 70)
            ),
            "Missing file interface"
        );
        let i = d.open().wait()?.claim_interface(1).wait()?;
        let exchange = prefer_exchange && d.product_string() == Some("Orbit Combo 1");
        let mut s = Self {
            exchange,
            transport: Transport::Usb {
                input: i.endpoint(0x82)?,
                output: i.endpoint(2)?,
            },
            seq: getrandom::u32().map_err(|_| anyhow::anyhow!("No sequence"))?,
            key: if exchange { [0; 32] } else { key()? },
            extended: false,
            verified_service: false,
            hints: super::names::location(),
            #[cfg(unix)]
            pacing: None,
            check: None,
            progress: None,
            sid: None,
        };
        s.verified_service = d.device_version() == 0x0108;
        // A previous receiver can leave the bulk file pipes stalled while
        // the separate video interface is healthy. Clear both before the
        // first request on this exclusive claim. Never replay an SD write.
        #[cfg(target_os = "macos")]
        if d.product_string() == Some("Orbit Combo 2")
            && let Transport::Usb { input, output } = &mut s.transport
        {
            output
                .clear_halt()
                .wait()
                .context("USB file output is stalled")?;
            input
                .clear_halt()
                .wait()
                .context("USB file input is stalled")?;
        }
        if !exchange && d.product_string() == Some("Orbit Combo 1") {
            let sid = String::from_utf8(
                s.old(2, "OrbitDrive.session", 16, 0, &[])
                    .context("Launch Orbit SD Live in hbmenu under /Orbit")?,
            )?;
            ensure!(
                sid.len() == 16 && sid.bytes().all(|b| b.is_ascii_hexdigit()),
                "Invalid session"
            );
            s.sid = Some(sid);
        }
        Ok(s)
    }
    fn transfer(&mut self, p: &[u8]) -> Result<Vec<u8>> {
        let (input, output) = match &mut self.transport {
            Transport::Wireless(w) => return w.operation(p),
            Transport::Usb { input, output } => (input, output),
        };
        let mut b = output.allocate(SIZE);
        b.extend_from_slice(p);
        output.submit(b);
        let timeout = Duration::from_secs(10);
        let w = output
            .wait_next_complete(timeout)
            .context("USB write timed out")?;
        w.status?;
        ensure!(w.actual_len == SIZE, "Short write");
        input.submit(input.allocate(SIZE));
        // Op 8 verifies the full file on-card before the no-clobber rename.
        let timeout = if p.starts_with(b"ORB2") && matches!(word(p, 4), 8 | 10 | 11) {
            Duration::from_secs(180)
        } else {
            timeout
        };
        let r = input
            .wait_next_complete(timeout)
            .context("USB reply timed out")?;
        r.status?;
        ensure!(r.actual_len == SIZE, "Short reply");
        Ok(r.buffer[..SIZE].to_vec())
    }
    fn base(&mut self, op: u32, len: usize, total: u64, offset: u64) -> Vec<u8> {
        self.seq = self.seq.wrapping_add(1);
        let mut p = vec![0; SIZE];
        p[4..8].copy_from_slice(&op.to_le_bytes());
        p[8..12].copy_from_slice(&self.seq.to_le_bytes());
        p[12..16].copy_from_slice(&(len as u32).to_le_bytes());
        p[16..24].copy_from_slice(&offset.to_le_bytes());
        p[24..32].copy_from_slice(&total.to_le_bytes());
        p
    }
    fn old(
        &mut self,
        op: u32,
        name: &str,
        total: u64,
        offset: u64,
        data: &[u8],
    ) -> Result<Vec<u8>> {
        let mut p = self.base(op, data.len(), total, offset);
        p[..4].copy_from_slice(b"ORBF");
        p[32..32 + name.len()].copy_from_slice(name.as_bytes());
        p[256..256 + data.len()].copy_from_slice(data);
        let r = self.transfer(&p)?;
        let n = word(&r, 12) as usize;
        ensure!(
            &r[..4] == b"ORBF" && word(&r, 8) == self.seq && word(&r, 4) == 0 && n <= SIZE - 256,
            "Temporary exchange unavailable"
        );
        Ok(r[256..256 + n].to_vec())
    }
    fn relay(&mut self, sid: &str, p: &mut [u8]) -> Result<Vec<u8>> {
        let mac = tag(&self.key, sid, p);
        p[32..64].copy_from_slice(&mac);
        let name = format!("OrbitDrive-{sid}.req");
        for (i, part) in p.chunks(SIZE - 256).enumerate() {
            self.old(3, &name, SIZE as u64, (i * (SIZE - 256)) as u64, part)?;
        }
        let name = format!("OrbitDrive-{sid}.res");
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(70));
            let list = self.old(1, "", 0, 0, &[])?;
            if list
                .as_chunks::<232>()
                .0
                .iter()
                .any(|e| e[8..].starts_with(name.as_bytes()))
            {
                let Ok(mut r) = self.old(2, &name, SIZE as u64, 0, &[]) else {
                    continue;
                };
                if r.len() != SIZE - 256 || r[8..12] != p[8..12] {
                    continue;
                }
                r.extend(self.old(2, &name, SIZE as u64, (SIZE - 256) as u64, &[])?);
                let m = r[32..64].to_vec();
                r[32..64].fill(0);
                ensure!(
                    r.len() == SIZE && m == tag(&self.key, sid, &r),
                    "Invalid helper reply"
                );
                return Ok(r);
            }
        }
        bail!("Orbit SD Live timed out. Check the console before retrying.")
    }
    fn call(
        &mut self,
        op: u32,
        path: &str,
        other: &str,
        total: u64,
        offset: u64,
        data: &[u8],
    ) -> Result<(u64, Vec<u8>)> {
        ensure!(
            valid(path) && (other.is_empty() || valid(other)) && data.len() <= CHUNK,
            "Invalid SD path or size"
        );
        // Pace only bulk data on a congested wireless session. Recheck the
        // operation's lease after waiting and before constructing the request.
        #[cfg(unix)]
        if matches!(op, 2 | 3)
            && let Some(shared) = self.pacing.as_ref().and_then(|w| w.upgrade())
        {
            let ms = shared.data.lock().unwrap().network.pacing;
            if ms > 0 {
                std::thread::sleep(Duration::from_millis(ms));
            }
        }
        ensure!(
            self.check.as_ref().is_none_or(|check| check()),
            "File permission revoked"
        );
        ensure!(!self.exchange, "Unsupported exchange operation");
        let mut p = self.base(op, data.len(), total, offset);
        p[1602] = self.extended as u8;
        p[..4].copy_from_slice(b"ORB2");
        p[64..64 + path.len()].copy_from_slice(path.as_bytes());
        p[833..833 + other.len()].copy_from_slice(other.as_bytes());
        p[DATA..DATA + data.len()].copy_from_slice(data);
        let r = if let Some(sid) = self.sid.clone() {
            self.relay(&sid, &mut p)?
        } else {
            p[32..64].copy_from_slice(&self.key);
            self.transfer(&p)?
        };
        let n = word(&r, 12) as usize;
        ensure!(
            r[..4] == p[..4] && r[8..12] == p[8..12] && n <= CHUNK,
            "Unexpected reply"
        );
        ensure!(word(&r, 4) != 2, "Check pairing key and card");
        ensure!(
            word(&r, 4) == 0,
            "Card refused request. Check path, protected folders, duplicates and free space."
        );
        if self.verified_service && op == 2 {
            use sha2::{Digest, Sha256};
            ensure!(
                Sha256::digest(&r[DATA..DATA + n])[..] == r[32..64],
                "Card read checksum mismatch"
            );
        }
        match op {
            3 if offset + data.len() as u64 == total => {
                super::names::remember(self.hints.as_ref(), path, false)
            }
            5 | 6 => super::names::remember(self.hints.as_ref(), path, op == 6),
            7 | 8 => {
                super::names::moved(self.hints.as_ref(), path, other);
                if other.is_ascii() {
                    return Ok((num(&r, 24), r[DATA..DATA + n].to_vec()));
                }
                let is_dir = op == 7 && self.file_size(other).is_err();
                super::names::remember(self.hints.as_ref(), other, is_dir);
            }
            _ => {}
        }
        Ok((num(&r, 24), r[DATA..DATA + n].to_vec()))
    }
    fn legacy(
        &mut self,
        op: u32,
        path: &str,
        total: u64,
        pos: u64,
        data: &[u8],
    ) -> Result<Vec<u8>> {
        ensure!(
            self.check.as_ref().is_none_or(|f| f()),
            "File permission revoked"
        );
        ensure!(
            exchange_path(path) && (op == 1) == (path == "/Orbit") && total <= u32::MAX as u64,
            "Use a direct /Orbit file under 4 GiB"
        );
        self.old(
            op,
            path.strip_prefix("/Orbit/").unwrap_or(""),
            total,
            pos,
            data,
        )
    }
    pub fn list(&mut self, path: &str) -> Result<Vec<Entry>> {
        if self.exchange {
            let data = self.legacy(1, path, 0, 0, &[])?;
            ensure!(data.len().is_multiple_of(232), "Invalid USB listing");
            let mut entries = vec![];
            for r in data.as_chunks::<232>().0 {
                let name = std::str::from_utf8(r[8..].split(|&b| b == 0).next().unwrap())?;
                if exchange_path(&format!("/Orbit/{name}")) {
                    entries.push(Entry {
                        name: name.to_owned(),
                        dir: false,
                        size: num(r, 0),
                    });
                }
            }
            return Ok(entries);
        }
        let mut rows = vec![];
        loop {
            let (next, b) = self.call(1, path, "", 0, rows.len() as u64, &[])?;
            ensure!(b.len() % 784 == 0, "Bad directory");
            for e in b.as_chunks::<784>().0 {
                let name =
                    std::str::from_utf8(e[9..].split(|c| *c == 0).next().unwrap())?.to_string();
                rows.push(Entry {
                    name,
                    dir: e[8] == 1,
                    size: num(e, 0),
                });
            }
            if next == 0 {
                break;
            }
            ensure!(
                next == rows.len() as u64 && !b.is_empty() && next < 1000000,
                "Invalid listing offset"
            );
        }
        for (candidate, dir) in super::names::missing(self.hints.as_ref(), path, &rows) {
            let name = candidate.rsplit('/').next().unwrap();
            let key = super::names::nfc(name);
            if rows
                .iter()
                .any(|e| super::names::nfc(&e.name).eq_ignore_ascii_case(&key))
            {
                continue;
            }
            let exact = join(path, name)?;
            let alternate = join(path, &super::names::split_variant(name)).ok();
            for raw in std::iter::once(exact.clone()).chain(alternate.filter(|s| s != &exact)) {
                let result = if dir {
                    self.call(1, &raw, "", 0, 0, &[]).map(|_| 0)
                } else {
                    self.file_size(&raw)
                };
                match result {
                    Ok(size) => {
                        if dir {
                            super::names::remember(self.hints.as_ref(), &raw, true);
                        }
                        rows.push(Entry {
                            name: raw.rsplit('/').next().unwrap().into(),
                            dir,
                            size,
                        });
                        break;
                    }
                    Err(e) if e.to_string().starts_with("Card refused request") => continue,
                    Err(e) => return Err(e),
                }
            }
        }
        rows.sort_by_key(|e| (!e.dir, e.name.to_lowercase()));
        Ok(rows)
    }
    // Read-only direct lookup for paths created outside Orbit that are
    // omitted from a normal Switch directory listing.
    pub(super) fn locate(&mut self, parent: &str, name: &str) -> Result<()> {
        ensure!(
            !self.exchange && !name.is_ascii() && crate::library::allowed_name(name),
            "Enter one missing Unicode name"
        );
        let first = join(parent, name)?;
        let alternate = join(parent, &super::names::split_variant(name)).ok();
        for path in std::iter::once(first.clone()).chain(alternate.filter(|s| s != &first)) {
            for op in [5, 1] {
                match self.call(op, &path, "", 0, 0, &[]) {
                    Ok(_) => {
                        super::names::remember(self.hints.as_ref(), &path, op == 1);
                        return Ok(());
                    }
                    Err(e) if e.to_string().starts_with("Card refused request") => continue,
                    Err(e) => return Err(e),
                }
            }
        }
        bail!("File or folder not found. Check spelling and the current folder.")
    }
    pub fn mkdir(&mut self, path: &str) -> Result<()> {
        self.call(6, path, "", 0, 0, &[])?;
        Ok(())
    }
    pub fn rename(&mut self, path: &str, to: &str) -> Result<()> {
        self.call(7, path, to, 0, 0, &[])?;
        Ok(())
    }
    pub fn get(&mut self, path: &str, out: &Path) -> Result<()> {
        let mut f = destination(out)?;
        let total = self.file_size(path)?;
        self.download_to(path, total, &mut f)?;
        save(f, out)
    }
    pub(super) fn file_size(&mut self, path: &str) -> Result<u64> {
        if self.exchange {
            Ok(self
                .list("/Orbit")?
                .into_iter()
                .find(|e| format!("/Orbit/{}", e.name) == path)
                .context("File not found")?
                .size)
        } else {
            Ok(self.call(5, path, "", 0, 0, &[])?.0)
        }
    }
    // Combo 2 checks the expected size before each read, including a partial
    // header or NACP request. A changed file length aborts the entire scan.
    pub(super) fn range(
        &mut self,
        path: &str,
        offset: u64,
        len: usize,
        total: u64,
    ) -> Result<Vec<u8>> {
        ensure!(
            len <= 1024 * 1024
                && offset
                    .checked_add(len as u64)
                    .is_some_and(|end| end <= total),
            "Invalid Homebrew read range"
        );
        let mut out = Vec::with_capacity(len);
        while out.len() < len {
            let pos = offset + out.len() as u64;
            let data = self.call(2, path, "", total, pos, &[])?.1;
            ensure!(
                data.len() as u64 == (total - pos).min(CHUNK as u64),
                "Short Homebrew read"
            );
            out.extend_from_slice(&data[..(len - out.len()).min(data.len())]);
        }
        Ok(out)
    }
    pub(super) fn download_to(&mut self, path: &str, total: u64, f: &mut impl Write) -> Result<()> {
        let chunk = if self.exchange { SIZE - 256 } else { CHUNK };
        let mut pos = 0;
        while pos < total {
            let b = if self.exchange {
                self.legacy(2, path, total, pos, &[])?
            } else {
                self.call(2, path, "", total, pos, &[])?.1
            };
            ensure!(
                b.len() as u64 == (total - pos).min(chunk as u64),
                "Short read"
            );
            f.write_all(&b)?;
            pos += b.len() as u64;
            if let Some(p) = &self.progress {
                p(pos, total)
            }
        }
        Ok(())
    }
    pub fn put(&mut self, src: &Path, path: &str) -> Result<()> {
        let (mut f, total) = source(src)?;
        self.upload_from(path, total, &mut f)
    }
    pub(super) fn upload_from(&mut self, path: &str, total: u64, f: &mut impl Read) -> Result<()> {
        let chunk = if self.exchange { SIZE - 256 } else { CHUNK };
        let mut buf = vec![0; chunk];
        let mut pos = 0;
        loop {
            let n = (total - pos).min(chunk as u64) as usize;
            f.read_exact(&mut buf[..n])?;
            if self.exchange {
                self.legacy(3, path, total, pos, &buf[..n])?;
            } else {
                self.call(3, path, "", total, pos, &buf[..n])?;
            }
            pos += n as u64;
            if let Some(p) = &self.progress {
                p(pos, total)
            }
            if pos == total {
                break;
            }
        }
        Ok(())
    }
}
#[test]
fn paths() {
    for bad in ["", "../x", "/a/../x", "/a//x", "/x.", "/x/", "/x:y"] {
        assert!(!valid(bad))
    }
    assert_eq!(join("/", "A").unwrap(), "/A");
    assert!(valid("/folder/数.bin"));
}
#[test]
fn picker_prevents_clobber_and_source_symlinks() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let out = folder.path().join("new");
    let mut temp = destination(&out)?;
    temp.write_all(b"partial")?;
    assert!(!out.exists());
    std::fs::write(&out, b"existing")?;
    assert!(save(temp, &out).is_err());
    assert_eq!(std::fs::read(&out)?, b"existing");
    assert!(destination(&out).is_err());
    let link = folder.path().join("symlink");
    std::os::unix::fs::symlink(&out, &link)?;
    assert!(source(&link).is_err());
    assert!(source(folder.path()).is_err());
    assert_eq!(source(&out)?.1, 8);
    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
#[test]
#[ignore = "Requires scripts/test-wireless.sh"]
fn paired_files_full_card() -> Result<()> {
    use sha2::{Digest, Sha256};
    use std::{
        net::{TcpListener, TcpStream},
        os::fd::OwnedFd,
        process::Command,
    };
    let root = tempfile::tempdir()?;
    let host = tempfile::tempdir()?;
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let client = TcpStream::connect(listener.local_addr()?)?;
    client.set_nodelay(true)?;
    client.set_read_timeout(Some(Duration::from_secs(5)))?;
    let (peer, _) = listener.accept()?;
    peer.set_nodelay(true)?;
    let mut child = Command::new(std::env::current_dir()?.join("target/fixture-files"))
        .env("ORBIT_TEST_HIDE_UTF8", "1")
        .current_dir(root.path())
        .stdin(OwnedFd::from(peer))
        .spawn()?;
    let mut d = Drive {
        exchange: false,
        transport: Transport::Wireless(Box::new(super::wire::Wire::start(client, [7; 32], true)?)),
        seq: 0,
        key: [0; 32],
        extended: false,
        verified_service: true,
        hints: None,
        pacing: None,
        progress: None,
        check: None,
        sid: None,
    };
    d.probe()?;
    assert!(d.list("/")?.is_empty());
    d.mkdir("/switch")?;
    d.mkdir("/switch/Example")?;
    let data = vec![0x47; CHUNK * 3 + 991];
    let name = "/switch/Example/demo.nro";
    d.upload_from(name, data.len() as u64, &mut &data[..])?;
    assert_eq!(
        d.range(name, CHUNK as u64 - 40, 128, data.len() as u64)?,
        data[..128]
    );
    assert_eq!(d.list("/switch/Example")?[0].size, data.len() as u64);
    let out = host.path().join("received");
    d.get(name, &out)?;
    assert_eq!(std::fs::read(&out)?, data);
    assert!(d.get(name, &out).is_err());
    let backup = "/switch/Example/old.bak";
    assert!(d.archive(name, backup, &[0; 32]).is_err());
    d.archive(name, backup, &Sha256::digest(&data).into())?;
    d.upload_from(name, 0, &mut &[][..])?;
    assert_eq!(d.file_size(name)?, 0);
    assert!(d.rename(name, backup).is_err());
    d.rename("/switch/Example", "/switch/Updated")?;
    assert!(d.mkdir("/Nintendo").is_err());
    assert!(d.mkdir("/kaihen").is_err());
    std::fs::create_dir(root.path().join("kaihen"))?;
    std::fs::write(root.path().join("kaihen/orbit-drive.key"), [0; 32])?;
    assert!(d.file_size("/kaihen/orbit-drive.key").is_err());
    for i in 0..350 {
        std::fs::write(root.path().join(format!("switch/{i}")), b"")?;
    }
    assert_eq!(d.list("/switch")?.len(), 351);
    d.hints = Some(host.path().join("names.json"));
    std::fs::write(root.path().join("Café 7"), b"external")?;
    assert!(!d.list("/")?.iter().any(|e| e.name == "Café 7"));
    d.locate("/", "Cafe\u{301} 7")?;
    assert!(d.list("/")?.iter().any(|e| e.name == "Café 7"));
    assert!(d.locate("/", "../Café 7").is_err());
    std::fs::write(root.path().join("Ancien été.txt"), b"legacy")?;
    std::fs::write(host.path().join("activity.jsonl"),serde_json::json!({"operation":"upload_file","result":"Completed","detail":"path=\"/Ancien été.txt\""}).to_string())?;
    assert!(
        d.list("/")?
            .iter()
            .any(|r| r.name == "Ancien été.txt" && r.size == 6)
    );
    std::fs::remove_file(root.path().join("Ancien été.txt"))?;
    assert!(!d.list("/")?.iter().any(|r| r.name == "Ancien été.txt"));
    d.upload_from("/Résumé 01.txt", 3, &mut &b"abc"[..])?;
    assert!(
        d.list("/")?
            .iter()
            .any(|e| e.name == "Résumé 01.txt" && e.size == 3)
    );
    d.rename("/Résumé 01.txt", "/renamed.txt")?;
    assert!(!d.list("/")?.iter().any(|e| e.name == "Résumé 01.txt"));
    use super::recovery;
    let old: [u8; 32] = Sha256::digest(b"abc").into();
    let new: [u8; 32] = Sha256::digest(b"def").into();
    let row = recovery::save(
        &mut d,
        "/renamed.txt",
        "/renamed.txt",
        "Replaced",
        "Test",
        old,
    )?;
    assert!(d.purge(&row.path, &new).is_err());
    assert!(
        d.purge("/switch/Updated/old.bak", &Sha256::digest(&data).into())
            .is_err()
    );
    assert!(
        d.purge("/Orbit/Recovery/Transfers/../renamed.txt", &old)
            .is_err()
    );
    assert_eq!(d.checksum(&row.path)?, old);
    d.upload_from("/renamed.txt", 3, &mut &b"def"[..])?;
    assert!(recovery::commit(&mut d, &[(row.clone(), old)]).is_err());
    assert_eq!(d.file_size(&row.path)?, 3);
    let listing = recovery::handle(&mut d, &serde_json::json!({"action":"recovery_list"}))?;
    let list: Vec<recovery::Record> = serde_json::from_slice(&listing)?;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].original, "/renamed.txt");
    assert!(recovery::handle(&mut d,&serde_json::json!({"action":"recovery_restore","path":row.path,"hash":row.sha256,"to":"/renamed.txt"})).is_err());
    recovery::handle(
        &mut d,
        &serde_json::json!({"action":"recovery_restore","path":row.path,"hash":row.sha256,"to":"/restored.txt"}),
    )?;
    assert_eq!(d.checksum("/restored.txt")?, old);
    assert_eq!(recovery::commit(&mut d, &[(row.clone(), new)])?, 1);
    assert!(d.file_size(&row.path).is_err());
    assert!(d.list("/Orbit/Recovery/Records")?.is_empty());
    assert_eq!(d.checksum("/renamed.txt")?, new);
    let trash = recovery::save(
        &mut d,
        "/restored.txt",
        "/restored.txt",
        "Moved to recovery",
        "Test",
        old,
    )?;
    assert_eq!(recovery::commit(&mut d, &[])?, 0);
    assert_eq!(d.checksum(&trash.path)?, old);
    recovery::handle(
        &mut d,
        &serde_json::json!({"action":"recovery_delete","path":trash.path,"hash":trash.sha256}),
    )?;
    assert!(d.file_size(&trash.path).is_err());
    d.authorize(false, || false);
    assert!(d.mkdir("/revoked").is_err());
    assert!(!root.path().join("revoked").exists());
    drop(d);
    assert!(child.wait()?.success());
    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
#[test]
#[ignore = "Uses built-in WebDAV with a local OWF5 server and temporary card"]
fn finder_wireless_mount() -> Result<()> {
    use std::{
        net::{TcpListener, TcpStream},
        os::fd::OwnedFd,
        process::Command,
    };
    let root = tempfile::tempdir()?;
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let client = TcpStream::connect(listener.local_addr()?)?;
    client.set_nodelay(true)?;
    client.set_read_timeout(Some(Duration::from_secs(5)))?;
    let (peer, _) = listener.accept()?;
    peer.set_nodelay(true)?;
    let mut child = Command::new(std::env::current_dir()?.join("target/fixture-files"))
        .current_dir(root.path())
        .stdin(OwnedFd::from(peer))
        .spawn()?;
    let d = Drive {
        exchange: false,
        transport: Transport::Wireless(Box::new(super::wire::Wire::start(client, [7; 32], true)?)),
        seq: 0,
        key: [0; 32],
        extended: false,
        verified_service: true,
        hints: None,
        pacing: None,
        progress: None,
        check: None,
        sid: None,
    };

    super::browser::check_mount(root.path(), d)?;
    assert!(child.wait()?.success());
    Ok(())
}
