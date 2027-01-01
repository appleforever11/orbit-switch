//! Native OrbitFS when available, otherwise a per-mount loopback DAV bridge.
#[cfg(all(test, target_os = "macos"))]
use crate::library::Output;
use crate::library::{self, Drive, Progress, Task};
use anyhow::{Context, Result, ensure};
use std::{path::PathBuf, process::Command};
#[cfg(target_os = "macos")]
mod native;
#[cfg(target_os = "macos")]
pub(crate) mod sidebar;
mod webdav;
#[cfg(windows)]
pub const MANAGER: &str = "Explorer";
#[cfg(windows)]
pub const EXPLANATION: &str = "Explorer uses the Windows WebClient service over local WebDAV. Disconnect before switching sources.";
#[cfg(any(windows, target_os = "linux"))]
use webdav::Bridge;
#[cfg(target_os = "macos")]
enum Bridge {
    Native { _server: native::Bridge },
    Dav { _server: webdav::Bridge },
}
#[cfg(target_os = "macos")]
pub const MANAGER: &str = "Finder";
#[cfg(target_os = "macos")]
pub const EXPLANATION: &str = "Finder uses OrbitFS or built-in WebDAV on this Mac. Keep Orbit open and eject before switching connections. Use Orbit for replacements.";
#[cfg(target_os = "linux")]
pub const EXPLANATION: &str =
    "Files uses the local GVfs bridge over USB. Keep Orbit open while copying.";
