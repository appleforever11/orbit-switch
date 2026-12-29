//! Single NRO actions and the verified file swap shared with package transactions.
use super::*;
use crate::homebrew::{Installed, Package};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone)]
pub enum Action {
    Release(Package),
    Verified(Package, Arc<tempfile::NamedTempFile>),
    Backup,
    Remove,
    Restore(Snapshot),
    Replace(PathBuf),
}
#[derive(Debug, Clone)]
pub struct Change {
    pub current: Option<Installed>,
    pub action: Action,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Snapshot {
    pub path: String,
    pub version: String,
    pub digest: String,
    pub date: u64,
    #[serde(skip)]
    pub file: PathBuf,
}
pub fn vault() -> PathBuf {
    crate::config().with_file_name("Homebrew Backups")
}
pub fn history(base: &Path) -> Result<Vec<Snapshot>> {
    if !base.try_exists()? {
        return Ok(vec![]);
    }
    let mut items = vec![];
    for dir in fs::read_dir(base)? {
        let dir = dir?;
        if !dir.file_type()?.is_dir() {
            continue;
        }
        let manifest = dir.path().join("backup.json");
        if !manifest.try_exists()? {
            continue;
        }
        let mut item: Snapshot = serde_json::from_reader(fs::File::open(manifest)?.take(16384))?;
        item.file = dir.path().join("original.nro");
        items.push(item);
    }
    items.sort_by_key(|i| std::cmp::Reverse(i.date));
    Ok(items)
}
pub(crate) fn digest(path: &Path) -> Result<String> {
    ensure!(path.symlink_metadata()?.is_file(), "Missing backup file");
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}
impl Change {
    pub fn path(&self) -> &str {
        if let Some(app) = &self.current {
            return &app.path;
        }
        if let Action::Restore(s) = &self.action {
            return &s.path;
        }
        ""
    }
    pub fn target(&self) -> String {
        match &self.action {
            Action::Release(p) | Action::Verified(p, _) if self.current.is_none() => {
                p.destination()
            }
            _ => self.path().to_owned(),
        }
    }
    pub fn label(&self) -> String {
        match &self.action {
            Action::Release(p) | Action::Verified(p, _) => {
                format!("{} {} → {}", p.title, p.version, self.target())
            }
            Action::Backup => format!("Back up {}", self.path()),
            Action::Remove => format!("Uninstall {}", self.path()),
            Action::Replace(p) => format!("{} → {}", p.display(), self.path()),
            Action::Restore(s) => format!("Restore {} → {}", s.version, s.path),
        }
    }
}
pub(super) fn app_root(fs: &Fs<'_>) -> Vec<String> {
    if matches!(fs,Fs::Local(p) if p.file_name().is_some_and(|s|s.eq_ignore_ascii_case("switch"))) {
        vec![]
    } else {
        vec!["switch".into()]
    }
}
pub(super) async fn rename(fs: &Fs<'_>, dir: &Folder, e: &Entry, to: &str) -> Result<()> {
    ensure!(
        !list(fs, dir)
            .await?
            .iter()
            .any(|x| x.name.eq_ignore_ascii_case(to)),
        "Destination already exists"
    );
    match fs {
        Fs::Orbit(link) => link.rename(&orbit::path(dir, &e.name)?, &orbit::path(dir, to)?)?,
        Fs::Local(_) => fs::rename(dir.local.join(&e.name), dir.local.join(to))?,
        Fs::Remote(s) => s
            .rename(e.id.context("Missing handle")?, to)
            .await
            .context("USB rename unavailable. Use a mounted card or local copy.")?,
    }
    Ok(())
}
pub(super) async fn remove(fs: &Fs<'_>, dir: &Folder, e: &Entry) -> Result<()> {
    ensure!(!e.folder, "Refusing to remove a folder");
    match fs {
        Fs::Orbit(link) => link.recover(&orbit::path(dir, &e.name)?)?,
        Fs::Local(_) => fs::remove_file(dir.local.join(&e.name))?,
        Fs::Remote(s) => s.delete(e.id.context("Missing handle")?).await?,
    }
    Ok(())
}
async fn backup(
    fs: &Fs<'_>,
    dir: &Folder,
    old: &Entry,
    app: &Installed,
    base: &Path,
    p: &Progress<'_>,
) -> Result<PathBuf> {
    fs::create_dir_all(base)?;
    let tmp = tempfile::Builder::new()
        .prefix("snapshot-")
        .tempdir_in(base)?;
    export(fs, dir, old.clone(), tmp.path().into(), p).await?;
    let file = tmp.path().join("original.nro");
    fs::rename(tmp.path().join(&old.name), &file)?;
    let snap = Snapshot {
        path: app.path.clone(),
        version: app.version.clone(),
        date: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs(),
        digest: digest(&file)?,
        file,
    };
    let mut f = fs::File::create(tmp.path().join("backup.json"))?;
    serde_json::to_writer(&mut f, &snap)?;
    f.sync_all()?;
    Ok(tmp.keep())
}
async fn apply(
    fs: &Fs<'_>,
    change: &Change,
    source: Option<&Path>,
    base: &Path,
    p: &Progress<'_>,
) -> Result<()> {
    let target = change.target();
    let parts: Vec<_> = target
        .strip_prefix("/switch/")
        .context("Invalid destination")?
        .split('/')
        .collect();
    ensure!(
        (1..=2).contains(&parts.len()) && parts.iter().all(|s| allowed_name(s)),
        "Unsafe app path"
    );
    let name = *parts.last().unwrap();
    ensure!(
        name.to_ascii_lowercase().ends_with(".nro"),
        "Expected an NRO"
    );
    let root = app_root(fs);
    let mut dir = resolve(fs, &root).await?;
    if parts.len() == 2 {
        let sub = parts[0];
        if !list(fs, &dir)
            .await?
            .iter()
            .any(|e| e.name.eq_ignore_ascii_case(sub))
        {
            ensure!(
                change.current.is_none() && source.is_some(),
                "App folder changed"
            );
            match fs {
                Fs::Orbit(link) => link.mkdir(&orbit::path(&dir, sub)?)?,
                Fs::Local(_) => fs::create_dir(dir.local.join(sub))?,
                Fs::Remote(s) => {
                    s.create_folder(dir.parent, sub).await?;
                }
            }
        }
        let mut path = root;
        path.push(sub.into());
        dir = resolve(fs, &path).await?;
    }
    let entries = list(fs, &dir).await?;
    let mut same = entries.iter().filter(|e| e.name.eq_ignore_ascii_case(name));
    let old = same.next();
    ensure!(same.next().is_none(), "Ambiguous destination");
    let mut original_hash = None;
    match (&change.current, old) {
        (Some(app), Some(e)) => {
            ensure!(
                !e.folder && e.name == name && e.size == app.size,
                "App changed. Rescan first."
            );
            let (title, version) = inventory::inspect(fs, &dir, e).await?.unwrap_or_default();
            ensure!(
                app.version == version
                    && app.title == if title.is_empty() { &e.name } else { &title }.as_str(),
                "App changed. Rescan first."
            );
            if let Action::Verified(pkg, _) = &change.action {
                ensure!(
                    pkg.matches(app) && (pkg.identity(&title) || !pkg.curated),
                    "Unconfirmed application identity"
                )
            }
            let saved = backup(fs, &dir, e, app, base, p).await?;
            original_hash = Some(digest(&saved.join("original.nro"))?);
            if let Some(checked) = &app.checksum {
                ensure!(
                    Some(checked) == original_hash.as_ref(),
                    "App changed since the last checksum check. Rescan before replacing."
                );
            }
            p.check()?;
            match change.action {
                Action::Backup => return Ok(()),
                Action::Remove => return remove(fs, &dir, e).await,
                _ => {}
            }
        }
        (None, None) => {}
        _ => bail!("Installation changed. Rescan first."),
    }
    let source = source.context("Missing replacement")?;
    let upload = Upload::homebrew(source)?;
    swap(fs, &dir, name, old, original_hash, upload, p).await
}
pub(super) async fn swap(
    fs: &Fs<'_>,
    dir: &Folder,
    name: &str,
    old: Option<&Entry>,
    original_hash: Option<String>,
    upload: Upload,
    p: &Progress<'_>,
) -> Result<()> {
    p.check()?;
    if let Fs::Orbit(link) = fs {
        return orbit::swap(link, dir, name, old, original_hash, upload, p);
    }
    if let Fs::Local(_) = fs {
        let dst = dir.local.join(name);
        if old.is_none() {
            return upload.write_new(&dst, p);
        }
        let stage = tempfile::tempdir_in(&dir.local)?;
        let file = stage.path().join("verified");
        upload.write_new(&file, p)?;
        p.check()?;
        ensure!(
            Some(digest(&dst)?) == original_hash,
            "Original changed during verification"
        );
        fs::rename(file, dst)?;
        return Ok(());
    }
    let Fs::Remote(storage) = fs else {
        unreachable!()
    };
    if old.is_none() {
        return upload_new(storage, dir.parent, name, upload, p).await;
    }
    let token = getrandom::u64().map_err(|_| anyhow::anyhow!("Could not create staging name"))?;
    let stage = format!("orbit-{token:x}.part");
    let previous = format!("orbit-{token:x}.old");
    upload_new(storage, dir.parent, &stage, upload, p).await?;
    let fresh = list(fs, dir).await?;
    let staged = fresh
        .iter()
        .find(|e| e.name == stage && !e.folder)
        .context("Staged copy unavailable")?;
    let original = old.unwrap();
    ensure!(
        fresh
            .iter()
            .any(|e| e.id == original.id && e.name == name && e.size == original.size),
        "Original changed during verification"
    );
    if let Err(err) = p.check() {
        let _ = remove(fs, dir, staged).await;
        return Err(err);
    }
    if let Err(err) = rename(fs, dir, original, &previous).await {
        let _ = remove(fs, dir, staged).await;
        return Err(err);
    }
    // Finish the swap even if Stop was pressed after the original moved.
    let saved = Entry {
        name: previous.clone(),
        ..original.clone()
    };
    if let Err(err) = rename(fs, dir, staged, name).await {
        rename(fs, dir, &saved, name).await.with_context(|| {
            format!("Restore from Homebrew Backups. Original retained as {previous}")
        })?;
        let _ = remove(fs, dir, staged).await;
        return Err(err.context("Original restored"));
    }
    let final_list = list(fs, dir).await?;
    ensure!(
        final_list
            .iter()
            .any(|e| e.name == name && e.size == staged.size)
            && final_list
                .iter()
                .any(|e| e.name == previous && e.id == saved.id),
        "Check the destination. Backup retained."
    );
    remove(fs, dir, &saved)
        .await
        .context("Updated. Could not remove previous staging file")
}
// Fetch and validate before claiming a USB session. A slow network cannot block Finder.
pub(super) async fn prepare(changes: &mut [Change], p: &Progress<'_>) -> Result<()> {
    let count = changes.len();
    for (i, c) in changes.iter_mut().enumerate() {
        p.check()?;
        if let Action::Release(pkg) = &c.action {
            let update =
                |s: String| (p.update)(format!("{} of {count} · {} · {s}", i + 1, pkg.title));
            let part = Progress {
                cancel: p.cancel,
                update: &update,
            };
            (p.update)(format!("Checking {}", pkg.title));
            let file = pkg
                .download(&part)
                .with_context(|| format!("Could not download {}", pkg.title))?;
            let temp = Fs::Local(file.path().parent().unwrap());
            let entry = Entry {
                name: file.path().file_name().unwrap().to_string_lossy().into(),
                id: None,
                size: file.as_file().metadata()?.len(),
                folder: false,
            };
            let dir = resolve(&temp, &[]).await?;
            let (title, version) = inventory::inspect(&temp, &dir, &entry)
                .await?
                .context("Missing NRO metadata")?;
            if !pkg.curated {
                // The community project, asset name and archive member are pinned.
                // An update additionally has to identify the existing app by embedded title.
                if let Some(old) = &c.current {
                    ensure!(
                        !title.is_empty() && old.title.eq_ignore_ascii_case(&title),
                        "Installed app and download have different identities"
                    );
                }
            } else {
                ensure!(pkg.identity(&title), "Wrong application in download");
            }
            // A package tag alone cannot identify the file inside a ZIP.
            // Validate the executable before touching the destination.
            if (pkg.curated || c.current.as_ref().is_some_and(|app| pkg.newer(app)))
                && semver::Version::parse(pkg.version.trim_start_matches('v'))
                    .is_ok_and(|v| v.pre.is_empty())
            {
                ensure!(
                    version.trim_start_matches('v') == pkg.version.trim_start_matches('v'),
                    "Unexpected embedded version"
                )
            }
            let mut checked = pkg.clone();
            checked.recall_archive();
            c.action = Action::Verified(checked, Arc::new(file));
        }
    }
    Ok(())
}
// Only an uninterrupted prefix of a batch can be verified. Keep it even if a later
// item fails or MTP reports an error while closing the session.
pub type VerifiedCount = Arc<std::sync::atomic::AtomicUsize>;
async fn verify_final(fs: &Fs<'_>, target: &str, expected: &str, p: &Progress<'_>) -> Result<()> {
    let mut path = app_root(fs);
    let rel = target.strip_prefix("/switch/").context("Invalid target")?;
    let name = if let Some((folder, file)) = rel.split_once('/') {
        path.push(folder.into());
        file
    } else {
        rel
    };
    let dir = resolve(fs, &path).await?;
    let current = list(fs, &dir)
        .await?
        .into_iter()
        .find(|e| e.name == name && !e.folder)
        .context("Final NRO missing")?;
    let actual = inventory::checksum(fs, &dir, &current, p).await?;
    ensure!(
        actual == expected,
        "Final SHA-256 mismatch. Inspect the destination before using this app."
    );
    Ok(())
}
pub(super) async fn run(
    fs: &Fs<'_>,
    drive: &Drive,
    changes: &[Change],
    base: &Path,
    verified: &VerifiedCount,
    p: &Progress<'_>,
) -> Result<Output> {
    ensure!(!changes.is_empty(), "Nothing selected");
    let mut staged = vec![];
    let mut total = 0u64;
    for c in changes {
        p.check()?;
        ensure!(
            drive.writable || matches!(c.action, Action::Backup),
            "Read-only storage"
        );
        let source = match &c.action {
            Action::Release(_) => bail!("Unverified download"),
            Action::Verified(_, file) => Some(file.path().to_owned()),
            Action::Restore(s) => {
                ensure!(
                    s.path == c.target() && digest(&s.file)? == s.digest,
                    "Backup has changed"
                );
                Some(s.file.clone())
            }
            Action::Replace(path) => Some(path.clone()),
            _ => None,
        };
        if let Some(path) = &source {
            Upload::homebrew(path)?;
            if matches!(c.action, Action::Replace(_) | Action::Restore(_)) {
                // The manual replacement and restore paths can also carry an Orbit NRO.
                crate::companion::manual(path, drive)?;
            }
            total = total
                .checked_add(path.metadata()?.len())
                .context("Size overflow")?;
        }
        let expected = source.as_deref().map(digest).transpose()?;
        if let Action::Verified(pkg, _) = &c.action
            && let Some(sha) = &pkg.executable_sha256
        {
            ensure!(
                expected.as_ref() == Some(sha),
                "Staged executable differs from the release"
            );
        }
        staged.push((source, expected));
    }
    ensure!(
        drive.free == 0 || drive.free >= total,
        "Insufficient space to stage {}",
        units(total)
    );
    for (i, (c, (src, expected))) in changes.iter().zip(&staged).enumerate() {
        p.check()?;
        let update = |s: String| {
            (p.update)(format!(
                "{} / {} · {} · {s}",
                i + 1,
                changes.len(),
                c.target()
            ))
        };
        let part = Progress {
            cancel: p.cancel,
            update: &update,
        };
        apply(fs, c, src.as_deref(), base, &part)
            .await
            .with_context(|| {
                format!(
                    "{i} completed. Could not finish {}. Review Backups before retrying.",
                    c.target()
                )
            })?;
        if let Some(expected) = expected {
            verify_final(fs, &c.target(), expected, &part)
                .await
                .with_context(|| format!("Could not verify {} after installation", c.target()))?;
            verified.store(i + 1, Ordering::Release);
            if matches!(c.action, Action::Verified(..))
                && let Some(old) = c.current.as_ref().and_then(|a| a.checksum.as_deref())
            {
                package::refresh_main_receipt(drive, &c.target(), old, &expected)
                    .context("App verified, but Orbit could not update the package receipt")?;
            }
        }
    }
    Ok(Output::Saved(if changes.len() == 1 {
        format!("Done · {}", changes[0].label())
    } else {
        format!("Completed {} homebrew actions", changes.len())
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mtp_rs::virtual_device::{VirtualDeviceConfig, VirtualStorageConfig};
    fn nro(tag: u8) -> Vec<u8> {
        let mut bytes = vec![tag; 256];
        bytes[16..20].copy_from_slice(b"NRO0");
        bytes[24..28].copy_from_slice(&256u32.to_le_bytes());
        bytes
    }
    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }
    async fn cycle(fs: Fs<'_>, mac: &Path) -> Result<()> {
        let flag = Cancel::default();
        let p = Progress {
            cancel: &flag,
            update: &|_| {},
        };
        let base = mac.join("snapshots");
        let root = resolve(&fs, &app_root(&fs)).await?;
        let original = inventory::scan(&fs, root.clone(), &[], &p).await?.remove(0);
        let file = mac.join("test.nro");
        fs::write(&file, nro(2))?;
        let change = Change {
            current: Some(original.clone()),
            action: Action::Replace(file.clone()),
        };
        apply(&fs, &change, Some(&file), &base, &p).await?;
        verify_final(&fs, "/switch/demo.nro", &digest(&file)?, &p).await?;
        assert!(
            verify_final(&fs, "/switch/demo.nro", &"0".repeat(64), &p)
                .await
                .is_err()
        );
        let snap = history(&base)?.remove(0);
        assert_eq!(fs::read(&snap.file)?, nro(1));
        export(
            &fs,
            &root,
            list(&fs, &root).await?.remove(0),
            mac.join("export"),
            &p,
        )
        .await?;
        assert_eq!(fs::read(mac.join("export/demo.nro"))?, nro(2));
        let remove = Change {
            current: Some(original),
            action: Action::Remove,
        };
        apply(&fs, &remove, None, &base, &p).await?;
        assert!(list(&fs, &root).await?.is_empty());
        let restore = Change {
            current: None,
            action: Action::Restore(snap.clone()),
        };
        apply(&fs, &restore, Some(&snap.file), &base, &p).await?;
        assert_eq!(list(&fs, &root).await?.len(), 1);
        Ok(())
    }
    #[test]
    fn replace_backup_remove_restore() -> Result<()> {
        for usb in [false, true] {
            let mac = tempfile::tempdir()?;
            fs::create_dir(mac.path().join("export"))?;
            let sd = tempfile::tempdir()?;
            let root = sd.path().join("switch");
            fs::create_dir(&root)?;
            fs::write(root.join("demo.nro"), nro(1))?;
            runtime().block_on(async {
                if usb {
                    let device = MtpDevice::builder()
                        .open_virtual(VirtualDeviceConfig {
                            storages: vec![VirtualStorageConfig {
                                description: "Switch".into(),
                                capacity: 1 << 29,
                                read_only: false,
                                backing_dir: sd.path().to_owned(),
                            }],
                            watch_backing_dirs: false,
                            ..Default::default()
                        })
                        .await?;
                    let stores = device.storages().await?;
                    cycle(Fs::Remote(&stores[0]), mac.path()).await
                } else {
                    cycle(Fs::Local(&root), mac.path()).await
                }
            })?;
            assert_eq!(fs::read(root.join("demo.nro"))?, nro(1));
        }
        Ok(())
    }
    #[test]
    fn partial_batch_reports_only_verified_items() -> Result<()> {
        let sd = tempfile::tempdir()?;
        let mac = tempfile::tempdir()?;
        let folder = sd.path().join("switch");
        fs::create_dir(&folder)?;
        fs::write(folder.join("demo.nro"), nro(1))?;
        let file = mac.path().join("replacement.nro");
        fs::write(&file, nro(2))?;
        let flag = Cancel::default();
        let p = Progress {
            cancel: &flag,
            update: &|_| {},
        };
        let src = Source::Local(sd.path().into());
        let Output::Folder(f) = perform(src.clone(), None, Task::Inventory(vec![]), &p)? else {
            bail!("No inventory")
        };
        let mut app = f.installed.unwrap().remove(0);
        app.checksum = Some(digest(&folder.join("demo.nro"))?);
        let change = Change {
            current: Some(app),
            action: Action::Replace(file),
        };
        let count = VerifiedCount::default();
        let changes = vec![change.clone(), change];
        assert!(
            runtime()
                .block_on(run(
                    &Fs::Local(sd.path()),
                    &f.drive,
                    &changes,
                    mac.path(),
                    &count,
                    &p
                ))
                .is_err()
        );
        assert_eq!(count.load(Ordering::Acquire), 1);
        assert_eq!(fs::read(folder.join("demo.nro"))?, nro(2));
        Ok(())
    }
    #[test]
    fn interrupted_replacement_keeps_the_original() -> Result<()> {
        let sd = tempfile::tempdir()?;
        let mac = tempfile::tempdir()?;
        let folder = sd.path().join("switch");
        fs::create_dir(&folder)?;
        let original = folder.join("demo.nro");
        fs::write(&original, nro(1))?;
        let file = mac.path().join("new.nro");
        fs::write(&file, nro(2))?;
        let flag = Cancel::default();
        let on_status = |s: String| {
            if s.starts_with("Verifying") {
                flag.store(true, Ordering::Relaxed)
            }
        };
        let p = Progress {
            cancel: &flag,
            update: &on_status,
        };
        let base = mac.path().join("snapshots");
        let card = Fs::Local(sd.path());
        runtime().block_on(async {
            let root = resolve(&card, &app_root(&card)).await?;
            let app = inventory::scan(&card, root, &[], &p).await?.remove(0);
            let change = Change {
                current: Some(app),
                action: Action::Replace(file.clone()),
            };
            assert!(apply(&card, &change, Some(&file), &base, &p).await.is_err());
            Ok::<_, anyhow::Error>(())
        })?;
        assert!(flag.load(Ordering::Relaxed));
        assert_eq!(fs::read(original)?, nro(1));
        assert_eq!(fs::read_dir(&folder)?.count(), 1);
        assert_eq!(fs::read(&history(&base)?[0].file)?, nro(1));
        Ok(())
    }
    #[test]
    #[ignore = "downloads catalog NROs into disposable storage"]
    fn live_community_install() -> Result<()> {
        let sd = tempfile::tempdir()?;
        fs::create_dir(sd.path().join("switch"))?;
        let source = Source::Local(sd.path().into());
        let flag = Cancel::default();
        let p = Progress {
            cancel: &flag,
            update: &|_| {},
        };
        let packages: Vec<_> = crate::homebrew::catalog()?
            .into_iter()
            .filter(|p| {
                matches!(
                    p.title,
                    "Hozon"
                        | "KaiPhotos"
                        | "KaiReader"
                        | "NS2xUSBDirect"
                        | "SDBench NX2"
                        | "ShareBridge"
                        | "Switch 2 Display"
                )
            })
            .collect();
        assert_eq!(packages.len(), 7);
        let mut catalog = packages.clone();
        let mut failures = vec![];
        for pkg in packages {
            let title = pkg.title;
            println!("Checking {title}");
            if title == "SDBench NX2" {
                let archive = sd.path().join("check.zip");
                pkg.save_archive(&archive, &p)?;
                assert_eq!(digest(&archive)?, pkg.asset.sha256);
            }
            let verified = VerifiedCount::default();
            let change = Change {
                current: None,
                action: Action::Release(pkg),
            };
            if let Err(err) = perform(
                source.clone(),
                None,
                Task::Manage(vec![change], false, verified.clone()),
                &p,
            ) {
                failures.push(format!("{title} {err:#}"));
            } else {
                assert_eq!(verified.load(Ordering::Acquire), 1);
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
        for pkg in &mut catalog {
            pkg.recall_archive();
        }
        let Output::Folder(f) =
            perform(source.clone(), None, Task::Inventory(catalog.clone()), &p)?
        else {
            bail!("Missing inventory")
        };
        let apps = f.installed.unwrap();
        assert_eq!(apps.len(), 7);
        let mut changes = vec![];
        for app in apps {
            let pkg = catalog.iter().find(|pkg| pkg.matches(&app)).unwrap();
            assert_eq!(pkg.status(&app), "Up to date", "{}", app.title);
            changes.push(Change {
                current: Some(app),
                action: Action::Release(pkg.clone()),
            });
        }
        let verified = VerifiedCount::default();
        perform(
            source,
            None,
            Task::Manage(changes, false, verified.clone()),
            &p,
        )?;
        assert_eq!(verified.load(Ordering::Acquire), 7);
        Ok(())
    }
    #[test]
    #[ignore = "downloads catalog NROs into disposable storage"]
    fn live_install() -> Result<()> {
        let sd = tempfile::tempdir()?;
        fs::create_dir(sd.path().join("switch"))?;
        let source = Source::Local(sd.path().into());
        let flag = Cancel::default();
        let p = Progress {
            cancel: &flag,
            update: &|_| {},
        };
        let packages: Vec<_> = crate::homebrew::catalog()?
            .into_iter()
            .filter(|p| p.curated)
            .collect();
        assert_eq!(packages.len(), 11);
        let mut existing = vec![];
        let catalog = packages.clone();
        for pkg in packages {
            if matches!(pkg.title, "Akira" | "Brewstore" | "Sphaira" | "SW2Transfer") {
                let name = format!("{}.nro", pkg.title.to_ascii_lowercase());
                let path = sd.path().join("switch").join(&name);
                let mut bytes = vec![0; 256 + 56 + crate::homebrew::CONTROL_LEN];
                bytes[..256].copy_from_slice(&nro(1));
                let asset = &mut bytes[256..];
                asset[..4].copy_from_slice(b"ASET");
                asset[24..32].copy_from_slice(&56u64.to_le_bytes());
                asset[32..40].copy_from_slice(&(crate::homebrew::CONTROL_LEN as u64).to_le_bytes());
                asset[56..56 + pkg.title.len()].copy_from_slice(pkg.title.as_bytes());
                asset[56 + 0x3060..56 + 0x3065].copy_from_slice(b"0.0.1");
                fs::write(path, &bytes)?;
                let app = Installed {
                    path: format!("/switch/{name}"),
                    title: pkg.title.into(),
                    version: "0.0.1".into(),
                    checksum: Some(digest(&sd.path().join("switch").join(&name))?),
                    icon: None,
                    size: bytes.len() as u64,
                };
                assert_eq!(pkg.status(&app), "Update available");
                existing.push(Change {
                    current: Some(app),
                    action: Action::Release(pkg),
                });
                continue;
            }
            println!("Verifying {}", pkg.title);
            let change = Change {
                current: None,
                action: Action::Release(pkg),
            };
            perform(
                source.clone(),
                None,
                Task::Manage(vec![change], false, Default::default()),
                &p,
            )?;
        }
        let versions = existing
            .iter()
            .map(|c| match &c.action {
                Action::Release(pkg) => {
                    (c.target(), pkg.version.trim_start_matches('v').to_owned())
                }
                _ => unreachable!(),
            })
            .collect::<Vec<_>>();
        let verified = VerifiedCount::default();
        perform(
            source.clone(),
            None,
            Task::Manage(existing, false, verified.clone()),
            &p,
        )?;
        assert_eq!(verified.load(Ordering::Acquire), 4);
        let Output::Folder(f) = perform(source, None, Task::Inventory(catalog.clone()), &p)? else {
            bail!("Missing inventory")
        };
        let installed = f.installed.unwrap();
        assert_eq!(installed.len(), 11);
        for app in &installed {
            let pkg = catalog.iter().find(|pkg| pkg.matches(app)).unwrap();
            assert_eq!(pkg.status(app), "Up to date", "{}", app.title);
        }
        for (path, version) in versions {
            assert!(
                installed
                    .iter()
                    .any(|app| app.path == path && app.version == version)
            );
        }
        Ok(())
    }
}
