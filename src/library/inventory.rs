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
        Fs::Orbit(link) => {
            bytes = link.range(&orbit::path(folder, &e.name)?, offset, len, e.size)?;
            ensure!(bytes.len() == len, "Short Orbit USB read");
        }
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
    let format = image::guess_format(bytes).ok()?;
    if !matches!(format, image::ImageFormat::Jpeg | image::ImageFormat::Png) {
        return None;
    }
    let mut decoder = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(512);
    limits.max_image_height = Some(512);
    limits.max_alloc = Some(4 * 1024 * 1024);
    decoder.limits(limits);
    let img = decoder.decode().ok()?;
    if img.width() != img.height() || img.width() == 0 {
        return None;
    }
    Some(
        img.resize_exact(72, 72, image::imageops::FilterType::Triangle)
            .into_rgba8()
            .into_raw()
            .into(),
    )
}
fn buffered_metadata(
    data: &[u8],
    icon: &mut Option<Arc<[u8]>>,
    load_icon: bool,
) -> Option<(String, String)> {
    let size = data.len() as u64;
    let end = homebrew::image_end(data, size)?;
    let assets = data.get(end as usize..)?;
    let pos = homebrew::control_offset(assets, end, size)? as usize;
    if load_icon {
        let offset = u64::from_le_bytes(assets[8..16].try_into().ok()?);
        let len = u64::from_le_bytes(assets[16..24].try_into().ok()?);
        if offset >= 40
            && (1..=262144).contains(&len)
            && let Some(stop) = offset.checked_add(len)
            && stop <= assets.len() as u64
        {
            *icon = thumbnail(&assets[offset as usize..stop as usize]);
        }
    }
    homebrew::metadata(data.get(pos..pos + homebrew::CONTROL_LEN)?)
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
    let head = match slice(fs, dir, file, 0, 128).await {
        Ok(head) => head,
        Err(err)
            if err
                .downcast_ref::<mtp_rs::Error>()
                .is_some_and(crate::transfer::rejected_range) =>
        {
            let Fs::Remote(s) = fs else { return Err(err) };
            // Some Haze versions advertise partial reads but reject the first range.
            // Read one object for all metadata, with a hard memory limit.
            if file.size > 128 * 1024 * 1024 {
                return Ok(None);
            }
            let mut dl = s
                .download_with_pacing(
                    file.id.context("Missing handle")?,
                    ByteRange::Full,
                    mtp_rs::mtp::DownloadPacing::HeldOpen,
                )
                .await?;
            let mut data = Vec::new();
            while let Some(chunk) = dl.next_chunk().await {
                let chunk = chunk?;
                ensure!(
                    (data.len() + chunk.len()) as u64 <= file.size,
                    "NRO grew during scan"
                );
                data.extend_from_slice(&chunk);
            }
            ensure!(data.len() as u64 == file.size, "Incomplete NRO");
            return Ok(buffered_metadata(&data, icon, load_icon));
        }
        Err(err) => return Err(err),
    };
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
    let mut report = meter(p, "Checking SHA-256", e.size);
    let mut consume = |chunk: &[u8]| -> Result<()> {
        p.check()?;
        ensure!(
            chunk.len() as u64 <= e.size - size,
            "File grew during verification"
        );
        size += chunk.len() as u64;
        hasher.update(chunk);
        report(size);
        Ok(())
    };
    match fs {
        Fs::Orbit(link) => {
            let path = orbit::path(dir, &e.name)?;
            p.check()?;
            (p.update)(format!("Reading {} over Orbit USB-C", units(e.size)));
            let result = link.checksum(&path, e.size, meter(p, "Checking USB SHA-256", e.size))?;
            p.check()?;
            return Ok(result);
        }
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
            let mut dl = crate::transfer::whole(s, e.id.context("Missing handle")?).await?;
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
                if matches!(fs, Fs::Orbit(_)) && e.size > orbit::MAX_NRO_BYTES {
                    apps.push(Installed {
                        checksum: None,
                        icon: None,
                        title: e.name.clone(),
                        version: "Large app · Use a mounted card".into(),
                        size: e.size,
                        path: format!("{path}/{}", e.name),
                    });
                    continue;
                }
                (progress.update)(format!("Scanning {} · {} apps found", e.name, apps.len()));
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
    check_storage(crate::model::Generation::Two)
}
#[cfg(test)]
#[test]
#[ignore = "Read-only original Switch storage scan"]
fn connected_oled_storage() -> Result<()> {
    check_storage(crate::model::Generation::Switch)
}
#[cfg(test)]
fn check_storage(model: crate::model::Generation) -> Result<()> {
    let sources = discover()?
        .into_iter()
        .filter(|s| s.generation() == Some(model))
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
    assert_eq!(
        report.nodes[0].bytes,
        report.categories.values().sum::<u64>()
    );
    println!(
        "Mapped {} remaining {} interrupted {}",
        report.nodes[0].bytes,
        report
            .capacity
            .saturating_sub(report.free)
            .saturating_sub(report.nodes[0].bytes),
        report.interrupted
    );
    for (name, size) in &report.categories {
        println!("category {name} {size}");
    }
    if let Some(paths) = report.findings.get("Unreadable") {
        println!(
            "OunceTube log unreadable: {}",
            paths.iter().any(|p| p.starts_with("switch/ouncetube/log/"))
        );
    }
    for (group, items) in &report.findings {
        println!("{group} · {}", items.len());
    }
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "Read-only Switch 2 speed test and verified settings backup to temporary storage"]
fn connected_settings() -> Result<()> {
    check_settings(crate::model::Generation::Two)
}
#[cfg(test)]
#[test]
#[ignore = "Original Switch read-only settings backup and restore preview"]
fn connected_oled_settings() -> Result<()> {
    check_settings(crate::model::Generation::Switch)
}
#[cfg(test)]
fn check_settings(model: crate::model::Generation) -> Result<()> {
    let devices = discover()?
        .into_iter()
        .filter(|s| s.generation() == Some(model))
        .collect::<Vec<_>>();
    ensure!(devices.len() == 1, "Connect one matching console");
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

#[cfg(test)]
#[test]
#[ignore = "Read-only original Switch / OLED USB checks, even with Switch 2 attached"]
fn connected_switch1() -> Result<()> {
    let mut sources = discover()?
        .into_iter()
        .filter(|s| matches!(s,Source::Usb{product,..} if product=="Nintendo Switch"));
    let source = sources.next().context("Open USB File Transfer on Switch")?;
    ensure!(sources.next().is_none(), "Ambiguous Switch");
    let cancel = Cancel::default();
    let p = Progress {
        cancel: &cancel,
        update: &|_| {},
    };
    let Output::Drives(drives) = perform(source.clone(), None, Task::Probe, &p)? else {
        bail!("No drives")
    };
    for d in &drives {
        println!(
            "{} capacity {} free {} writable {}",
            d.title, d.capacity, d.free, d.writable
        );
    }
    let mut cards = drives.into_iter().filter(Drive::is_sd);
    let sd = cards.next().context("Missing SD")?;
    ensure!(cards.next().is_none());
    for task in [
        Task::List(vec![]),
        Task::Inventory(vec![]),
        Task::Storage(storage::Request::Benchmark),
    ] {
        match perform(source.clone(), Some(sd.clone()), task, &p)? {
            Output::Folder(f) => println!(
                "{} entries, {:?} apps",
                f.entries.len(),
                f.installed
                    .map(|i| (i.len(), i.iter().filter(|a| !a.version.is_empty()).count()))
            ),
            Output::StorageResult(message) => println!("{message}"),
            _ => bail!("Unexpected hardware response"),
        }
    }
    Ok(())
}

#[test]
fn buffered_nro_bounds() {
    let mut bytes = vec![0; 128 + 40 + homebrew::CONTROL_LEN];
    bytes[16..20].copy_from_slice(b"NRO0");
    bytes[24..28].copy_from_slice(&128u32.to_le_bytes());
    bytes[128..132].copy_from_slice(b"ASET");
    bytes[152..160].copy_from_slice(&40u64.to_le_bytes());
    bytes[160..168].copy_from_slice(&(homebrew::CONTROL_LEN as u64).to_le_bytes());
    bytes[168..172].copy_from_slice(b"Test");
    bytes[136..144].copy_from_slice(&u64::MAX.to_le_bytes());
    bytes[144..152].copy_from_slice(&99u64.to_le_bytes());
    let mut icon = None;
    assert_eq!(
        buffered_metadata(&bytes, &mut icon, true).unwrap().0,
        "Test"
    );
    assert!(icon.is_none());
    bytes.pop();
    assert!(buffered_metadata(&bytes, &mut icon, true).is_none());
}

#[test]
fn app_icon_from_local_inventory_without_catalog() -> Result<()> {
    let mut jpg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut jpg).encode(
        &[34, 121, 235].repeat(16 * 16),
        16,
        16,
        image::ExtendedColorType::Rgb8,
    )?;
    let offset = 40 + jpg.len();
    let mut nro = vec![0; 128 + offset + homebrew::CONTROL_LEN];
    nro[16..20].copy_from_slice(b"NRO0");
    nro[24..28].copy_from_slice(&128u32.to_le_bytes());
    let a = &mut nro[128..];
    a[..4].copy_from_slice(b"ASET");
    a[8..16].copy_from_slice(&40u64.to_le_bytes());
    a[16..24].copy_from_slice(&(jpg.len() as u64).to_le_bytes());
    a[24..32].copy_from_slice(&(offset as u64).to_le_bytes());
    a[32..40].copy_from_slice(&(homebrew::CONTROL_LEN as u64).to_le_bytes());
    a[40..offset].copy_from_slice(&jpg);
    a[offset..offset + 6].copy_from_slice(b"Sample");

    let dir = tempfile::tempdir()?;
    fs::create_dir(dir.path().join("switch"))?;
    fs::write(dir.path().join("switch/Sample.nro"), &nro)?;
    let Output::Folder(list) = perform(
        Source::Local(dir.path().into()),
        None,
        Task::Inventory(vec![]),
        &Progress {
            cancel: &Default::default(),
            update: &|_| {},
        },
    )?
    else {
        bail!("Expected app inventory")
    };
    let apps = list.installed.unwrap();
    let pixels = apps[0].icon.as_ref().unwrap();
    assert_eq!(pixels.len(), 72 * 72 * 4);
    assert!(pixels[2] > 200 && pixels[0] < 50);
    let mut buffered = None;
    buffered_metadata(&nro, &mut buffered, true).unwrap();
    assert_eq!(buffered, apps[0].icon);
    Ok(())
}
