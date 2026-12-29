//! Homebrew inventory and verified package downloads. No console data goes into catalog requests.
use anyhow::{Result, ensure};
use serde::Deserialize;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
pub struct Installed {
    pub checksum: Option<String>,
    #[serde(skip)]
    pub icon: Option<std::sync::Arc<[u8]>>,
    pub path: String,
    pub size: u64,
    pub title: String,
    pub version: String,
}

pub fn image_end(header: &[u8], size: u64) -> Option<u64> {
    if header.get(16..20)? != b"NRO0" {
        return None;
    }
    let end = u32::from_le_bytes(header.get(24..28)?.try_into().ok()?) as u64;
    (end >= 0x80 && end.checked_add(40)? <= size).then_some(end)
}

pub const CONTROL_LEN: usize = 0x3070;
pub fn control_offset(asset: &[u8], end: u64, size: u64) -> Option<u64> {
    if asset.get(..4)? != b"ASET" {
        return None;
    }
    let offset = u64::from_le_bytes(asset.get(24..32)?.try_into().ok()?);
    let len = u64::from_le_bytes(asset.get(32..40)?.try_into().ok()?);
    let pos = end.checked_add(offset)?;
    (offset >= 40 && len >= CONTROL_LEN as u64 && pos.checked_add(len)? <= size).then_some(pos)
}
fn field(data: &[u8]) -> String {
    String::from_utf8_lossy(data.split(|b| *b == 0).next().unwrap_or_default())
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_owned()
}
pub fn metadata(data: &[u8]) -> Option<(String, String)> {
    let title = data
        .get(..0x3000)?
        .as_chunks::<0x300>()
        .0
        .iter()
        .map(|locale| field(&locale[..512]))
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    Some((title, field(data.get(0x3060..CONTROL_LEN)?)))
}

// Pin upstream identities. The third-party catalog can supply versions, never arbitrary links.
const PROJECTS: &[(&str, &str, &str, &[&str])] = &[
    ("akira", "Akira", "chiaki-ng/akira-ounce", &["akira"]),
    (
        "brewstore",
        "Brewstore",
        "HerXayah/brewstore",
        &["brewstore"],
    ),
    (
        "kaicanvas",
        "KaiCanvas",
        "mizuiroame/kaicanvas",
        &["kaicanvas"],
    ),
    ("kaitube", "KaiTube", "Sank-kab/KaiTube", &["kaitube"]),
    ("sw2ps2", "SW2PS2", "Rodpad/SW2PS2", &["sw2ps2"]),
    ("jksv-ns2", "JKSV-NS2", "Aster145/JKSV-NS2", &["jksv-ns2"]),
    (
        "checkpoint",
        "Checkpoint for kaiHEN",
        "wowilookgood/Checkpoint",
        &["checkpoint-hen"],
    ),
    ("sphaira", "Sphaira", "NaGaa95/sphaira", &["sphaira"]),
    (
        "sw2transfer",
        "SW2Transfer",
        "Rodpad/SW2Transfer",
        &["sw2transfer"],
    ),
    (
        "ouncemtp",
        "OunceMTP",
        "venustrikes/ouncemtp",
        &["ouncemtp"],
    ),
    (
        "nxgallery",
        "NXGallery",
        "wowilookgood/NXGallery",
        &["nxgallery-hen"],
    ),
];

