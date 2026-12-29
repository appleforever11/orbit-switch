//! Exercise the same inventory, release preparation and readback as a local card.
//! Under cfg(test), crate::config() gives the cache and backups a temporary root.
use super::{
    Saved,
    actions::{Offer, decide},
    updates,
};
use crate::{
    homebrew::{self, Installed, Package},
    library::{
        self, Drive, Output, Progress, Source, Task,
        manage::{Action, Change},
    },
};
use anyhow::{Context, Result, bail};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    sync::{Mutex, atomic::Ordering},
};
use tempfile::{TempDir, TempPath};

// A small synthetic NRO with enough metadata for both inventory and preparation.
fn nro(title: &str, version: &str) -> Vec<u8> {
    let mut bytes = vec![0; 256 + 56 + homebrew::CONTROL_LEN];
    bytes[16..20].copy_from_slice(b"NRO0");
    bytes[24..28].copy_from_slice(&256u32.to_le_bytes());
    let asset = &mut bytes[256..];
    asset[..4].copy_from_slice(b"ASET");
    asset[24..32].copy_from_slice(&56u64.to_le_bytes());
    asset[32..40].copy_from_slice(&(homebrew::CONTROL_LEN as u64).to_le_bytes());
    let control = &mut asset[56..];
    control[..title.len()].copy_from_slice(title.as_bytes());
    control[0x3060..0x3060 + version.len()].copy_from_slice(version.as_bytes());
    bytes
}

fn cached_file(name: &str, bytes: &[u8]) -> Result<TempPath> {
    let path = homebrew::cache().join(name);
    let mut file = fs::File::create_new(&path)?;
    let cleanup = TempPath::try_from_path(path)?;
    file.write_all(bytes)?;
    Ok(cleanup)
}

static CATALOG: Mutex<()> = Mutex::new(());

pub(super) struct Fixture {
    pub(super) card: TempDir,
    pub(super) packages: Vec<Package>,
    downloads: Vec<TempPath>,
}

impl Fixture {
    pub(super) fn new(version: &str) -> Result<Self> {
        let card = tempfile::tempdir()?;
        fs::create_dir(card.path().join("switch"))?;
        let mut fixture = Self {
            card,
            packages: vec![],
            downloads: vec![],
        };
        fixture.release(version)?;
        Ok(fixture)
    }

    pub(super) fn release(&mut self, version: &str) -> Result<()> {
        fs::create_dir_all(homebrew::cache())?;
        let mut downloads = vec![];
        let mut records = vec![];
        for (id, title, repo) in [
            ("akira", "Akira", "chiaki-ng/akira-ounce"),
            ("brewstore", "Brewstore", "HerXayah/brewstore"),
        ] {
            let bytes = nro(title, version);
            let sha = format!("{:x}", Sha256::digest(&bytes));
            downloads.push(cached_file(&sha, &bytes)?);
            records.push(json!({
                "name": id, "url": format!("https://github.com/{repo}"),
                "asset": format!("{id}.nro"), "size": bytes.len(), "sha256": sha,
                "version": version, "release_tag": version
            }));
        }
        // Only catalog.json has a fixed name. Each test uses a different release
        // version, so the downloads stay private after the catalog is consumed.

        let packages = {
            let _guard = CATALOG.lock().unwrap();
            let json = serde_json::to_vec(&json!({"packages": records}))?;
            let _catalog = cached_file("catalog.json", &json)?;
            // Force offline_only, including if a fixture disappears mid-test.
            homebrew::offline()?
        };
        assert_eq!(packages.len(), 2);
        self.packages = packages;
        self.downloads = downloads;
        Ok(())
    }

