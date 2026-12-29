//! Explicitly confirmed companion installation. New installs use the historic
//! storage location. A Link-only card keeps its existing tile and support files.
use super::*;
use crate::{companion, homebrew::Installed, model::Generation};

// Only this offline Switch 2 preview is superseded by the unified helper.
// A same-named theme tool or another build stays installed.
const THEME_BYTES: u64 = 8_717_360;
const THEME_SHA256: &str = "e84fb6c2a68eb47dd3fee37d297ff3a42634888e21ed2945e50343329b857316";
fn includes_preview(model: Generation, version: &semver::Version) -> bool {
    model == Generation::Two && *version >= semver::Version::new(0, 7, 0)
}

pub(super) async fn manual(
    fs: Fs<'_>,
    drive: &Drive,
    file: &Path,
    progress: &Progress<'_>,
) -> Result<Output> {
    let name = file
        .file_stem()
        .and_then(|n| n.to_str())
        .context("Missing name")?;
    let Some(folder) = companion::manual(file, drive)? else {
        return add(fs, drive, file, name, progress).await;
    };
    // Manual Add NRO promises to create new files only. It must never create
    // an extra helper tile or silently opt the user into an upgrade.
    for path in [companion::DESTINATION, companion::LEGACY, companion::THEMES] {
        ensure!(
            existing(&fs, path, progress).await?.is_none(),
            "Orbit is already installed. Choose Install or update Orbit to review a backed-up upgrade."
        );
    }
    add(fs, drive, file, folder, progress).await
}

async fn add(
    fs: Fs<'_>,
    drive: &Drive,
    file: &Path,
    app: &str,
    progress: &Progress<'_>,
) -> Result<Output> {
    ensure!(drive.writable, "Read-only storage");
    ensure!(allowed_name(app), "Invalid app name");
    let data = Upload::homebrew(file)?;
    if drive.free > 0 {
        data.check_space(drive.free)?;
    }
    if app == companion::DIRECTORY || app == "OrbitLink" {
        // A stopped USB install can leave an empty folder. Preserve support
        // files and retry only if no other executable occupies that folder.
        let mut root = manage::app_root(&fs);
        let parent = resolve(&fs, &root).await?;
        if list(&fs, &parent)
            .await?
            .iter()
            .any(|e| e.folder && e.name == app)
        {
            root.push(app.into());
            let dir = resolve(&fs, &root).await?;
            ensure!(
                !list(&fs, &dir).await?.iter().any(Entry::is_app),
                "App folder changed. Review the existing NRO."
            );
            let name = format!("{app}.nro");
            match fs {
                Fs::Orbit(_) => bail!("{}", orbit::UNSUPPORTED),
                Fs::Local(_) => data.write_new(&dir.local.join(&name), progress)?,
                Fs::Remote(storage) => {
                    upload_new(storage, dir.parent, &name, data, progress).await?
                }
            }
            return Ok(Output::Saved(format!("Verified /switch/{app}/{name}")));
        }
    }
    match fs {
        Fs::Orbit(_) => bail!("{}", orbit::UNSUPPORTED),
        Fs::Remote(s) => add_app(s, app, data, progress).await?,
        Fs::Local(root) => {
            let dir = local_folder(root, &manage::app_root(&fs))?.join(app);
            ensure!(
                !dir.with_extension("nro").try_exists()?,
                "Homebrew already exists"
            );
            fs::create_dir(&dir).context("Create a new app directory. Existing apps are kept.")?;
            if let Err(error) = data.write_new(&dir.join(format!("{app}.nro")), progress) {
                // This call created the directory. Remove it only if it is still empty.
                let _ = fs::remove_dir(&dir);
                return Err(error);
            }
        }
    }
    Ok(Output::Saved(format!("Verified /switch/{app}/{app}.nro")))
}