#[derive(Deserialize)]
struct Feed {
    packages: Vec<Record>,
}
#[derive(Deserialize, Default)]
struct Record {
    name: String,
    url: String,
    version: String,
    #[serde(flatten)]
    asset: Asset,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Asset {
    pub icon: String,
    pub banner_url: String,
    pub published: u64,
    pub category: String,
    pub changelog: String,
    pub description: String,
    pub author: String,
    pub asset: String,
    pub sha256: String,
    pub size: u64,
    pub release_tag: String,
}
// The feed cannot redirect a release to a different publisher, executable or SD path.
#[derive(Debug, Deserialize)]
struct Pin<'a> {
    #[serde(default, borrow)]
    hints: Vec<&'a str>,
    id: &'a str,
    title: &'a str,
    url: &'a str,
    tag: &'a str,
    asset: &'a str,
    sha: &'a str,
    dest: &'a str,
    member: &'a str,
    files: usize,
}
pub fn asset_hints(app: &str) -> Vec<String> {
    pins()
        .iter()
        .filter(|pin| pin.dest.trim_start_matches('/').eq_ignore_ascii_case(app))
        .flat_map(|pin| {
            let base = pin.dest.rsplit_once('/').unwrap().0.trim_start_matches('/');
            let data: &[&str] = match pin.id {
                "fnvounce" => &[
                    "switch/fnv/FalloutNV.exe",
                    "switch/fnv/Fallout_default.ini",
                    "switch/fnv/Data",
                ],
                "fo3ounce" => &[
                    "switch/fo3/Fallout3.exe",
                    "switch/fo3/Fallout_default.ini",
                    "switch/fo3/Data",
                ],
                "balatro-switch2" => &["switch/balatro/game"],
                "halflife-switch2" => &["switch/xash3d/valve"],
                "perfectdark-switch2" => &["switch/pd/data"],
                "reblue" => &["switch/reblue/game"],
                "recharged-nx2" => &["switch/recharged/game"],
                _ => &[],
            };
            pin.hints
                .iter()
                .map(move |file| format!("{base}/{file}"))
                .chain(data.iter().map(|s| s.to_string()))
        })
        .collect()
}
fn pins() -> &'static [Pin<'static>] {
    static PINS: std::sync::OnceLock<Vec<Pin<'static>>> = std::sync::OnceLock::new();
    PINS.get_or_init(|| {
        serde_json::from_str(include_str!("../assets/homebrew-index.json"))
            .expect("bundled catalog index")
    })
}
#[derive(Clone, Debug)]
pub struct Package {
    pin: &'static Pin<'static>,
    pub curated: bool,
    pub executable_sha256: Option<String>,
    offline_only: bool,
    pub asset: Asset,
    pub title: &'static str,
    pub repo: &'static str,
    names: &'static [&'static str],
    pub version: String,
}
impl Package {
    pub fn matches(&self, app: &Installed) -> bool {
        if !self.curated {
            if self.pin.dest.is_empty() {
                return false;
            }
            if self.executable_sha256.is_some() && app.checksum == self.executable_sha256 {
                return true;
            }
            let file = app.path.rsplit('/').next().unwrap_or("");
            return file.eq_ignore_ascii_case(self.pin.dest.rsplit('/').next().unwrap())
                || (self.identity(&app.title)
                    && self.pin.dest.rsplit_once('/').is_some_and(|(dir, _)| {
                        dir != "/switch"
                            && app
                                .path
                                .rsplit_once('/')
                                .is_some_and(|(parent, _)| parent.eq_ignore_ascii_case(dir))
                    }));
        }
        let file = app
            .path
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let stem = file.strip_suffix(".nro").unwrap_or_default();
        self.names.contains(&stem)
            || (matches!(self.title, "JKSV-NS2" | "KaiTube")
                && stem
                    .strip_prefix(self.names[0])
                    .and_then(|v| v.strip_prefix('-'))
                    .is_some_and(|v| semver::Version::parse(v).is_ok()))
    }
    pub fn newer(&self, app: &Installed) -> bool {
        let parse = |v: &str| semver::Version::parse(v.trim_start_matches('v')).ok();
        matches!((parse(&self.version),parse(&app.version)),(Some(a),Some(b)) if a.cmp_precedence(&b).is_gt())
    }
}
fn select(feed: Feed) -> Vec<Package> {
    pins()
        .iter()
        .filter_map(|pin| {
            let id = pin.id;
            let url = pin.url;
            let known = PROJECTS.iter().find(|row| row.0 == id);
            let curated = known.is_some();
            let (_, title, repo, names) =
                known
                    .copied()
                    .unwrap_or((id, pin.title, url.splitn(4, '/').nth(3)?, &[]));
            let mut entries = feed
                .packages
                .iter()
                .filter(|r| r.name == id && r.url == url);
            let record = entries.next()?;
            if entries.next().is_some()
                || record.version.is_empty()
                || record.version.len() > 48
                || (record.version != pin.tag
                    && !record
                        .version
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b)))
            {
                return None;
            }
            Some(Package {
                pin,
                curated,
                executable_sha256: if record.asset.asset.ends_with(".nro")
                    && record.asset.sha256.len() == 64
                    && record.asset.sha256.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    Some(record.asset.sha256.to_lowercase())
                } else {
                    None
                },
                offline_only: false,
                asset: record.asset.clone(),
                title,
                repo,
                names,
                version: record.version.clone(),
            })
        })
        .collect()
}
// First launch must work even with no network or previously mounted card.
pub fn bundled() -> Vec<Package> {
    select(
        serde_json::from_str(include_str!("../assets/store.json")).expect("bundled store metadata"),
    )
}
pub fn browsing_catalog() -> Vec<Package> {
    let saved = std::fs::read(cache().join("catalog.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .map(select)
        .unwrap_or_default();
    merge(saved)
}
pub fn merge(mut latest: Vec<Package>) -> Vec<Package> {
    for pkg in bundled() {
        if !latest.iter().any(|p| p.id() == pkg.id()) {
            latest.push(pkg);
        }
    }
    for pkg in &mut latest {
        pkg.recall_archive();
    }
    latest.sort_by_cached_key(|pkg| pkg.title.to_lowercase());
    latest
}
pub fn cache() -> std::path::PathBuf {
    crate::config().with_file_name("Verified Packages")
}
pub fn clear_cache() -> Result<String> {
    let mut freed = 0;
    for f in std::fs::read_dir(cache())? {
        let f = f?;
        let name = f.file_name();
        let Some(key) = name.to_str() else { continue };
        if f.file_type()?.is_file() && key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())
        {
            let size = f.metadata()?.len();
            std::fs::remove_file(f.path())?;
            freed += size;
        }
    }
    Ok(format!(
        "Cleared {} of cached downloads",
        crate::library::units(freed)
    ))
}
pub fn offline() -> Result<Vec<Package>> {
    let mut entries = select(serde_json::from_reader(std::fs::File::open(
        cache().join("catalog.json"),
    )?)?);
    entries.retain(|a| a.available() && a.cached());
    for pkg in &mut entries {
        pkg.offline_only = true;
        pkg.recall_archive();
    }
    ensure!(!entries.is_empty(), "No cached releases available");
    Ok(entries)
}
pub fn catalog() -> Result<Vec<Package>> {
    load_catalog(true)
}
pub fn load_catalog(inspect_zip: bool) -> Result<Vec<Package>> {
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .build(),
    );
    let feed = agent
        .get("https://raw.githubusercontent.com/HerXayah/brewstore-repo/main/catalog.json")
        .header("User-Agent", "Orbit-Switch")
        .call()?
        .body_mut()
        .with_config()
        .limit(4_000_000)
        .read_to_vec()?;
    let mut result = select(serde_json::from_slice(&feed)?);
    if !result.is_empty() {
        let _ = (|| -> Result<()> {
            std::fs::create_dir_all(cache())?;
            let file = tempfile::NamedTempFile::new_in(cache())?;
            std::fs::write(file.path(), feed)?;
            file.persist(cache().join("catalog.json"))?;
            Ok(())
        })();
    }
    for pkg in &mut result {
        pkg.recall_archive();
    }
    // The feed hashes the whole ZIP. Only the Switch 2 NRO is installed.
    for pkg in result
        .iter_mut()
        .filter(|p| inspect_zip && p.title == "Sphaira" && p.executable_sha256.is_none())
    {
        if pkg.asset.sha256 == "0d0ba4af8d279faf4719e17892692bb1a3e25ed85ab580638d05f0919d1af926" {
            pkg.executable_sha256 =
                Some("a747e14563373d9ee1ee7fb356f68c3619a329ec61d995b593ef0ce43b993fab".into());
        } else {
            let cancel = Default::default();
            let progress = crate::library::Progress {
                cancel: &cancel,
                update: &|_| {},
            };
            pkg.executable_sha256 = pkg
                .download(&progress)
                .and_then(|f| crate::library::manage::digest(f.path()))
                .ok();
        }
    }
    ensure!(
        !result.is_empty(),
        "No matching Switch 2 projects in the catalog"
    );
    Ok(result)
}