    pub(super) fn add_archive(&mut self) -> Result<()> {
        use zip::{ZipWriter, write::SimpleFileOptions};
        let dir = self.card.path().join("switch/sphaira");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("sphaira.nro"), nro("Sphaira", "1.0.0"))?;
        let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        zip.start_file("nx2/switch/sphaira/sphaira.nro", options)?;
        zip.write_all(&nro("Sphaira", "2.8.4"))?;
        zip.start_file("config/sphaira/example.txt", options)?;
        zip.write_all(self.card.path().file_name().unwrap().as_encoded_bytes())?;
        let bytes = zip.finish()?.into_inner();
        let sha = format!("{:x}", Sha256::digest(&bytes));
        self.downloads.push(cached_file(&sha, &bytes)?);
        let records = json!({"packages":[{
            "name":"sphaira", "url":"https://github.com/NaGaa95/sphaira",
            "asset":"sphaira.zip", "size":bytes.len(),"sha256":sha,
            "version":"2.8.4","release_tag":"2.8.4"
        }]});
        let _guard = CATALOG.lock().unwrap();
        let _catalog = cached_file("catalog.json", &serde_json::to_vec(&records)?)?;
        self.packages.extend(homebrew::offline()?);
        Ok(())
    }

    fn run(&self, drive: Option<Drive>, task: Task) -> Result<Output> {
        library::perform(
            Source::Local(self.card.path().to_owned()),
            drive,
            task,
            &Progress {
                cancel: &Default::default(),
                update: &|_| {},
            },
        )
    }

    pub(super) fn scan(&self) -> Result<(Drive, Vec<Installed>)> {
        let Output::Folder(listing) = self.run(None, Task::Inventory(self.packages.clone()))?
        else {
            bail!("Missing inventory")
        };
        Ok((
            listing.drive,
            listing.installed.context("Missing installed apps")?,
        ))
    }

    pub(super) fn old_apps(&self) -> Result<()> {
        for pkg in &self.packages {
            fs::write(
                self.card.path().join("switch").join(pkg.file()),
                nro(pkg.title, "1.0.0"),
            )?;
        }
        Ok(())
    }
}

#[test]
fn fresh_install_then_update_preserves_path_and_rescans_as_current() -> Result<()> {
    let mut f = Fixture::new("2.0.0")?;
    let (drive, apps) = f.scan()?;
    let pkg = f.packages.iter().find(|p| p.id() == "akira").unwrap();
    assert_eq!(decide(&f.packages, &apps, pkg), Offer::Install);
    let change = Change {
        current: None,
        action: Action::Release(pkg.clone()),
    };
    let install = Task::Manage(vec![change], false, Default::default());
    assert!(matches!(f.run(Some(drive), install)?, Output::Saved(_)));
    let path = f.card.path().join("switch/akira/akira.nro");
    assert_eq!(fs::read(&path)?, nro(pkg.title, &pkg.version));
    let settings = path.with_file_name("settings.ini");
    fs::write(&settings, b"keep")?;
    f.release("2.1.0")?;
    let catalog = &f.packages;
    let updated = catalog.iter().find(|p| p.id() == "akira").unwrap();
    let (drive, apps) = f.scan()?;
    let Offer::Update(target) = decide(catalog, &apps, updated) else {
        bail!("Expected update")
    };
    assert_eq!(target, "/switch/akira/akira.nro");
    let task = updates::plan(catalog, &apps, Some(&target), false).unwrap();
    let Task::Manage(_, _, verified) = task.clone() else {
        unreachable!()
    };
    assert!(matches!(f.run(Some(drive), task)?, Output::Saved(_)));
    assert_eq!(verified.load(Ordering::Acquire), 1);
    assert_eq!(fs::read(&path)?, nro(updated.title, &updated.version));
    assert_eq!(fs::read(settings)?, b"keep");
    let (_, apps) = f.scan()?;
    assert_eq!(decide(catalog, &apps, updated), Offer::Current);
    assert!(updates::plan(catalog, &apps, None, false).is_none());
    Ok(())
}