async fn existing(fs: &Fs<'_>, path: &str, progress: &Progress<'_>) -> Result<Option<Installed>> {
    let (sub, name) = path
        .strip_prefix("/switch/")
        .and_then(|s| s.split_once('/'))
        .context("Invalid companion path")?;
    let mut root = manage::app_root(fs);
    let entries = list(fs, &resolve(fs, &root).await?).await?;
    ensure!(
        !entries.iter().any(|e| e.name.eq_ignore_ascii_case(name)),
        "Found /switch/{name}. Review this standalone copy before installing Orbit."
    );
    let mut matches = entries.iter().filter(|e| e.name.eq_ignore_ascii_case(sub));
    let Some(dir) = matches.next() else {
        return Ok(None);
    };
    ensure!(
        dir.folder && dir.name == sub && matches.next().is_none(),
        "Ambiguous Orbit folder. Review /switch/{sub} first."
    );
    root.push(sub.into());
    let dir = resolve(fs, &root).await?;
    let entries = list(fs, &dir).await?;
    let mut matches = entries.iter().filter(|e| e.name.eq_ignore_ascii_case(name));
    let Some(file) = matches.next() else {
        if path == companion::THEMES {
            return Ok(None);
        }
        ensure!(
            !entries.iter().any(Entry::is_app),
            "Review the other app in /switch/{sub} before installing."
        );
        return Ok(None);
    };
    ensure!(
        !file.folder && file.name == name && matches.next().is_none(),
        "Ambiguous Orbit file. Review {path} first."
    );
    if path == companion::THEMES && file.size != THEME_BYTES {
        return Ok(None);
    }
    let (title, version) = inventory::inspect(fs, &dir, file)
        .await?
        .unwrap_or_default();
    if path == companion::THEMES {
        if title != "Orbit Themes" || version != "0.1.0" {
            return Ok(None);
        }
    } else {
        ensure!(
            matches!(
                title.as_str(),
                "Orbit"
                    | "Orbit Storage"
                    | "Orbit Link"
                    | "Orbit Link - Switch 1"
                    | "Orbit Link - Switch 2"
            ),
            "Unexpected application at {path}. No changes made."
        );
    }
    let checksum = inventory::checksum(fs, &dir, file, progress).await?;
    if path == companion::THEMES && checksum != THEME_SHA256 {
        return Ok(None);
    }
    Ok(Some(Installed {
        path: path.into(),
        version,
        title,
        size: file.size,
        icon: None,
        checksum: Some(checksum),
    }))
}

// Only called after the combined NRO has been verified and the user approved
// consolidation. Work on the executable alone. In particular the integrated
// preview still reads /switch/OrbitThemes/Preview.bmp from its original folder.
async fn archive(
    fs: &Fs<'_>,
    drive: &Drive,
    model: Generation,
    app: Installed,
    backups: &Path,
    progress: &Progress<'_>,
) -> Result<String> {
    let (folder, name) = match app.path.as_str() {
        companion::LEGACY if app.title == format!("Orbit Link - Switch {}", model.index() + 1) => {
            ("OrbitLink", "OrbitLink.nro")
        }
        companion::THEMES
            if model == Generation::Two && app.checksum.as_deref() == Some(THEME_SHA256) =>
        {
            ("OrbitThemes", "OrbitThemes.nro")
        }
        _ => bail!(
            "Could not confirm the model or application at {}. Review it manually.",
            app.path
        ),
    };
    let archive = format!("{name}.bak");
    let mut path = manage::app_root(fs);
    path.push(folder.into());
    let dir = resolve(fs, &path).await?;
    ensure!(
        !list(fs, &dir)
            .await?
            .iter()
            .any(|e| e.name.eq_ignore_ascii_case(&archive)),
        "A previous {archive} exists. Move it to a safe location before retrying."
    );
    if let Fs::Local(_) = fs {
        ensure!(
            dir.local
                .join(&archive)
                .symlink_metadata()
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
            "Review the existing {archive} before retrying."
        );
    }
    let expected = app.checksum.clone().context("Missing original checksum")?;
    let change = manage::Change {
        current: Some(app),
        action: manage::Action::Backup,
    };
    manage::run(fs, drive, &[change], backups, &Default::default(), progress).await?;
    // Re-resolve after the backup. Do not rely on an MTP handle acquired before it.
    let dir = resolve(fs, &path).await?;
    let entries = list(fs, &dir).await?;
    let mut files = entries.iter().filter(|e| e.name.eq_ignore_ascii_case(name));
    let old = files
        .next()
        .context("App changed. Rescan before consolidating.")?;
    ensure!(
        files.next().is_none()
            && old.name == name
            && inventory::checksum(fs, &dir, old, progress).await? == expected,
        "{name} changed since backup. Review the app before retrying."
    );
    progress.check()?;
    manage::rename(fs, &dir, old, &archive).await?;
    let entries = list(fs, &dir).await?;
    let archived = entries
        .iter()
        .find(|e| e.name == archive && !e.folder)
        .with_context(|| format!("Check /switch/{folder} and Homebrew Backups before retrying."))?;
    ensure!(
        !entries.iter().any(|e| e.name.eq_ignore_ascii_case(name))
            && inventory::checksum(fs, &dir, archived, progress).await? == expected,
        "Check {archive} against Homebrew Backups."
    );
    Ok(archive)
}