#[cfg(target_os = "linux")]
pub const MANAGER: &str = "Files";
pub struct Mount {
    pub drive: Drive,
    _bridge: Bridge,
    lease: Option<library::FinderLease>,
    pub(crate) path: PathBuf,
    active: bool,
    #[cfg(target_os = "macos")]
    sidebar: Option<sidebar::Item>,
}
impl Mount {
    #[cfg(test)]
    pub fn new(drive: Drive) -> Result<Self> {
        Self::with_lease(drive, None)
    }
    pub fn with_lease(drive: Drive, lease: Option<library::FinderLease>) -> Result<Self> {
        Self::mount_using(drive, lease, webdav::Bridge::start)
    }
    fn mount_using(
        drive: Drive,
        lease: Option<library::FinderLease>,
        start: impl FnOnce(Drive) -> Result<webdav::Bridge>,
    ) -> Result<Self> {
        ensure!(drive.is_sd(), "Choose the console’s microSD card");
        let lease = match lease {
            Some(active) => Some(active),
            None => library::FinderLease::acquire(&drive.source)?,
        };
        if let library::Source::Orbit(token) = &drive.source {
            crate::dockless::finder_task(token, &drive, Task::List(vec![]))?;
        }
        if lease.is_some() {
            let cancel = Default::default();
            let progress = Progress {
                cancel: &cancel,
                update: &|_| {},
            };
            library::perform(
                drive.source.clone(),
                Some(drive.clone()),
                Task::List(vec![]),
                &progress,
            )?;
        }
        #[cfg(any(windows, target_os = "linux"))]
        let bridge = start(drive.clone())?;
        #[cfg(target_os = "macos")]
        let (bridge, path) = {
            let base = tempfile::Builder::new()
                .prefix("Orbit-microSD-")
                .tempdir()?;
            let label = match &drive.source {
                library::Source::Usb { product, .. } if product.contains("Switch 2") => {
                    "Switch 2 microSD"
                }
                library::Source::Usb { product, .. } if product == "Nintendo Switch" => {
                    "Switch microSD"
                }
                library::Source::Orbit(_) => "Switch 2 microSD",
                _ => "Orbit microSD",
            };
            // getfsstat reports the resolved mount path (e.g. /private/var for /var).
            let path = base.path().canonicalize()?.join(label);
            std::fs::create_dir(&path)?;
            // Never allow TempDir's recursive cleanup to cross a live mount.
            let base = base.keep();
            let flags = if drive.writable {
                "nodev,nosuid,noexec"
            } else {
                "rdonly,nodev,nosuid,noexec"
            };
            let result = (|| -> Result<Bridge> {
                if matches!(drive.source, library::Source::Usb { .. })
                    && objc2::rc::autoreleasepool(|_| crate::finder::status())
                        == crate::finder::Status::Enabled
                {
                    if let Ok(server) = native::Bridge::start(drive.clone()) {
                        let ok = Command::new("/sbin/mount")
                            .args(["-F", "-t", "orbitfs", "-o", flags, &server.url])
                            .arg(&path)
                            .output();
                        if ok.is_ok_and(|o| o.status.success()) || sidebar::present(&path) {
                            return Ok(Bridge::Native { _server: server });
                        }
                    }
                }
                let server = start(drive.clone())?;
                let options = if cfg!(test) {
                    format!("{flags},nobrowse")
                } else {
                    flags.to_owned()
                };
                let output = Command::new("/sbin/mount_webdav")
                    .args(["-S", "-v", label, "-o", &options, &server.url])
                    .arg(&path)
                    .stdin(std::process::Stdio::null())
                    .output()
                    .context("Could not start the built-in macOS WebDAV client")?;
                #[cfg(test)]
                eprintln!(
                    "mount_webdav {:?} {}",
                    output.status.code(),
                    String::from_utf8_lossy(&output.stderr).replace(&server.url, "[local volume]")
                );
                ensure!(
                    output.status.success() && sidebar::present(&path),
                    "Finder could not mount the local WebDAV volume (code {}). Check the connection and try again.",
                    output.status.code().unwrap_or(-1)
                );
                Ok(Bridge::Dav { _server: server })
            })();
            if result.is_err() && !sidebar::present(&path) {
                let _ = std::fs::remove_dir(&path);
                let _ = std::fs::remove_dir(base);
            }
            (result?, path)
        };
        #[cfg(target_os = "linux")]
        let path = {
            let uri = bridge.url.replacen("http://", "dav://", 1);
            let output = Command::new("gio")
                .args(["mount", &uri])
                .stdin(std::process::Stdio::null())
                .output()
                .context("Install gio and the GVfs WebDAV backend")?;
            ensure!(
                output.status.success(),
                "Files could not mount the card. Check your desktop session and install gvfs-backends."
            );
            PathBuf::from(uri)
        };
        #[cfg(windows)]
        let path = {
            let url = bridge.url.trim_start_matches("http://127.0.0.1:");
            let (port, share) = url.split_once('/').context("Invalid mount URL")?;
            let unc = format!(
                r"\\127.0.0.1@{}\DavWWWRoot\{}",
                port,
                share.trim_end_matches('/')
            );
            let output = Command::new("net.exe")
                .args(["use", "*", &unc, "/persistent:no"])
                .output()?;
            ensure!(
                output.status.success(),
                "Explorer mount unavailable. Check Windows WebClient. {}",
                String::from_utf8_lossy(&output.stderr).replace(&unc, "[local drive]")
            );
            let letter = String::from_utf8_lossy(&output.stdout)
                .split_whitespace()
                .find(|s| s.len() == 2 && s.ends_with(':') && s.as_bytes()[0].is_ascii_alphabetic())
                .map(str::to_owned)
                .context("No drive letter returned")?;
            PathBuf::from(format!("{letter}\\"))
        };
        Ok(Self {
            #[cfg(target_os = "macos")]
            sidebar: if matches!(bridge, Bridge::Native { .. }) && !cfg!(test) {
                sidebar::Item::add(&path)
            } else {
                None
            },
            drive,
            _bridge: bridge,
            lease,
            path,
            active: true,
        })
    }
    pub fn show(&self) -> Result<()> {
        #[cfg(target_os = "macos")]
        let status = Command::new("/usr/bin/open").arg(&self.path).status()?;
        #[cfg(target_os = "linux")]
        let status = Command::new("gio").arg("open").arg(&self.path).status()?;
        #[cfg(windows)]
        {
            Command::new("explorer.exe").arg(&self.path).spawn()?;
        }
        #[cfg(unix)]
        ensure!(status.success(), "Could not open {MANAGER}");
        Ok(())
    }
    pub fn unmount(&mut self) -> Result<()> {
        if !self.active {
            return Ok(());
        }
        #[cfg(target_os = "macos")]
        {
            use std::os::unix::fs::MetadataExt;
            let parent = self.path.parent().context("No mount parent")?;
            if self.path.metadata()?.dev() != parent.metadata()?.dev() {
                // FSKit may still be completing a close when the client exits.
                let mut status = Command::new("/sbin/umount")
                    .arg(&self.path)
                    .output()?
                    .status;
                for _ in 0..25 {
                    if status.success() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    status = Command::new("/sbin/umount")
                        .arg(&self.path)
                        .output()?
                        .status;
                }
                ensure!(
                    status.success(),
                    "Close open files on the card and try ejecting again."
                );
            }
            self.sidebar.take();
            let _ = std::fs::remove_dir(&self.path);
            let _ = std::fs::remove_dir(parent);
        }
        #[cfg(target_os = "linux")]
        {
            ensure!(
                Command::new("gio")
                    .args(["mount", "-u"])
                    .arg(&self.path)
                    .output()?
                    .status
                    .success(),
                "Files could not eject the card."
            );
        }
        #[cfg(windows)]
        ensure!(
            Command::new("net.exe")
                .args([
                    "use",
                    self.path.to_string_lossy().trim_end_matches('\\'),
                    "/delete",
                    "/y"
                ])
                .output()?
                .status
                .success(),
            "Close Explorer files and retry ejecting"
        );
        self.active = false;
        self.lease.take();
        Ok(())
    }
}
impl Drop for Mount {
    fn drop(&mut self) {
        let _ = self.unmount();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use library::Source;
    fn local_card(root: &std::path::Path) -> Drive {
        Drive {
            source: Source::Local(root.to_owned()),
            id: 0,
            title: "!SD Card".to_owned(),
            writable: true,
            capacity: fs2::total_space(root).unwrap(),
            free: fs2::available_space(root).unwrap(),
        }
    }
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "Uses the Finder mount service with a temporary large file"]
    fn mounted_large_file() -> Result<()> {
        mounted_copy(128 * 1024 * 1024 + 12345)
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "Uses the Finder mount service and multiple GiB of temporary disk space"]
    fn mounted_past_four_gib() -> Result<()> {
        mounted_copy((1u64 << 32) + 12345)
    }