#[test]
fn update_all_clears_only_verified_prefix_when_second_file_changed() -> Result<()> {
    let f = Fixture::new("3.0.0")?;
    f.old_apps()?;
    let (drive, apps) = f.scan()?;
    let task = updates::plan(&f.packages, &apps, None, true).unwrap();
    let Task::Manage(changes, _, verified) = task.clone() else {
        unreachable!()
    };
    assert_eq!(changes.len(), 2);
    let mut saved = Saved::default();
    for p in &f.packages {
        saved.queue.insert(p.id().into(), p.asset.sha256.clone());
    }
    // Keep metadata and file size identical. Only the content check can detect this.
    let second = f.card.path().join("switch/brewstore.nro");
    let mut external = fs::read(&second)?;
    external[128] ^= 1;
    fs::write(&second, &external)?;
    let err = f.run(Some(drive), task).unwrap_err();
    assert!(format!("{err:#}").contains("checksum"), "{err:#}");
    let count = verified.load(Ordering::Acquire);
    assert_eq!(count, 1);
    assert!(saved.clear_verified_changes(&changes[..count]));
    assert_eq!(saved.queue.len(), 1);
    assert!(saved.queue.contains_key("brewstore"));
    assert_eq!(fs::read(second)?, external);
    let (_, rescanned) = f.scan()?;
    let Task::Manage(retry, _, _) = updates::plan(&f.packages, &rescanned, None, true).unwrap()
    else {
        unreachable!()
    };
    assert_eq!(retry.len(), 1);
    assert_eq!(retry[0].target(), "/switch/brewstore.nro");
    Ok(())
}

#[test]
fn corrupted_second_download_stops_before_first_write() -> Result<()> {
    let f = Fixture::new("4.0.0")?;
    f.old_apps()?;
    let (drive, before) = f.scan()?;
    let task = updates::plan(&f.packages, &before, None, false).unwrap();
    let Task::Manage(changes, _, verified) = task.clone() else {
        unreachable!()
    };
    assert_eq!(changes.len(), 2);
    let Action::Release(second) = &changes[1].action else {
        unreachable!()
    };
    let cached = homebrew::cache().join(&second.asset.sha256);
    assert!(
        f.downloads
            .iter()
            .any(|p| p.as_os_str() == cached.as_os_str())
    );
    fs::write(cached, b"corrupt")?;
    let err = f.run(Some(drive), task).unwrap_err();
    assert!(
        format!("{err:#}").contains("Cached package changed"),
        "{err:#}"
    );
    assert_eq!(verified.load(Ordering::Acquire), 0);
    assert_eq!(f.scan()?.1, before);
    Ok(())
}

#[test]
fn one_click_batch_updates_zip_and_standalone_executables_only() -> Result<()> {
    let mut f = Fixture::new("2.9.1")?;
    f.old_apps()?;
    f.add_archive()?;
    let (drive, apps) = f.scan()?;
    let job = updates::plan(&f.packages, &apps, None, true).context("Expected a mixed batch")?;
    let Task::Manage(ref changes, true, _) = job else {
        bail!("Missing backups")
    };
    assert_eq!(changes.len(), 3);
    f.run(Some(drive), job)?;
    assert!(!f.card.path().join("config/sphaira/example.txt").exists());
    let (_, apps) = f.scan()?;
    assert!(
        apps.iter()
            .all(|a| updates::matching(&f.packages, a).is_some())
    );
    assert!(updates::plan(&f.packages, &apps, None, true).is_none());
    assert!(
        apps.iter()
            .any(|a| a.title == "Sphaira" && a.version == "2.8.4")
    );
    Ok(())
}

#[test]
fn wrong_version_inside_archive_stops_the_entire_batch_before_writing() -> Result<()> {
    let mut f = Fixture::new("2.9.2")?;
    f.old_apps()?;
    f.add_archive()?;
    let pkg = f.packages.iter_mut().find(|p| p.id() == "sphaira").unwrap();
    pkg.version = "2.8.5".into();
    pkg.asset.release_tag = pkg.version.clone();
    let (drive, apps) = f.scan()?;
    let job = updates::plan(&f.packages, &apps, None, true).context("Missing updates")?;
    let error = f.run(Some(drive), job).unwrap_err();
    assert!(
        format!("{error:#}").contains("Unexpected embedded version"),
        "{error:#}"
    );
    assert_eq!(f.scan()?.1, apps);
    Ok(())
}
