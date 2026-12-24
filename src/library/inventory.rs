use super::*;
use crate::homebrew::{self, Installed};
use std::io::{Seek, SeekFrom};

pub(super) async fn slice(
    fs: &Fs<'_>,
    folder: &Folder,
    e: &Entry,
    offset: u64,
    len: usize,
) -> Result<Vec<u8>> {
    ensure!(
        offset
            .checked_add(len as u64)
            .is_some_and(|end| end <= e.size),
        "Invalid metadata range"
    );
    let mut bytes = vec![0u8; len];
    match fs {
        Fs::Local(_) => {
            let path = folder.local.join(&e.name);
            ensure!(path.symlink_metadata()?.is_file(), "Not a regular file");
            let mut file = fs::File::open(path)?;
            file.seek(SeekFrom::Start(offset))?;
            file.read_exact(&mut bytes)?;
        }
        Fs::Remote(storage) => {
            let mut dl = storage
                .download(
                    e.id.context("No USB file")?,
                    ByteRange::Range {
                        offset,
                        len: len as u64,
                    },
                )
                .await?;
            let mut count = 0;
            while let Some(chunk) = dl.next_chunk().await {
                let chunk = chunk?;
                ensure!(chunk.len() <= len - count, "Unexpected USB read size");
                bytes[count..count + chunk.len()].copy_from_slice(&chunk);
                count += chunk.len();
            }
            ensure!(count == len, "Short USB read");
        }
    }
    Ok(bytes)
}

pub(super) async fn inspect(
    fs: &Fs<'_>,
    dir: &Folder,
    file: &Entry,
) -> Result<Option<(String, String)>> {
    inspect_with_icon(fs, dir, file, &mut None, false).await
}
fn thumbnail(bytes: &[u8]) -> Option<Arc<[u8]>> {
    use image::{ImageDecoder, codecs::jpeg::JpegDecoder};
    let decoder = JpegDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let (w, h) = decoder.dimensions();
    if w != h || !(1..=512).contains(&w) {
        return None;
    }
    let img = image::DynamicImage::from_decoder(decoder).ok()?;
    Some(
        img.resize_exact(72, 72, image::imageops::FilterType::Triangle)
            .into_rgba8()
            .into_raw()
            .into(),
    )
}
async fn inspect_with_icon(
    fs: &Fs<'_>,
    dir: &Folder,
    file: &Entry,
    icon: &mut Option<Arc<[u8]>>,
    load_icon: bool,
) -> Result<Option<(String, String)>> {
    if file.size < 128 {
        return Ok(None);
    }
    let head = slice(fs, dir, file, 0, 128).await?;
    let Some(end) = homebrew::image_end(&head, file.size) else {
        return Ok(None);
    };
    let asset = slice(fs, dir, file, end, 40).await?;
    let Some(pos) = homebrew::control_offset(&asset, end, file.size) else {
        return Ok(None);
    };
    let control = slice(fs, dir, file, pos, homebrew::CONTROL_LEN).await?;
    if load_icon {
        let offset = u64::from_le_bytes(asset[8..16].try_into()?);
        let len = u64::from_le_bytes(asset[16..24].try_into()?);
        if offset >= 40
            && (1..=262144).contains(&len)
            && let Some(start) = end.checked_add(offset)
            && start.checked_add(len).is_some_and(|n| n <= file.size)
            && let Ok(bytes) = slice(fs, dir, file, start, len as usize).await
        {
            *icon = thumbnail(&bytes);
        }
    }
    Ok(homebrew::metadata(&control))
}