// Only the digest of a publisher download is cached, never the installed inventory.
type ArchiveCache = std::sync::Mutex<std::collections::HashMap<(String, &'static str), String>>;
fn archives() -> &'static ArchiveCache {
    static CACHE: std::sync::OnceLock<ArchiveCache> = std::sync::OnceLock::new();
    CACHE.get_or_init(Default::default)
}
impl Package {
    /// Reuse a local download after relaunch. Verify the full archive and
    /// inspect the pinned Switch 2 executable, even for multi-platform ZIPs.
    pub fn check_saved_archive(mut self) -> Result<()> {
        ensure!(self.archive() && self.cached(), "No saved archive");
        self.offline_only = true;
        let cancel = Default::default();
        let progress = crate::library::Progress {
            cancel: &cancel,
            update: &|_| {},
        };
        self.download(&progress)?;
        Ok(())
    }
    pub fn recall_archive(&mut self) {
        if self.archive()
            && self.executable_sha256.is_none()
            && let Ok(cache) = archives().lock()
        {
            self.executable_sha256 = cache
                .get(&(self.asset.sha256.clone(), self.pin.member))
                .cloned();
        }
    }
    pub fn website(&self) -> &str {
        self.pin.url
    }
    fn newer_release(&self) -> bool {
        let parse = |s: &str| semver::Version::parse(s.trim_start_matches('v')).ok();
        let a = &self.asset;
        a.release_tag == self.version
            && a.asset == self.pin.asset
            && !self.pin.dest.is_empty()
            && a.sha256.len() == 64
            && a.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            && a.size > 0
            && matches!((parse(self.pin.tag),parse(&self.version)),(Some(old),Some(new)) if new.pre.is_empty() && new.build.is_empty() && new.cmp_precedence(&old).is_gt())
    }
    pub fn enabled(&self) -> bool {
        self.curated
            || self.newer_release()
            || (!self.pin.dest.is_empty()
                && self.pin.sha == self.asset.sha256
                && self.pin.asset == self.asset.asset
                && self.pin.tag == self.asset.release_tag)
    }
    pub fn components(&self) -> &'static [(&'static str, &'static str)] {
        match self.id() {
            "nx2linux" => &[(
                "NX2Linux-0.5.1-Beta/NX2Linux.nro",
                "switch/NX2Linux/NX2Linux.nro",
            )],
            "revc" => &[("reVC-oal-switch/reVC.nro", "switch/reVC/reVC.nro")],
            "drako3d" => &[("", "kaihen/lib/libdrako3d.so.1")],
            "sdl3" => &[("", "kaihen/lib/libSDL3.so.0")],
            "ftpd-plugin" => &[("kaihen/plugins/ftpd.nso", "kaihen/plugins/ftpd.nso")],
            "ouncerpc" => &[(
                "ouncerpc/SD Card/kaihen/plugins/ouncerpc.nso",
                "kaihen/plugins/ouncerpc.nso",
            )],
            "kai-menu-music" => &[
                (
                    "kaihen/plugins/kai-menu-music.nso",
                    "kaihen/plugins/kai-menu-music.nso",
                ),
                (
                    "switch/kai-menu-music-selector/kai-menu-music-selector.nro",
                    "switch/kai-menu-music-selector/kai-menu-music-selector.nro",
                ),
            ],
            "hbmenu" => &[("", "hbmenu.nro")],
            "hbmenu-official" => &[("sdcard/hbmenu.nro", "hbmenu.nro")],
            _ => &[],
        }
    }
    pub fn available(&self) -> bool {
        self.enabled()
            || (!self.components().is_empty()
                && self.pin.sha == self.asset.sha256
                && self.pin.asset == self.asset.asset
                && self.pin.tag == self.asset.release_tag)
    }
    pub fn details(&self) -> String {
        if matches!(self.id(), "nx2linux" | "revc") && self.available() {
            return "Compressed bundle · Requires additional user files".into();
        }
        if self.available() && !self.components().is_empty() {
            return "Component · Review each file · Requires card root".into();
        }
        if !self.enabled() {
            return "Manual setup · Open the publisher’s installation guide".into();
        }
        if self.curated {
            return "Curated · Switch 2 NRO".into();
        }
        if self.pin.member.is_empty() {
            return "Community · Standalone NRO".into();
        }
        format!(
            "Community ZIP · {} files · Updates replace the app only",
            self.pin.files
        )
    }
    pub fn member(&self) -> &str {
        self.pin.member
    }
    pub fn archive(&self) -> bool {
        !self.pin.member.is_empty()
    }
    pub fn file(&self) -> String {
        if self.title == "Sphaira" {
            "sphaira.nro".into()
        } else {
            self.asset.asset.clone()
        }
    }
    pub fn destination(&self) -> String {
        if !self.curated {
            return self.pin.dest.to_owned();
        }
        format!("/switch/{}/{}", self.names[0], self.file())
    }
    pub fn identity(&self, title: &str) -> bool {
        title.eq_ignore_ascii_case(self.title.split(" for ").next().unwrap())
    }
    pub fn status(&self, a: &Installed) -> &'static str {
        let (Some(expected), Some(actual)) = (&self.executable_sha256, &a.checksum) else {
            return "Review required";
        };
        if actual == expected {
            return "Up to date";
        }
        if !self.identity(&a.title) || a.version.is_empty() {
            return "Review required";
        }
        let parse = |v: &str| semver::Version::parse(v.trim_start_matches('v')).ok();
        let (Some(local), Some(remote)) = (parse(&a.version), parse(&self.version)) else {
            return "Custom version";
        };
        if !local.pre.is_empty() || !remote.pre.is_empty() || !local.build.is_empty() {
            return "Review required";
        }
        if self.newer(a) && self.enabled() {
            "Update available"
        } else if local == remote {
            "Different build"
        } else {
            "Custom version"
        }
    }
    fn url(&self) -> Result<String> {
        let a = &self.asset;
        if !self.curated {
            ensure!(
                self.available()
                    && (self.pin.dest.starts_with("/switch/") || !self.components().is_empty())
                    && self.pin.sha.len() == 64,
                "Manual setup required for this release"
            );
            let route = if self.pin.url.starts_with("https://gitlab.com/") {
                format!("-/releases/{}/downloads", a.release_tag)
            } else {
                format!("releases/download/{}", a.release_tag)
            };
            return Ok(format!("{}/{}/{}", self.pin.url, route, self.pin.asset));
        }
        ensure!(
            a.release_tag == self.version
                && !matches!(a.release_tag.as_str(), "." | "..")
                && (128..=256 * 1024 * 1024).contains(&a.size)
                && a.sha256.len() == 64
                && a.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
            "Incomplete release metadata"
        );
        let name = &a.asset;
        ensure!(
            name.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
                && if self.title == "Sphaira" {
                    name == "sphaira.zip"
                } else {
                    name.ends_with(".nro")
                        && self.matches(&Installed {
                            path: name.clone(),
                            checksum: None,
                            icon: None,
                            size: 0,
                            title: String::new(),
                            version: String::new(),
                        })
                },
            "Unexpected asset name"
        );
        Ok(format!(
            "https://github.com/{}/releases/download/{}/{}",
            self.repo, a.release_tag, name
        ))
    }
    pub fn id(&self) -> &'static str {
        self.pin.id
    }
    pub fn downloadable(&self) -> bool {
        self.url().is_ok()
    }
    pub fn cached(&self) -> bool {
        self.asset.sha256.len() == 64
            && self.asset.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            && cache()
                .join(&self.asset.sha256)
                .symlink_metadata()
                .is_ok_and(|m| m.is_file())
    }
    pub fn locate(&self, zip: &mut zip::ZipArchive<tempfile::NamedTempFile>) -> Result<String> {
        let names = zip.file_names().collect::<Vec<_>>();
        if names.contains(&self.pin.member) {
            return Ok(self.pin.member.into());
        }
        let suffix = format!("/{}", self.pin.member);
        let matches = names
            .into_iter()
            .filter(|s| s.ends_with(&suffix))
            .collect::<Vec<_>>();
        ensure!(
            matches.len() == 1,
            "Archive layout changed or ambiguous. Review publisher instructions."
        );
        Ok(matches[0].into())
    }
    pub fn fetch(
        &self,
        progress: &crate::library::Progress<'_>,
    ) -> Result<tempfile::NamedTempFile> {
        use sha2::{Digest, Sha256};
        use std::io::{Read, Seek, Write};
        let url = self.url()?;
        let path = cache().join(&self.asset.sha256);
        if self.cached() {
            (progress.update)(format!("Checking cached {}", self.title));
            let mut tmp = tempfile::NamedTempFile::new()?;
            std::io::copy(&mut std::fs::File::open(&path)?, &mut tmp)?;
            ensure!(
                crate::library::manage::digest(tmp.path())? == self.asset.sha256,
                "Cached package changed. Clear the cache and retry."
            );
            tmp.rewind()?;
            return Ok(tmp);
        }
        ensure!(!self.offline_only, "Cached package no longer available");
        let agent = ureq::Agent::new_with_config(
            ureq::Agent::config_builder()
                .https_only(true)
                .timeout_global(Some(Duration::from_secs(600)))
                .build(),
        );
        let mut response = agent.get(url).header("User-Agent", "Orbit-Switch").call()?;
        let mut input = response.body_mut().as_reader();
        let mut out = tempfile::NamedTempFile::new()?;
        let mut hash = Sha256::new();
        let mut buf = vec![0; 128 * 1024];
        let mut count = 0;
        let mut meter = crate::transfer::meter(progress, "Downloading", self.asset.size);
        loop {
            progress.check()?;
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            count += n as u64;
            ensure!(
                count <= 1024 * 1024 * 1024 && (self.asset.size == 0 || count <= self.asset.size),
                "Unexpected package length"
            );
            hash.update(&buf[..n]);
            out.write_all(&buf[..n])?;
            meter(count);
        }
        ensure!(
            (self.asset.size == 0 || count == self.asset.size)
                && format!("{:x}", hash.finalize()) == self.asset.sha256,
            "Package checksum or size mismatch"
        );
        let _ = (|| -> Result<()> {
            std::fs::create_dir_all(cache())?;
            let tmp = tempfile::NamedTempFile::new_in(cache())?;
            std::fs::copy(out.path(), tmp.path())?;
            tmp.persist_noclobber(path)?;
            Ok(())
        })();
        out.rewind()?;
        Ok(out)
    }
    pub fn save_archive(
        &self,
        to: &std::path::Path,
        progress: &crate::library::Progress<'_>,
    ) -> Result<()> {
        ensure!(self.archive() && self.enabled(), "Manual setup required");
        let mut source = self.fetch(progress)?;
        let mut staged =
            tempfile::NamedTempFile::new_in(to.parent().unwrap_or(std::path::Path::new(".")))?;
        std::io::copy(&mut source, &mut staged)?;
        staged.as_file().sync_all()?;
        ensure!(
            crate::library::manage::digest(staged.path())? == self.asset.sha256,
            "Archive readback failed"
        );
        staged.persist_noclobber(to)?;
        Ok(())
    }
    pub fn download(
        &self,
        progress: &crate::library::Progress<'_>,
    ) -> Result<tempfile::NamedTempFile> {
        use std::io::{Read, Seek};
        let mut out = self.fetch(progress)?;
        if self.archive() {
            let mut zip = zip::ZipArchive::new(out)?;
            let member = self.locate(&mut zip)?;
            let nro = zip.by_name(&member)?;
            ensure!(
                nro.enclosed_name().is_some() && !nro.is_symlink() && nro.name().ends_with(".nro"),
                "Unsafe archive member"
            );
            let size = nro.size();
            ensure!(
                nro.is_file() && size <= 256 * 1024 * 1024,
                "Unexpected Switch 2 archive layout"
            );
            out = tempfile::NamedTempFile::new()?;
            ensure!(
                std::io::copy(&mut nro.take(size + 1), &mut out)? == size,
                "Incomplete NRO"
            );
        }
        out.as_file().sync_all()?;
        out.rewind()?;
        crate::transfer::Upload::homebrew(out.path())?;
        if self.archive()
            && let Ok(mut cache) = archives().lock()
        {
            cache.insert(
                (self.asset.sha256.clone(), self.pin.member),
                crate::library::manage::digest(out.path())?,
            );
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds_and_localized_metadata() {
        let mut a = [0u8; 40];
        a[..4].copy_from_slice(b"ASET");
        a[24..32].copy_from_slice(&u64::MAX.to_le_bytes());
        assert_eq!(control_offset(&a, 128, 50000), None);
        let mut d = vec![0; CONTROL_LEN];
        d[0x300..0x304].copy_from_slice(b"Test");
        d[0x3060..0x3065].copy_from_slice(b"1.2.3");
        assert_eq!(metadata(&d), Some(("Test".into(), "1.2.3".into())));
    }
    #[test]
    fn match_known_project_and_compare_versions() {
        let row = |repo: &str| Record {
            name: "jksv-ns2".into(),
            url: format!("https://github.com/{repo}"),
            version: "v1.10.0".into(),
            ..Default::default()
        };
        let mut apps = select(Feed {
            packages: vec![row("Aster145/JKSV-NS2"), row("someone/other")],
        });
        assert_eq!(apps.len(), 1);
        let mut p = apps.pop().unwrap();
        p.executable_sha256 = Some("a".repeat(64));
        let mut app = Installed {
            path: "/switch/JKSV-NS2-1.9.0.nro".into(),
            title: String::new(),
            checksum: None,
            icon: None,
            size: 0,
            version: "1.9.0".into(),
        };
        assert!(p.matches(&app) && p.newer(&app));
        assert_eq!(p.status(&app), "Review required");
        app.checksum = Some("a".repeat(64));
        assert_eq!(p.status(&app), "Up to date");
        app.title = "JKSV-NS2".into();
        app.checksum = Some("b".repeat(64));
        app.version = "1.10.0".into();
        assert_eq!(p.status(&app), "Different build");
        app.version = "1.9.0".into();
        assert_eq!(p.status(&app), "Update available");
        app.version = "1.9.0-fork".into();
        assert_eq!(p.status(&app), "Review required");
        app.version = "custom".into();
        assert!(!p.newer(&app));
        app.path = "/switch/JKSV.nro".into();
        assert!(!p.matches(&app));
    }
    #[test]
    #[ignore = "Requests public Brewstore metadata"]
    fn live_catalog() -> Result<()> {
        let apps = catalog()?;
        println!("Matched {} projects", apps.len());
        assert!(apps.iter().any(|a| a.title == "JKSV-NS2"));
        println!(
            "{} active projects, {} mapped packages",
            apps.len(),
            apps.iter().filter(|a| a.available()).count()
        );
        for app in apps.iter().filter(|a| a.available()) {
            app.url()?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn validate_catalog_index() {
    let mut ids = std::collections::HashSet::new();
    for pin in pins() {
        assert!(ids.insert(pin.id));
        if pin.dest.is_empty() {
            continue;
        }
        assert!(
            pin.dest.starts_with("/switch/")
                && pin.dest.ends_with(".nro")
                && pin.dest[1..].split('/').all(crate::library::allowed_name)
        );
        assert!(pin.sha.len() == 64 && pin.sha.bytes().all(|v| v.is_ascii_hexdigit()));
        assert!(
            pin.url.starts_with("https://github.com/")
                || pin.url.starts_with("https://gitlab.com/")
        );
        assert!(pin.member.is_empty() || pin.member.split('/').all(crate::transfer::valid_name));
    }
    assert_eq!(ids.len(), 146);
    assert_eq!(pins().iter().filter(|p| !p.dest.is_empty()).count(), 133);
    assert_eq!(pins().iter().filter(|p| !p.member.is_empty()).count(), 52);
}

impl Package {
    pub fn compatibility(&self) -> String {
        let kind = if !self.available() {
            "Manual installation"
        } else if self.curated {
            "Curated Switch 2 release"
        } else {
            "Community Switch 2 release · runtime unconfirmed"
        };
        let desc = self.asset.description.to_lowercase();
        let extra = if [
            "require",
            "needs ",
            "your own",
            "bring ",
            "bios",
            "depends",
            "game files",
        ]
        .iter()
        .any(|s| desc.contains(s))
        {
            " · Check publisher prerequisites before launching"
        } else {
            ""
        };
        let specific = match self.id() {
            "nx2linux" => " · Guest disk setup requires a separate Linux PC",
            "revc" => " · Provide your own PC game files",
            "hbmenu" | "hbmenu-official" => " · Replaces the root menu. Choose one build",
            "ftpd-plugin" => " · FTP network service. Use only on an isolated trusted network",
            "ouncerpc" => " · Requires a separate desktop companion",
            "kai-menu-music" => " · User-provided audio required",
            "okaihen" => " · Requires kaiHEN libraries, SDL3 and drako3d",
            "drako3d" | "sdl3" => " · Shared library. Verify compatibility with installed apps",
            "papercut-ounce" => " · US build only. Other regions require manual setup",
            _ => extra,
        };
        format!("{kind}{specific}")
    }
}
