//! Queue planning and verified restart. A retry never overwrites an existing file.
use super::*;
#[derive(Debug, Clone, Default)]
pub struct Batch {
    pub path: Vec<String>,
    pub files: Vec<PathBuf>,
    pub pause: Cancel,
    pub retry: bool,
}
struct Item {
    src: PathBuf,
    parent: Vec<String>,
    name: String,
    folder: bool,
    size: u64,
}
fn plan(files: Vec<PathBuf>, dst: &[String], p: &Progress<'_>) -> Result<Vec<Item>> {
    let mut result = vec![];
    let mut pending: Vec<_> = files.into_iter().rev().map(|f| (f, dst.to_vec())).collect();
    let mut seen = std::collections::HashSet::new();
    while let Some((src, parent)) = pending.pop() {
        p.check()?;
        let name = src
            .file_name()
            .and_then(|n| n.to_str())
            .context("Invalid file name")?
            .to_owned();
        ensure!(
            allowed_name(&name) && parent.len() < 128,
            "Unsupported path: {}",
            src.display()
        );
        let mut path = parent.clone();
        path.push(name.clone());
        ensure!(
            seen.insert(path.join("/").to_lowercase()),
            "Duplicate name: {name}"
        );
        let meta = src.symlink_metadata()?;
        ensure!(
            meta.is_dir() || meta.is_file(),
            "Links and special files cannot be sent: {name}"
        );
        if meta.is_dir() {
            let mut entries = fs::read_dir(&src)?
                .map(|e| e.map(|f| f.path()))
                .collect::<std::io::Result<Vec<_>>>()?;
            entries.sort();
            for entry in entries.into_iter().rev() {
                if entry
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                {
                    continue;
                }
                pending.push((entry, path.clone()));
            }
        }
        result.push(Item {
            src,
            parent,
            name,
            folder: meta.is_dir(),
            size: if meta.is_dir() { 0 } else { meta.len() },
        });
    }
    Ok(result)
}
#[cfg(target_os = "macos")]
fn fat32(path: &Path) -> bool {
    std::process::Command::new("/bin/df")
        .arg("-P")
        .arg(path)
        .output()
        .ok()
        .and_then(|out| {
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .nth(1)?
                .split_whitespace()
                .next()
                .map(String::from)
        })
        .filter(|device| device.starts_with("/dev/"))
        .and_then(|dev| {
            std::process::Command::new("/usr/sbin/diskutil")
                .args(["info", "-plist", &dev])
                .output()
                .ok()
        })
        .is_some_and(|out| String::from_utf8_lossy(&out.stdout).contains("<string>msdos</string>"))
}
#[cfg(target_os = "linux")]
fn fat32(path: &Path) -> bool {
    std::process::Command::new("stat")
        .args(["-f", "-c", "%T"])
        .arg(path)
        .output()
        .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).trim() == "msdos")
}
pub(super) async fn send(
    fs: &Fs<'_>,
    drive: &Drive,
    batch: Batch,
    p: &Progress<'_>,
) -> Result<Output> {
    ensure!(drive.writable, "This storage is read-only");
    ensure!(!batch.files.is_empty(), "Choose at least one file");
    let root = resolve(fs, &batch.path).await?;
    let items = plan(batch.files, &batch.path, p)?;
    let existing = list(fs, &root).await?;
    let mut total = 0u64;
    let mut count = 0;
    for item in &items {
        if item.parent == batch.path {
            if !batch.retry {
                ensure!(
                    !existing
                        .iter()
                        .any(|e| e.name.eq_ignore_ascii_case(&item.name)),
                    "Already exists: {}",
                    item.name
                );
            }
            if let Fs::Local(_) = fs
                && item.folder
            {
                ensure!(
                    !root
                        .local
                        .canonicalize()?
                        .starts_with(item.src.canonicalize()?),
                    "Choose a destination outside the folder being sent"
                );
            }
        }
        if !item.folder {
            total = total.checked_add(item.size).context("Invalid total size")?;
            count += 1;
        }
    }
    if let Fs::Local(_) = fs
        && items.iter().any(|i| i.size > u32::MAX as u64)
        && fat32(&root.local)
    {
        bail!(
            "This FAT volume cannot store a single file of 4 GiB or larger. Choose another destination."
        )
    }
    if !batch.retry && drive.free != 0 {
        ensure!(
            total <= drive.free,
            "The selection needs {} and {} is available.",
            units(total),
            units(drive.free)
        );
    }
    let mut done = 0;
    let mut remaining = drive.free;
    for item in &items {
        p.check()?;
        if batch.pause.load(Ordering::Relaxed) {
            (p.update)(format!("Paused · {done} of {count} verified"));
            while batch.pause.load(Ordering::Relaxed) {
                p.check()?;
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        let dir = resolve(fs, &item.parent).await?;
        let name = &item.name;
        let found = if batch.retry {
            list(fs, &dir)
                .await?
                .into_iter()
                .find(|e| e.name.eq_ignore_ascii_case(name))
        } else {
            None
        };
        if item.folder {
            if let Some(e) = found {
                ensure!(e.folder && e.name == *name, "Destination changed: {name}");
                continue;
            }
            match fs {
                Fs::Orbit(_) => bail!("{}", orbit::UNSUPPORTED),
                Fs::Local(_) => fs::create_dir(dir.local.join(name))?,
                Fs::Remote(s) => {
                    s.create_folder(dir.parent, name).await?;
                }
            }
            continue;
        }
        let update = |s: String| (p.update)(format!("{s}\n{} of {count} · {name}", done + 1));
        let part = Progress {
            cancel: p.cancel,
            update: &update,
        };
        ensure!(
            item.src.symlink_metadata()?.is_file() && item.src.metadata()?.len() == item.size,
            "Source changed: {name}"
        );
        let mut src = Upload::open(&item.src)?;
        if let Some(e) = found {
            ensure!(
                !e.folder && e.size == item.size && e.name == *name,
                "Check partial or conflicting copy of {name}. Orbit will not overwrite it."
            );
            let mut verifier = src.verifier(&part)?;
            match fs {
                Fs::Orbit(_) => bail!("{}", orbit::UNSUPPORTED),
                Fs::Local(_) => {
                    let mut input = fs::File::open(dir.local.join(name))?;
                    let mut buf = vec![0; CHUNK];
                    loop {
                        p.check()?;
                        let n = input.read(&mut buf)?;
                        if n == 0 {
                            break;
                        }
                        verifier.compare(&buf[..n])?;
                    }
                }
                Fs::Remote(s) => {
                    let mut input =
                        crate::transfer::whole(s, e.id.context("Missing object")?).await?;
                    while let Some(chunk) = input.next_chunk().await {
                        p.check()?;
                        verifier.compare(&chunk?)?;
                    }
                }
            }
            verifier.finish()?;
        } else {
            ensure!(
                drive.free == 0 || remaining >= item.size,
                "Insufficient space for {name}"
            );
            let result = match fs {
                Fs::Orbit(_) => bail!("{}", orbit::UNSUPPORTED),
                Fs::Local(_) => src.write_new(&dir.local.join(name), &part),
                Fs::Remote(s) => upload_new(s, dir.parent, name, src, &part).await,
            };
            result
                .with_context(|| format!("Could not finish {name}. {done} of {count} verified."))?;
            remaining = remaining.saturating_sub(item.size);
        }
        done += 1;
    }
    Ok(Output::Saved(format!(
        "Sent and verified {done} files · {}",
        units(total)
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restart_nested_queue_and_refuse_different_contents() -> Result<()> {
        let src = tempfile::tempdir()?;
        let dest = tempfile::tempdir()?;
        let folder = src.path().join("send");
        fs::create_dir_all(folder.join("empty"))?;
        fs::write(folder.join("a"), b"abc")?;
        fs::write(folder.join("b"), b"def")?;
        let mut batch = Batch {
            files: vec![folder],
            ..Default::default()
        };
        let stop = Cancel::default();
        let update = |s: String| {
            if s.contains("2 of 2") {
                stop.store(true, Ordering::Relaxed);
            }
        };
        let source = Source::Local(dest.path().into());
        assert!(
            perform(
                source.clone(),
                None,
                Task::Queue(batch.clone()),
                &Progress {
                    cancel: &stop,
                    update: &update
                }
            )
            .is_err()
        );
        assert!(dest.path().join("send/a").exists());
        assert!(!dest.path().join("send/b").exists());
        stop.store(false, Ordering::Relaxed);
        let p = Progress {
            cancel: &stop,
            update: &|_| {},
        };
        batch.retry = true;
        perform(source.clone(), None, Task::Queue(batch.clone()), &p)?;
        assert!(dest.path().join("send/empty").is_dir());
        assert_eq!(fs::read(dest.path().join("send/b"))?, b"def");
        fs::write(dest.path().join("send/a"), b"xyz")?;
        assert!(perform(source, None, Task::Queue(batch), &p).is_err());
        assert_eq!(fs::read(dest.path().join("send/a"))?, b"xyz");
        Ok(())
    }
    #[test]
    fn paused_queue_can_be_stopped() -> Result<()> {
        let src = tempfile::tempdir()?;
        let dest = tempfile::tempdir()?;
        let file = src.path().join("input");
        fs::write(&file, b"input")?;
        let batch = Batch {
            files: vec![file],
            ..Default::default()
        };
        batch.pause.store(true, Ordering::Relaxed);
        let stop = Cancel::default();
        let update = |s: String| {
            if s.starts_with("Paused") {
                stop.store(true, Ordering::Relaxed)
            }
        };
        let result = perform(
            Source::Local(dest.path().into()),
            None,
            Task::Queue(batch),
            &Progress {
                cancel: &stop,
                update: &update,
            },
        );
        assert!(result.is_err() && stop.load(Ordering::Relaxed));
        assert!(!dest.path().join("input").exists());
        Ok(())
    }
}
#[cfg(windows)]
fn fat32(path:&Path)->bool{
 use std::os::windows::ffi::OsStrExt;
 use windows_sys::Win32::Storage::FileSystem::*;
 let path:Vec<u16>=path.as_os_str().encode_wide().chain(Some(0)).collect();
 let mut root=[0;512];let mut name=[0;32];
 unsafe{
 if GetVolumePathNameW(path.as_ptr(),root.as_mut_ptr(),512)==0||GetVolumeInformationW(root.as_ptr(),std::ptr::null_mut(),0,std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null_mut(),name.as_mut_ptr(),32)==0{return true}
 }
 String::from_utf16_lossy(&name).starts_with("FAT")
}