pub(super) async fn checksum(
    fs: &Fs<'_>,
    dir: &Folder,
    e: &Entry,
    p: &Progress<'_>,
) -> Result<String> {
    use sha2::{Digest, Sha256};
    ensure!(!e.folder && allowed_name(&e.name), "Invalid executable");
    let mut hasher = Sha256::new();
    let mut size = 0u64;
    let mut meter = meter(p, "Checking SHA-256", e.size);
    let mut consume = |chunk: &[u8]| -> Result<()> {
        p.check()?;
        ensure!(
            chunk.len() as u64 <= e.size - size,
            "File grew during verification"
        );
        size += chunk.len() as u64;
        hasher.update(chunk);
        meter(size);
        Ok(())
    };
    match fs {
        Fs::Local(_) => {
            let path = dir.local.join(&e.name);
            ensure!(path.symlink_metadata()?.is_file(), "Expected a regular NRO");
            let mut input = fs::File::open(path)?;
            let mut buf = vec![0; CHUNK];
            loop {
                let n = input.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                consume(&buf[..n])?;
            }
        }
        Fs::Remote(s) => {
            let mut dl = s
                .download(e.id.context("Missing handle")?, ByteRange::Full)
                .await?;
            while let Some(bytes) = dl.next_chunk().await {
                if let Err(err) = consume(&bytes?) {
                    let _ = dl.cancel(Duration::from_secs(2)).await;
                    return Err(err);
                }
            }
        }
    }
    ensure!(size == e.size, "Incomplete NRO readback");
    Ok(format!("{:x}", hasher.finalize()))
}
pub(super) async fn scan(
    fs: &Fs<'_>,
    root: Folder,
    catalog: &[homebrew::Package],
    progress: &Progress<'_>,
) -> Result<Vec<Installed>> {
    let mut dirs = vec![(root, "/switch".to_owned())];
    let mut apps = vec![];
    while let Some((dir, path)) = dirs.pop() {
        progress.check()?;
        for e in list(fs, &dir).await? {
            progress.check()?;
            if e.folder && path == "/switch" {
                dirs.push((
                    Folder {
                        local: dir.local.join(&e.name),
                        parent: e.id,
                    },
                    format!("{path}/{}", e.name),
                ));
            } else if !e.folder && e.is_app() {
                (progress.update)(format!("Scanning  ·  {} apps found", apps.len()));
                let mut icon = None;
                let (title, version) = inspect_with_icon(fs, &dir, &e, &mut icon, true)
                    .await?
                    .unwrap_or_default();
                let mut app = Installed {
                    checksum: None,
                    icon,
                    title: if title.is_empty() {
                        e.name.clone()
                    } else {
                        title
                    },
                    version,
                    size: e.size,
                    path: format!("{path}/{}", e.name),
                };
                if catalog.iter().any(|pkg| {
                    pkg.matches(&app)
                        || (pkg.executable_sha256.is_some() && pkg.asset.size == app.size)
                }) {
                    let update = |msg: String| (progress.update)(format!("{} · {msg}", app.title));
                    app.checksum = Some(
                        checksum(
                            fs,
                            &dir,
                            &e,
                            &Progress {
                                cancel: progress.cancel,
                                update: &update,
                            },
                        )
                        .await
                        .with_context(|| format!("Could not verify {}", app.title))?,
                    );
                }
                apps.push(app);
            }
        }
    }
    apps.sort_by_cached_key(|a| a.title.to_lowercase());
    Ok(apps)
}