    #[cfg(target_os = "macos")]
    fn mounted_copy(size: u64) -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mac = tempfile::tempdir()?;
        ensure!(
            fs2::available_space(tmp.path())? > 4 * size,
            "Need space for the mount cache and copies"
        );

        let input = mac.path().join("input.bin");
        crate::transfer::fixture(&input, size)?;
        let mut mount = Mount::new(local_card(tmp.path()))?;
        let name = "Orbit large copy.bin";
        let mut source = std::fs::File::open(&input)?;
        {
            let mut dest = std::fs::File::create_new(mount.path.join(name))
                .context("opening a new file through the Finder mount")?;
            ensure!(
                std::io::copy(&mut source, &mut dest).context("writing to the Finder mount")?
                    == size
            );
            // OrbitFS commits on close. macOS F_FULLFSYNC is for local disks.
            std::io::Write::flush(&mut dest)?;
        }
        mount.unmount()?;
        let output = tmp.path().join(name);
        crate::transfer::check_fixture(&output, size)?;
        ensure!(
            Command::new("/usr/bin/cmp")
                .arg(&input)
                .arg(&output)
                .status()?
                .success()
        );
        Ok(())
    }

    #[test]
    #[ignore = "Uses the logged-in desktop’s filesystem mount service and a temporary fixture"]
    fn mounted_fixture() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let read = "Orbit copy 1.txt";
        let write = "Orbit copy 2.txt";
        std::fs::write(tmp.path().join(read), b"from card")?;
        let mut m = Mount::new(local_card(tmp.path()))?;
        #[cfg(target_os = "macos")]
        {
            ensure!(std::fs::read(m.path.join(read))? == b"from card");
            ensure!(
                sidebar::present(&m.path),
                "Mounted volume missing from kernel mount table"
            );
            ensure!(std::fs::write(m.path.join(read), b"overwrite").is_err());
            ensure!(std::fs::read(tmp.path().join(read))? == b"from card");
            std::fs::create_dir(m.path.join("New Folder"))?;
            ensure!(tmp.path().join("New Folder").is_dir());
            std::fs::write(m.path.join(write), b"from desktop")?;
        }
        #[cfg(target_os = "linux")]
        {
            let uri = m.path.to_string_lossy();
            let output = Command::new("gio")
                .args(["cat", &format!("{uri}Orbit%20copy%201.txt")])
                .output()?;
            ensure!(output.stdout == b"from card");
            let file = tmp.path().join("send.txt");
            std::fs::write(&file, b"from desktop")?;
            ensure!(
                Command::new("gio")
                    .arg("copy")
                    .arg(file)
                    .arg(format!("{uri}Orbit%20copy%202.txt"))
                    .status()?
                    .success()
            );
        }
        ensure!(std::fs::read(tmp.path().join(write))? == b"from desktop");
        m.unmount()?;
        Ok(())
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
#[ignore = "Read-only check of the Orbit companion via the mounted Switch 2 card"]
fn connected_card() -> Result<()> {
    check_connected_card(crate::model::Generation::Two)
}
#[cfg(all(test, target_os = "macos"))]
#[test]
#[ignore = "Compare Finder and direct USB reads of an installed original Switch companion"]
fn connected_oled_card() -> Result<()> {
    check_connected_card(crate::model::Generation::Switch)
}
#[cfg(all(test, target_os = "macos"))]
fn check_connected_card(model: crate::model::Generation) -> Result<()> {
    let mut devices = library::discover()?
        .into_iter()
        .filter(|s| s.generation() == Some(model));
    let source = devices.next().context("Connect the selected console")?;
    ensure!(devices.next().is_none(), "Multiple matching consoles");
    let flag = library::Cancel::default();
    let progress = Progress {
        cancel: &flag,
        update: &|_| {},
    };
    let lease = library::FinderLease::acquire(&source)?;
    let Output::Drives(drives) = library::perform(source.clone(), None, Task::Probe, &progress)?
    else {
        anyhow::bail!("No storage")
    };
    let sd = drives
        .into_iter()
        .find(Drive::is_sd)
        .context("No SD volume")?;
    let mut mount = Mount::with_lease(sd.clone(), lease)?;
    if std::env::var_os("ORBIT_TEST_IDLE").is_some() {
        println!("Mounted. Waiting for camera discovery and Finder cache expiry.");
        std::thread::sleep(std::time::Duration::from_secs(14));
    }
    let app = ["OrbitStorage", "OrbitLink"]
        .into_iter()
        .find(|name| {
            mount
                .path
                .join(format!("switch/{name}/{name}.nro"))
                .is_file()
        })
        .context("No Orbit companion found")?;
    let file = format!("{app}.nro");
    let from_mount = std::fs::read(mount.path.join("switch").join(app).join(&file))?;
    let tmp = tempfile::tempdir()?;
    let folder = vec!["switch".to_owned(), app.to_owned()];
    let Output::Folder(list) = library::perform(
        source.clone(),
        Some(sd.clone()),
        Task::List(folder.clone()),
        &progress,
    )?
    else {
        anyhow::bail!("No card listing")
    };
    let e = list
        .entries
        .into_iter()
        .find(|e| e.name == file)
        .context("No companion installed")?;
    library::perform(
        source,
        Some(sd),
        Task::Export(folder, e, tmp.path().to_owned()),
        &progress,
    )?;
    ensure!(from_mount == std::fs::read(tmp.path().join(file))?);
    println!("Matched {} bytes across both readers", from_mount.len());
    mount.unmount()?;
    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
pub(crate) fn check_dav_backend(
    root: &std::path::Path,
    runner: impl Fn(Drive, Task) -> Result<Output> + Send + Sync + 'static,
) -> Result<()> {
    let drive = Drive {
        source: library::Source::Local(root.to_owned()),
        id: 0,
        title: "microSD".into(),
        capacity: 0,
        free: 0,
        writable: true,
    };
    let file = "Orbit read ü.txt";
    std::fs::write(root.join(file), b"from card")?;
    let mut volume = Mount::mount_using(drive, None, |d| {
        webdav::Bridge::with_runner(d, std::sync::Arc::new(runner))
    })?;
    ensure!(
        std::fs::read_dir(&volume.path)?
            .any(|r| r.is_ok_and(|e| e.file_name().to_string_lossy().starts_with("Orbit read")))
    );
    ensure!(std::fs::read(volume.path.join(file))? == b"from card");
    ensure!(std::fs::write(volume.path.join(file), b"bad").is_err());
    std::fs::create_dir(volume.path.join("Folder A"))?;
    let name = "Folder A/Test file #1.bin";
    let bytes = vec![0x61; 780999];
    std::fs::write(volume.path.join(name), &bytes)?;
    std::fs::write(volume.path.join("empty.txt"), b"")?;
    ensure!(root.join("empty.txt").is_file(), "Empty file missing");
    volume.unmount()?;
    ensure!(!sidebar::present(&volume.path));
    ensure!(std::fs::read(root.join(file))? == b"from card");
    ensure!(std::fs::read(root.join(name))? == bytes);
    Ok(())
}

#[cfg(windows)]
pub(crate) fn verify_explorer() -> Result<()> {
    let card = tempfile::tempdir()?;
    let drive = Drive {
        source: library::Source::Local(card.path().to_owned()),
        id: 0,
        title: "microSD".into(),
        capacity: fs2::total_space(card.path())?,
        free: fs2::available_space(card.path())?,
        writable: true,
    };
    std::fs::write(card.path().join("read.txt"), b"from card")?;
    let mut volume = Mount::with_lease(drive, None)?;
    ensure!(
        std::fs::read(volume.path.join("read.txt"))? == b"from card",
        "Explorer read mismatch"
    );
    std::fs::write(volume.path.join("upload.txt"), b"from Windows")?;
    for _ in 0..80 {
        if std::fs::read(card.path().join("upload.txt")).is_ok_and(|b| b == b"from Windows") {
            volume.unmount()?;
            println!("Explorer read, upload and eject OK");
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    anyhow::bail!("Explorer upload was not committed")
}
