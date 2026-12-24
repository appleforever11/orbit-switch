//! Homebrew inventory and verified package downloads. No console data goes into catalog requests.
use anyhow::{Result, ensure};
use serde::Deserialize;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub checksum: Option<String>,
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
    pub asset: String,
    pub sha256: String,
    pub size: u64,
    pub release_tag: String,
}
#[derive(Clone, Debug)]
pub struct Package {
    pub executable_sha256: Option<String>,
    pub asset: Asset,
    pub title: &'static str,
    pub repo: &'static str,
    names: &'static [&'static str],
    pub version: String,
}
impl Package {
    pub fn matches(&self, app: &Installed) -> bool {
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
    PROJECTS
        .iter()
        .filter_map(|&(id, title, repo, names)| {
            let url = format!("https://github.com/{repo}");
            let mut entries = feed
                .packages
                .iter()
                .filter(|r| r.name == id && r.url == url);
            let record = entries.next()?;
            if entries.next().is_some()
                || record.version.is_empty()
                || record.version.len() > 48
                || !record
                    .version
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
            {
                return None;
            }
            Some(Package {
                executable_sha256: if record.asset.asset.ends_with(".nro")
                    && record.asset.sha256.len() == 64
                    && record.asset.sha256.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    Some(record.asset.sha256.to_lowercase())
                } else {
                    None
                },
                asset: record.asset.clone(),
                title,
                repo,
                names,
                version: record.version.clone(),
            })
        })
        .collect()
}
pub fn catalog() -> Result<Vec<Package>> {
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
        .read_json()?;
    let mut result = select(feed);
    // The feed hashes the whole ZIP. Only the Switch 2 NRO is installed.
    for pkg in result.iter_mut().filter(|p| p.title == "Sphaira") {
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

impl Package {
    pub fn file(&self) -> String {
        if self.title == "Sphaira" {
            "sphaira.nro".into()
        } else {
            self.asset.asset.clone()
        }
    }
    pub fn destination(&self) -> String {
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
        if self.newer(a) {
            "Update available"
        } else if local == remote {
            "Different build"
        } else {
            "Custom version"
        }
    }
    fn url(&self) -> Result<String> {
        let a = &self.asset;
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
    pub fn download(
        &self,
        progress: &crate::library::Progress<'_>,
    ) -> Result<tempfile::NamedTempFile> {
        use sha2::{Digest, Sha256};
        use std::io::{Read, Seek, Write};
        let agent = ureq::Agent::new_with_config(
            ureq::Agent::config_builder()
                .https_only(true)
                .timeout_global(Some(Duration::from_secs(120)))
                .build(),
        );
        let mut response = agent
            .get(self.url()?)
            .header("User-Agent", "Orbit-Switch")
            .call()?;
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
            ensure!(count <= self.asset.size, "Unexpected package length");
            hash.update(&buf[..n]);
            out.write_all(&buf[..n])?;
            meter(count);
        }
        ensure!(
            count == self.asset.size && format!("{:x}", hash.finalize()) == self.asset.sha256,
            "Package checksum or size mismatch"
        );
        out.rewind()?;
        if self.title == "Sphaira" {
            let mut zip = zip::ZipArchive::new(out)?;
            let nro = zip.by_name("nx2/switch/sphaira/sphaira.nro")?;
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
        Ok(())
    }
}