#[cfg(test)]
#[test]
#[ignore = "Reads only NRO metadata from a single connected Switch 2 microSD"]
fn connected_inventory() -> Result<()> {
    connected_check(vec![])
}
#[cfg(test)]
#[test]
#[ignore = "Reads matching NROs from a connected Switch 2 and requests public catalog metadata"]
fn connected_checksums() -> Result<()> {
    connected_check(homebrew::catalog()?)
}
#[cfg(test)]
fn connected_check(packages: Vec<homebrew::Package>) -> Result<()> {
    let mut sources = discover()?
        .into_iter()
        .filter(|s| matches!(s,Source::Usb{product,..} if product=="Nintendo Switch 2"));
    let src = sources.next().context("Connect a Switch 2")?;
    ensure!(sources.next().is_none(), "Choose a single Switch 2");
    let flag = Cancel::default();
    let p = Progress {
        cancel: &flag,
        update: &|_| {},
    };
    let Output::Drives(drives) = perform(src.clone(), None, Task::Probe, &p)? else {
        bail!("No drives")
    };
    let sd = drives
        .into_iter()
        .find(Drive::is_sd)
        .context("No SD card")?;
    let Output::Folder(f) = perform(src, Some(sd), Task::Inventory(packages.clone()), &p)? else {
        bail!("No scan")
    };
    let items = f.installed.unwrap();
    for item in &items {
        if let Some(pkg) = packages.iter().find(|pkg| pkg.matches(item)) {
            ensure!(item.checksum.is_some(), "Missing checksum");
            println!("{} · {}", pkg.title, pkg.status(item));
        }
    }
    let known = items.iter().filter(|app| !app.version.is_empty()).count();
    println!("Scanned {} NROs, {known} with versions", items.len());
    ensure!(known > 0, "No app metadata detected");
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "Reads the selected Switch 2 card and compares supported archive releases"]
fn connected_diagnostics() -> Result<()> {
    let mut packages = homebrew::catalog()?;
    let cancel = Cancel::default();
    let p = Progress {
        cancel: &cancel,
        update: &|_| {},
    };
    for pkg in packages.iter_mut().filter(|a| a.id() == "ns2xusbdirect") {
        let file = pkg.download(&p)?;
        pkg.executable_sha256 = Some(manage::digest(file.path())?);
    }
    connected_check(packages)?;
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "Read-only storage scan of a single connected Switch 2"]
fn connected_storage() -> Result<()> {
    let sources = discover()?
        .into_iter()
        .filter(|s| matches!(s,Source::Usb{product,..} if product=="Nintendo Switch 2"))
        .collect::<Vec<_>>();
    ensure!(sources.len() == 1, "Connect one console");
    let source = sources[0].clone();
    let cancel = Cancel::default();
    let p = Progress {
        cancel: &cancel,
        update: &|_| {},
    };
    let Output::Drives(drives) = perform(source.clone(), None, Task::Probe, &p)? else {
        bail!("No drives")
    };
    let drive = drives
        .into_iter()
        .find(Drive::is_sd)
        .context("No microSD")?;
    println!(
        "microSD capacity {} free {} writable {}",
        units(drive.capacity),
        units(drive.free),
        drive.writable
    );
    let Output::Storage(_, report) = perform(
        source,
        Some(drive),
        Task::Storage(storage::Request::Scan(
            std::env::var_os("ORBIT_DEEP_SCAN").is_some(),
        )),
        &p,
    )?
    else {
        bail!("Missing report")
    };
    println!(
        "{} files · {} folders · {} skipped",
        report.files, report.folders, report.skipped
    );
    for (group, items) in &report.findings {
        println!("{group} · {}", items.len());
    }
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "Read-only Switch 2 speed test and verified settings backup to temporary storage"]
fn connected_settings() -> Result<()> {
    let devices = discover()?
        .into_iter()
        .filter(|s| matches!(s,Source::Usb{product,..} if product=="Nintendo Switch 2"))
        .collect::<Vec<_>>();
    ensure!(devices.len() == 1, "Connect one Switch 2");
    let source = devices[0].clone();
    let cancel = Cancel::default();
    let p = Progress {
        cancel: &cancel,
        update: &|_| {},
    };
    let Output::Drives(drives) = perform(source.clone(), None, Task::Probe, &p)? else {
        bail!("No drives")
    };
    let drive = drives.into_iter().find(Drive::is_sd).context("No card")?;
    let test = |op| perform(source.clone(), Some(drive.clone()), Task::Storage(op), &p);
    let Output::StorageResult(speed) = test(storage::Request::Benchmark)? else {
        bail!("No speed")
    };
    println!("{speed}");
    let out = tempfile::tempdir()?;
    test(storage::Request::Config(out.path().to_owned()))?;
    let folder = fs::read_dir(out.path())?
        .next()
        .context("Missing backup")??
        .path();
    let Output::Review(plan) = perform(
        source,
        Some(drive),
        Task::Package(package::Job::Settings(folder)),
        &p,
    )?
    else {
        bail!("No restore preview")
    };
    ensure!(
        !plan.rows.is_empty()
            && plan
                .rows
                .iter()
                .all(|r| r.old == r.new && r.locked && !r.selected),
        "Settings mismatch"
    );
    println!(
        "Verified {} files via restore preview without applying changes",
        plan.rows.len()
    );
    Ok(())
}
