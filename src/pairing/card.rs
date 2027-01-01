// All paths are compile-time installer paths, never values returned by the device.
use anyhow::{Context, Result, bail, ensure};
use bytes::Bytes;
use mtp_rs::{NewObjectInfo, ObjectHandle, ObjectInfo, Storage};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
pub enum Card<'a> {
    Usb(&'a Storage),
    Reader(&'a Path),
}
pub struct Entry {
    pub name: String,
    pub directory: bool,
    pub bytes: u64,
    pub id: Option<ObjectHandle>,
}
fn choose(entries: Vec<Entry>, wanted: &str) -> Result<Option<Entry>> {
    let mut it = entries
        .into_iter()
        .filter(|e| e.name.eq_ignore_ascii_case(wanted));
    let hit = it.next();
    if let Some(e) = &hit {
        ensure!(
            e.name == wanted && it.next().is_none(),
            "Ambiguous card path for {wanted}. Check its name and case first."
        )
    }
    Ok(hit)
}
impl Card<'_> {
    fn local(&self, path: &str) -> Result<PathBuf> {
        let Self::Reader(root) = self else {
            bail!("A card reader is required for this operation.")
        };
        let mut p = (*root).to_owned();
        let meta = fs::symlink_metadata(root)?;
        ensure!(meta.is_dir(), "Choose the root of the actual card.");
        for part in path.split('/').filter(|n| !n.is_empty()) {
            ensure!(part != "." && part != "..", "Invalid folder name");
            p.push(part);
            match fs::symlink_metadata(&p) {
                #[cfg(windows)]
                Ok(m) => ensure!(
                    crate::platform::ordinary(&m),
                    "Linked folders are not supported"
                ),
                #[cfg(unix)]
                Ok(m) => ensure!(
                    !m.is_symlink()
                        && m.dev() == meta.dev()
                        && (m.is_dir() || m.is_file() && m.nlink() == 1),
                    "Unexpected link, nested volume or special file. No changes made."
                ),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(p)
    }
    async fn objects(&self, folder: &str) -> Result<Vec<ObjectInfo>> {
        let Self::Usb(s) = self else { unreachable!() };
        let mut parent = None;
        for part in folder.split('/').filter(|v| !v.is_empty()) {
            let list = s.collect_objects(parent).await?;
            ensure!(
                list.skipped.is_empty(),
                "USB returned incomplete metadata. Reconnect and retry."
            );
            let mut candidates = list
                .objects
                .iter()
                .filter(|e| e.filename.eq_ignore_ascii_case(part));
            let entry = candidates
                .next()
                .context("Expected directory is missing from this card.")?;
            ensure!(
                entry.filename == part && entry.is_folder() && candidates.next().is_none(),
                "Ambiguous USB folder. Check the card in a reader."
            );
            parent = Some(entry.handle);
        }
        let list = s.collect_objects(parent).await?;
        ensure!(
            list.skipped.is_empty(),
            "USB returned an incomplete listing. Reconnect and retry."
        );
        Ok(list.objects)
    }
    pub async fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        match self {
            Self::Usb(_) => Ok(self
                .objects(dir)
                .await?
                .into_iter()
                .map(|o| Entry {
                    directory: o.is_folder(),
                    name: o.filename,
                    bytes: o.size,
                    id: Some(o.handle),
                })
                .collect()),
            Self::Reader(_) => fs::read_dir(self.local(dir)?)?
                .map(|item| {
                    let item = item?;
                    let name = item.file_name().to_string_lossy().to_string();
                    let meta = fs::symlink_metadata(item.path())?;
                    Ok(Entry {
                        name,
                        directory: meta.is_dir(),
                        bytes: meta.len(),
                        id: None,
                    })
                })
                .collect(),
        }
    }
    pub async fn entry(&self, path: &str) -> Result<Option<Entry>> {
        let (parent, name) = path.rsplit_once('/').context("Invalid installer path")?;
        choose(self.list(parent).await?, name)
    }
    pub async fn exists(&self, path: &str) -> Result<bool> {
        Ok(self.entry(path).await?.is_some())
    }
    pub async fn folder(&self, path: &str) -> Result<()> {
        ensure!(
            self.entry(path).await?.is_some_and(|e| e.directory),
            "Missing {path}. Check that this is the Switch 2 microSD and USB file transfer is active."
        );
        Ok(())
    }
    pub async fn read(&self, path: &str, n: usize) -> Result<Vec<u8>> {
        let e = self
            .entry(path)
            .await?
            .with_context(|| format!("Missing {path}"))?;
        ensure!(
            !e.directory && e.bytes == n as u64,
            "Size mismatch for {path}. Nothing will be overwritten."
        );
        let data = match self {
            Self::Usb(s) => s.download_to_vec(e.id.unwrap()).await?,
            Self::Reader(_) => fs::read(self.local(path)?)?,
        };
        ensure!(data.len() == n, "Incomplete read for {path}");
        Ok(data)
    }
    pub async fn check(&self, path: &str, data: &[u8]) -> Result<()> {
        ensure!(
            self.read(path, data.len()).await? == data,
            "Verification failed for {path}. Preserve the file and check the card."
        );
        Ok(())
    }
    pub async fn create(&self, path: &str, data: Option<&[u8]>) -> Result<()> {
        let (dir, name) = path.rsplit_once('/').unwrap();
        ensure!(
            !self.exists(path).await?,
            "{path} is already present. Nothing was replaced."
        );
        let parent = self
            .entry(dir)
            .await?
            .context("Missing setup destination.")?;
        ensure!(parent.directory, "Destination must be a folder.");
        match self {
            Self::Usb(s) => {
                if let Some(data) = data {
                    let info = NewObjectInfo::file(name, data.len() as u64);
                    let stream = futures_util::stream::iter(
                        data.chunks(65536).map(|b| Ok(Bytes::copy_from_slice(b))),
                    );
                    s.upload(parent.id, info, stream)
                        .await
                        .context("USB upload stopped. Reconnect and inspect the card.")?;
                } else {
                    s.create_folder(parent.id, name).await?;
                }
            }
            Self::Reader(_) => {
                if let Some(data) = data {
                    #[cfg(windows)]
                    let mut f = fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(self.local(path)?)?;
                    #[cfg(unix)]
                    let mut f = fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .mode(0o600)
                        .custom_flags(libc::O_NOFOLLOW)
                        .open(self.local(path)?)?;
                    f.write_all(data)?;
                    f.sync_all()?;
                } else {
                    fs::create_dir(self.local(path)?)?;
                }
            }
        }
        match data {
            Some(b) => self.check(path, b).await,
            None => self.folder(path).await,
        }
    }
    pub async fn remove_owned(&self, path: &str, data: Option<&[u8]>) -> Result<()> {
        let Some(e) = self.entry(path).await? else {
            return Ok(());
        };
        if let Some(b) = data {
            self.check(path, b).await?;
        } else {
            ensure!(
                e.directory && self.list(path).await?.is_empty(),
                "Folder contains other files. They were preserved."
            );
        }
        // MTP can recursively delete a directory. Never use it to remove non-empty folders.
        match self {
            Self::Usb(s) => {
                let again = self.entry(path).await?.context("USB path changed")?;
                ensure!(
                    again.id == e.id && again.bytes == e.bytes && again.directory == e.directory,
                    "USB target changed."
                );
                s.delete(e.id.unwrap()).await?;
            }
            Self::Reader(_) => {
                if data.is_some() {
                    fs::remove_file(self.local(path)?)?
                } else {
                    fs::remove_dir(self.local(path)?)?
                }
            }
        }
        ensure!(
            !self.exists(path).await?,
            "Could not verify removal of {path}"
        );
        Ok(())
    }
}