pub(super) async fn install(
    fs: Fs<'_>,
    drive: &Drive,
    model: Generation,
    can_rename: bool,
    file: &Path,
    backups: &Path,
    progress: &Progress<'_>,
) -> Result<Output> {
    ensure!(
        companion::target(drive, model) == Some(model),
        "Choose the writable microSD for {}.",
        model.title()
    );
    let version = companion::validate(file, model)?;
    let current = existing(&fs, companion::DESTINATION, progress).await?;
    let legacy = existing(&fs, companion::LEGACY, progress).await?;
    let themes = if includes_preview(model, &version) {
        existing(&fs, companion::THEMES, progress).await?
    } else {
        None
    };
    let mut copies = current.into_iter().chain(legacy);
    let mut result = if let Some(app) = copies.next() {
        let mut status = format!("Verified Orbit {version} at {}.", app.path);
        if app.checksum.as_ref() != Some(&manage::digest(file)?) {
            ensure!(
                can_rename,
                "This USB service cannot safely replace Orbit. Update using a card reader."
            );
            ensure!(
                semver::Version::parse(&app.version).is_ok_and(|v| v <= version),
                "Installed Orbit has a newer or unknown version. Review {} before replacing it.",
                app.path
            );
            let change = manage::Change {
                current: Some(app),
                action: manage::Action::Replace(file.into()),
            };
            manage::run(
                &fs,
                drive,
                &[change],
                backups,
                &Default::default(),
                progress,
            )
            .await?;
            status.push_str(" Previous NRO saved in Homebrew Backups.");
        }
        status
    } else {
        add(fs, drive, file, companion::DIRECTORY, progress).await?;
        format!("Verified Orbit {version} at {}.", companion::DESTINATION)
    };
    for old in copies.chain(themes) {
        ensure!(
            can_rename,
            "{result} {} is still installed. Use a card reader to consolidate the copies.",
            old.path
        );
        let path = old.path.clone();
        let name = archive(&fs, drive, model, old, backups, progress)
            .await
            .with_context(|| {
                format!("{result} Check the archive for {path} and Homebrew Backups.")
            })?;
        result.push_str(&format!(" Backed up and renamed to {name}."));
    }
    Ok(Output::Saved(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mtp_rs::virtual_device::{VirtualDeviceConfig, VirtualStorageConfig};

    fn nro(title: &str, publisher: &str, version: &str) -> Vec<u8> {
        let len = crate::homebrew::CONTROL_LEN;
        let mut b = vec![0; 128 + 40 + len];
        b[16..20].copy_from_slice(b"NRO0");
        b[24..28].copy_from_slice(&128u32.to_le_bytes());
        b[128..132].copy_from_slice(b"ASET");
        b[152..160].copy_from_slice(&40u64.to_le_bytes());
        b[160..168].copy_from_slice(&(len as u64).to_le_bytes());
        let ctl = &mut b[168..];
        for (index, text) in [(0, title), (512, publisher), (0x3060, version)] {
            ctl[index..index + text.len()].copy_from_slice(text.as_bytes());
        }
        b
    }
    fn drive(model: Generation) -> Drive {
        Drive {
            source: Source::Usb {
                location: 42,
                product: model.title().into(),
                pid: 0x201d,
            },
            title: "microSD".into(),
            id: 1,
            capacity: 1 << 29,
            free: 1 << 28,
            writable: true,
        }
    }
    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }
    #[test]
    fn rejects_wrong_models_even_after_rename() -> Result<()> {
        let host = tempfile::tempdir()?;
        let file = host.path().join("Orbit-Switch2.nro");
        fs::write(&file, nro("Orbit", "Orbit - Switch 1", "0.6.0"))?;
        let two = drive(Generation::Two);
        assert!(crate::companion::validate(&file, Generation::Two).is_err());
        assert!(crate::companion::manual(&file, &two).is_err());
        let renamed = host.path().join("renamed.nro");
        fs::rename(&file, &renamed)?;
        assert!(crate::companion::manual(&renamed, &two).is_err());
        assert_eq!(
            crate::companion::manual(&renamed, &drive(Generation::Switch))?,
            Some(companion::DIRECTORY)
        );
        Ok(())
    }
    #[test]
    fn local_updates_reuse_one_tile_and_keep_backups() -> Result<()> {
        for path in [companion::LEGACY, companion::DESTINATION] {
            let sd = tempfile::tempdir()?;
            let host = tempfile::tempdir()?;
            let mut d = drive(Generation::Switch);
            d.source = Source::Local(sd.path().into());
            let backup = host.path().join("backup");
            let file = host.path().join(companion::filename(Generation::Switch));
            let new = nro("Orbit", "Orbit - Switch 1", "0.6.0");
            let old = nro(
                if path == companion::LEGACY {
                    "Orbit Link - Switch 1"
                } else {
                    "Orbit Storage"
                },
                "Orbit",
                "0.2.0",
            );
            let dst = sd.path().join(&path[1..]);
            fs::create_dir_all(dst.parent().unwrap())?;
            fs::write(&file, &new)?;
            fs::write(&dst, &old)?;
            let p = Progress {
                cancel: &Cancel::default(),
                update: &|_| {},
            };
            assert!(
                runtime()
                    .block_on(manual(Fs::Local(sd.path()), &d, &file, &p))
                    .is_err()
            );
            assert_eq!(fs::read(&dst)?, old);
            for _ in 0..2 {
                runtime().block_on(install(
                    Fs::Local(sd.path()),
                    &d,
                    Generation::Switch,
                    true,
                    &file,
                    &backup,
                    &p,
                ))?;
                assert_eq!(fs::read(&dst)?, new);
                assert_eq!(fs::read_dir(sd.path().join("switch"))?.count(), 1);
            }
            let history = manage::history(&backup)?;
            assert_eq!(history.len(), 1);
            assert_eq!(fs::read(&history[0].file)?, old);
            assert_eq!(history[0].path, path);
        }
        Ok(())
    }
    #[test]
    fn archives_only_a_verified_secondary_link_and_preserves_both_originals() -> Result<()> {
        let sd = tempfile::tempdir()?;
        let host = tempfile::tempdir()?;
        let d = drive(Generation::Two);
        let file = host.path().join(companion::filename(Generation::Two));
        let backup = host.path().join("backup");
        fs::write(&file, nro("Orbit", "Orbit - Switch 2", "0.6.0"))?;
        let dst = sd.path().join(&companion::DESTINATION[1..]);
        let legacy = sd.path().join(&companion::LEGACY[1..]);
        fs::create_dir_all(dst.parent().unwrap())?;
        fs::create_dir_all(legacy.parent().unwrap())?;
        let original = nro("Orbit Link - Switch 2", "Orbit", "0.2.1");
        fs::write(&legacy, &original)?;
        let p = Progress {
            cancel: &Cancel::default(),
            update: &|_| {},
        };
        let attempt = |rename| {
            runtime().block_on(install(
                Fs::Local(sd.path()),
                &d,
                Generation::Two,
                rename,
                &file,
                &backup,
                &p,
            ))
        };
        for (title, version, rename) in [
            ("Unrelated", "0.1.0", true),
            ("Orbit", "1.2.3", true),
            ("Orbit", "0.5.1", false),
        ] {
            let before = nro(title, "Orbit", version);
            fs::write(&dst, &before)?;
            assert!(attempt(rename).is_err());
            assert_eq!(fs::read(&dst)?, before);
            assert!(!backup.exists());
        }
        let archive = legacy.with_file_name("OrbitLink.nro.bak");
        fs::write(&archive, b"previous backup")?;
        assert!(attempt(true).is_err());
        assert_eq!(fs::read(&legacy)?, original);
        assert_eq!(fs::read(&archive)?, b"previous backup");
        assert_eq!(fs::read(&dst)?, fs::read(&file)?);
        fs::remove_file(&archive)?;
        let foreign = nro("Orbit Link - Switch 1", "Orbit", "0.2.1");
        fs::write(&legacy, &foreign)?;
        assert!(attempt(true).is_err());
        assert_eq!(fs::read(&legacy)?, foreign);
        fs::write(&legacy, &original)?;
        attempt(true)?;
        assert!(!legacy.exists());
        assert_eq!(fs::read(&archive)?, original);
        let saved = manage::history(&backup)?;
        assert_eq!(saved.len(), 2);
        let link = saved.iter().find(|s| s.path == companion::LEGACY).unwrap();
        assert_eq!(fs::read(&link.file)?, original);
        attempt(true)?;
        assert_eq!(manage::history(&backup)?.len(), 2);
        Ok(())
    }
    #[test]
    fn retries_an_empty_helper_folder_without_touching_support_files() -> Result<()> {
        let sd = tempfile::tempdir()?;
        let host = tempfile::tempdir()?;
        let mut d = drive(Generation::Two);
        d.source = Source::Local(sd.path().into());
        let file = host.path().join(companion::filename(Generation::Two));
        fs::write(&file, nro("Orbit", "Orbit - Switch 2", "0.6.0"))?;
        let dir = sd.path().join("switch/OrbitStorage");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("notes.txt"), b"keep")?;
        let p = Progress {
            cancel: &Cancel::default(),
            update: &|_| {},
        };
        runtime().block_on(install(
            Fs::Local(sd.path()),
            &d,
            Generation::Two,
            true,
            &file,
            &host.path().join("backup"),
            &p,
        ))?;
        assert_eq!(fs::read(dir.join("notes.txt"))?, b"keep");
        assert_eq!(fs::read(dir.join("OrbitStorage.nro"))?, fs::read(&file)?);
        Ok(())
    }
    #[test]
    fn virtual_usb_installs_and_updates_each_model() -> Result<()> {
        for model in [Generation::Switch, Generation::Two] {
            let sd = tempfile::tempdir()?;
            let host = tempfile::tempdir()?;
            let d = drive(model);
            fs::create_dir(sd.path().join("switch"))?;
            let backup = host.path().join("backup");
            let file = host.path().join(companion::filename(model));
            let author = format!("Orbit - Switch {}", model.index() + 1);
            let p = Progress {
                cancel: &Cancel::default(),
                update: &|_| {},
            };
            runtime().block_on(async {
                let device = MtpDevice::builder()
                    .open_virtual(VirtualDeviceConfig {
                        storages: vec![VirtualStorageConfig {
                            description: "microSD".into(),
                            capacity: d.capacity,
                            read_only: false,
                            backing_dir: sd.path().into(),
                        }],
                        watch_backing_dirs: false,
                        ..Default::default()
                    })
                    .await?;
                let stores = device.storages().await?;
                for version in ["0.6.0", "0.6.1"] {
                    let new = nro("Orbit", &author, version);
                    fs::write(&file, &new)?;
                    install(Fs::Remote(&stores[0]), &d, model, true, &file, &backup, &p).await?;
                    assert_eq!(fs::read(sd.path().join(&companion::DESTINATION[1..]))?, new);
                }
                let store = &stores[0];
                let old = nro(
                    &format!("Orbit Link - Switch {}", model.index() + 1),
                    "Orbit",
                    "0.3.0",
                );
                let legacy_file = host.path().join("OrbitLink.nro");
                fs::write(&legacy_file, &old)?;
                add_app(store, "OrbitLink", Upload::homebrew(&legacy_file)?, &p).await?;
                install(Fs::Remote(store), &d, model, true, &file, &backup, &p).await?;
                let legacy = sd.path().join(&companion::LEGACY[1..]);
                assert!(!legacy.exists());
                assert_eq!(fs::read(legacy.with_file_name("OrbitLink.nro.bak"))?, old);
                device.close().await?;
                Ok::<(), anyhow::Error>(())
            })?;
            assert_eq!(manage::history(&backup)?.len(), 2);
        }
        Ok(())
    }
    #[test]
    fn theme_migration_is_limited_to_one_preview_and_a_capable_console() -> Result<()> {
        let known = semver::Version::new(0, 7, 0);
        assert!(includes_preview(Generation::Two, &known));
        assert!(!includes_preview(Generation::Switch, &known));
        assert!(!includes_preview(
            Generation::Two,
            &semver::Version::new(0, 6, 0)
        ));
        let sd = tempfile::tempdir()?;
        let host = tempfile::tempdir()?;
        let d = drive(Generation::Two);
        let file = host.path().join(companion::filename(Generation::Two));
        fs::write(&file, nro("Orbit", "Orbit - Switch 2", "0.7.0"))?;
        let themes = sd.path().join(&companion::THEMES[1..]);
        let preview = themes.with_file_name("Preview.bmp");
        let backup = host.path().join("backup");
        fs::create_dir_all(themes.parent().unwrap())?;
        fs::write(&preview, b"keep the preview")?;
        // Same title, publisher, version and size, different contents.
        let mut other = nro("Orbit Themes", "Orbit", "0.1.0");
        other.resize(THEME_BYTES as usize, 0);
        fs::write(&themes, &other)?;
        let p = Progress {
            cancel: &Cancel::default(),
            update: &|_| {},
        };
        runtime().block_on(install(
            Fs::Local(sd.path()),
            &d,
            Generation::Two,
            true,
            &file,
            &backup,
            &p,
        ))?;
        assert_eq!(fs::read(&themes)?, other);
        assert_eq!(fs::read(&preview)?, b"keep the preview");
        assert!(!themes.with_file_name("OrbitThemes.nro.bak").exists());
        assert!(manage::history(&backup)?.is_empty());
        Ok(())
    }

    #[test]
    #[ignore = "Set ORBIT_COMPANION_FIXTURES to an offline folder containing the three legacy apps and build both unified helpers"]
    fn migrate_three_real_helpers_on_disposable_cards() -> Result<()> {
        let fixtures = PathBuf::from(
            std::env::var_os("ORBIT_COMPANION_FIXTURES").context("Set ORBIT_COMPANION_FIXTURES")?,
        );
        let file = Path::new("target/companions").join(companion::filename(Generation::Two));
        ensure!(
            includes_preview(
                Generation::Two,
                &companion::validate(&file, Generation::Two)?
            ),
            "Build a unified helper with preview support first."
        );
        for usb in [false, true] {
            let sd = tempfile::tempdir()?;
            let host = tempfile::tempdir()?;
            let backup = host.path().join("backups");
            let root = sd.path().join("switch");
            let original = [companion::DESTINATION, companion::LEGACY, companion::THEMES];
            for path in original {
                let rel = path.strip_prefix("/switch/").unwrap();
                let target = root.join(rel);
                fs::create_dir_all(target.parent().unwrap())?;
                fs::copy(fixtures.join(rel), &target)?;
            }
            let preview = root.join("OrbitThemes/Preview.bmp");
            let unrelated = root.join("OrbitThemes/DoNotMove.nro");
            fs::write(&preview, b"preview fixture")?;
            fs::write(&unrelated, b"unrelated application")?;
            let mut d = drive(Generation::Two);
            if !usb {
                d.source = Source::Local(sd.path().into());
            }
            let p = Progress {
                cancel: &Cancel::default(),
                update: &|_| {},
            };
            runtime().block_on(async {
                let device = if usb {
                    Some(
                        MtpDevice::builder()
                            .open_virtual(VirtualDeviceConfig {
                                storages: vec![VirtualStorageConfig {
                                    description: "microSD".into(),
                                    capacity: d.capacity,
                                    read_only: false,
                                    backing_dir: sd.path().into(),
                                }],
                                watch_backing_dirs: false,
                                ..Default::default()
                            })
                            .await?,
                    )
                } else {
                    None
                };
                let stores = if let Some(device) = &device {
                    device.storages().await?
                } else {
                    vec![]
                };
                let fs = if usb {
                    Fs::Remote(&stores[0])
                } else {
                    Fs::Local(sd.path())
                };
                for _ in 0..2 {
                    install(fs, &d, Generation::Two, true, &file, &backup, &p).await?;
                    let history = manage::history(&backup)?;
                    assert_eq!(history.len(), 3);
                    for path in original {
                        let rel = path.strip_prefix("/switch/").unwrap();
                        let expected = manage::digest(&fixtures.join(rel))?;
                        let saved = history
                            .iter()
                            .find(|s| s.path == path)
                            .context("Missing backup")?;
                        assert_eq!(manage::digest(&saved.file)?, expected);
                        if path == companion::DESTINATION {
                            assert_eq!(manage::digest(&root.join(rel))?, manage::digest(&file)?);
                        } else {
                            assert!(!root.join(rel).exists());
                            assert_eq!(manage::digest(&root.join(format!("{rel}.bak")))?, expected);
                        }
                    }
                    assert_eq!(std::fs::read(&preview)?, b"preview fixture");
                    assert_eq!(std::fs::read(&unrelated)?, b"unrelated application");
                }
                drop(stores);
                if let Some(device) = device {
                    device.close().await?;
                }
                Ok::<(), anyhow::Error>(())
            })?;
        }
        Ok(())
    }
}
