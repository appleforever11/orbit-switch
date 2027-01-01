use crate::library::{Progress, units};
use anyhow::{Context, Result, ensure};
use mtp_rs::mtp::{ByteRange, NewObjectInfo, ObjectHandle, Storage, UploadPacing};
use std::{
    fs::File,
    io::{Read, Seek, Write},
    path::Path,
    time::{Duration, Instant, SystemTime},
};

// This is a buffer size, never a file size. Keep offsets and totals as u64.
pub const CHUNK: usize = 1024 * 1024;

// Keep windowed reads on responders that support them. Some Haze builds
// advertise partial reads but refuse the very first window. Only retry a
// read before delivering any bytes. Never replay the preceding upload.
pub(crate) struct WholeRead {
    first: Option<bytes::Bytes>,
    stream: mtp_rs::mtp::FileDownload,
}
impl WholeRead {
    pub async fn next_chunk(&mut self) -> Option<Result<bytes::Bytes, mtp_rs::Error>> {
        if let Some(first) = self.first.take() {
            return Some(Ok(first));
        }
        self.stream.next_chunk().await
    }
    pub async fn cancel(&mut self, timeout: Duration) -> Result<(), mtp_rs::Error> {
        self.stream.cancel(timeout).await
    }
}
pub(crate) fn rejected_range(err: &mtp_rs::Error) -> bool {
    matches!(err,mtp_rs::Error::Other{detail} if detail=="GeneralError")
}
pub(crate) async fn whole(storage: &Storage, handle: ObjectHandle) -> Result<WholeRead> {
    let mut stream = storage.download(handle, ByteRange::Full).await?;
    let first = match stream.next_chunk().await.transpose() {
        Ok(chunk) => chunk,
        Err(e) if rejected_range(&e) => {
            drop(stream);
            stream = storage
                .download_with_pacing(
                    handle,
                    ByteRange::Full,
                    mtp_rs::mtp::DownloadPacing::HeldOpen,
                )
                .await?;
            None
        }
        Err(e) => return Err(e.into()),
    };
    Ok(WholeRead { first, stream })
}

pub fn valid_name(name: &str) -> bool {
    #[cfg(windows)]
    if !crate::platform::filename(name){return false}
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
        && !name.ends_with([' ', '.'])
}

/// Keep the same open file for validation, sending and byte-for-byte readback.
pub struct Upload {
    file: File,
    size: u64,
    modified: Option<SystemTime>,
}

impl Upload {
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path)?;
        let meta = file.metadata()?;
        ensure!(meta.is_file(), "Choose a regular file");
        Ok(Self {
            file,
            size: meta.len(),
            modified: meta.modified().ok(),
        })
    }

    pub fn homebrew(path: &Path) -> Result<Self> {
        let mut src = Self::open(path)?;
        let mut header = [0; 0x80];
        src.file
            .read_exact(&mut header)
            .context("Homebrew header is truncated")?;
        ensure!(&header[16..20] == b"NRO0", "This file has no NRO header");
        // The 32-bit NRO image size excludes any appended assets.
        let image_size = u32::from_le_bytes(header[24..28].try_into()?) as u64;
        ensure!(
            (0x80..=src.size).contains(&image_size),
            "Homebrew file is truncated"
        );
        src.file.rewind()?;
        Ok(src)
    }

    fn unchanged(&self) -> Result<()> {
        let now = self.file.metadata()?;
        ensure!(
            now.len() == self.size && now.modified().ok() == self.modified,
            "The source changed during the transfer. Check it before retrying."
        );
        Ok(())
    }

    pub fn check_space(&self, free: u64) -> Result<()> {
        ensure!(
            self.size <= free,
            "Not enough space. The file needs {} and {} is available.",
            units(self.size),
            units(free)
        );
        Ok(())
    }

    pub fn write_new(mut self, path: &Path, progress: &Progress<'_>) -> Result<()> {
        let parent = path.parent().context("Invalid destination")?;
        ensure!(!path.try_exists()?, "A file with this name already exists");
        self.check_space(fs2::available_space(parent)?)?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        let mut buf = vec![0; CHUNK];
        let mut sent = 0u64;
        let mut report = meter(progress, "Sending", self.size);
        while sent < self.size {
            progress.check()?;
            let n = (self.size - sent).min(CHUNK as u64) as usize;
            self.file
                .read_exact(&mut buf[..n])
                .context("Source file changed or could not be read")?;
            temp.write_all(&buf[..n])?;
            sent += n as u64;
            report(sent);
        }
        temp.as_file().sync_all()?;
        temp.rewind()?;
        let mut verify = self.verifier(progress)?;
        loop {
            progress.check()?;
            let n = temp.read(&mut buf)?;
            if n == 0 {
                break;
            }
            verify.compare(&buf[..n])?;
        }
        verify.finish()?;
        progress.check()?;
        // Publish only a fully verified copy. Failure or cancellation drops the temporary file.
        temp.persist_noclobber(path)?;
        Ok(())
    }

    pub(crate) fn verifier<'a>(&'a mut self, progress: &'a Progress<'_>) -> Result<Verifier<'a>> {
        self.unchanged()?;
        self.file.rewind()?;
        Ok(Verifier {
            report: Box::new(meter(progress, "Verifying", self.size)),
            source: self,
            scratch: vec![0; CHUNK],
            compared: 0,
        })
    }
}

pub fn meter<'a>(
    progress: &'a Progress<'_>,
    phase: &'static str,
    total: u64,
) -> impl FnMut(u64) + 'a {
    let start = Instant::now();
    let mut last = start;
    let update = progress.update;
    let mut report = move |done: u64| {
        if done == 0 || done == total || last.elapsed() >= Duration::from_millis(150) {
            last = Instant::now();
            let speed = done as f64 / start.elapsed().as_secs_f64().max(0.001);
            let eta = if speed > 0. && done < total {
                let seconds = (total.saturating_sub(done) as f64 / speed).ceil() as u64;
                format!(" · {}:{:02} remaining", seconds / 60, seconds % 60)
            } else {
                String::new()
            };
            let rate = if done > 0 {
                format!(" · {}/s{eta}", units(speed as u64))
            } else {
                String::new()
            };
            let pct = 100. * done as f64 / total.max(1) as f64;
            (update)(format!(
                "{phase} {pct:.0}% · {} / {}{rate}",
                units(done),
                units(total)
            ));
        }
    };
    report(0);
    report
}

pub(crate) struct Verifier<'a> {
    source: &'a mut Upload,
    scratch: Vec<u8>,
    compared: u64,
    report: Box<dyn FnMut(u64) + 'a>,
}

impl Verifier<'_> {
    pub(crate) fn compare(&mut self, bytes: &[u8]) -> Result<()> {
        ensure!(
            bytes.len() as u64 <= self.source.size - self.compared,
            "Readback is longer than the original"
        );
        for chunk in bytes.chunks(CHUNK) {
            let buf = &mut self.scratch[..chunk.len()];
            self.source.file.read_exact(buf)?;
            ensure!(buf == chunk, "Readback differs from the original");
        }
        self.compared += bytes.len() as u64;
        (self.report)(self.compared);
        Ok(())
    }
    pub(crate) fn finish(self) -> Result<()> {
        ensure!(self.compared == self.source.size, "Incomplete readback");
        self.source.unchanged()
    }
}

pub async fn upload_new(
    storage: &Storage,
    folder: Option<ObjectHandle>,
    name: &str,
    mut src: Upload,
    progress: &Progress<'_>,
) -> Result<()> {
    ensure!(
        storage.info().is_writable,
        "This USB service only allows imports"
    );
    ensure!(valid_name(name), "Invalid destination name");
    let files = storage.list_objects(folder).await?;
    ensure!(
        !files
            .iter()
            .any(|x| x.filename.to_lowercase() == name.to_lowercase()),
        "A file with this name already exists. Choose a new name."
    );
    progress.check()?;
    let info = NewObjectInfo::file(name, src.size);
    let mut upload = storage
        .start_upload(folder, info, UploadPacing::HeldOpen)
        .await?;
    let mut report = meter(progress, "Sending", src.size);
    let send = async {
        while upload.bytes_written() < src.size {
            progress.check()?;
            let remaining = src.size - upload.bytes_written();
            let mut chunk = vec![0; remaining.min(CHUNK as u64) as usize];
            src.file
                .read_exact(&mut chunk)
                .context("Source file changed or could not be read")?;
            upload.write_chunk(chunk.into()).await?;
            report(upload.bytes_written());
        }
        progress.check()?;
        src.unchanged()
    }
    .await;
    if let Err(error) = send {
        upload.cancel().await;
        return Err(
            error.context("USB transfer stopped. Check the destination for a partial copy.")
        );
    }
    let handle = upload
        .finish()
        .await
        .context("USB transfer failed. Check the destination for a partial copy.")?;
    let mut verify = src.verifier(progress)?;
    let mut readback = crate::transfer::whole(storage, handle)
        .await
        .context("Sent, but could not verify the copy")?;
    while let Some(chunk) = readback.next_chunk().await {
        if let Err(error) = progress.check().and_then(|()| verify.compare(&chunk?)) {
            let _ = readback.cancel(Duration::from_secs(2)).await;
            return Err(error.context("The uploaded file is unverified. Check the destination."));
        }
    }
    verify.finish()
}

pub async fn add_app(
    storage: &Storage,
    name: &str,
    src: Upload,
    progress: &Progress<'_>,
) -> Result<()> {
    ensure!(
        storage.info().is_writable,
        "This USB service only allows imports"
    );
    ensure!(
        valid_name(name) && !name.starts_with('.'),
        "Choose a valid app name"
    );
    let apps = storage
        .list_objects(None)
        .await?
        .into_iter()
        .find(|x| x.is_folder() && x.filename.eq_ignore_ascii_case("switch"))
        .context("No switch folder on this storage")?
        .handle;
    let items = storage.list_objects(Some(apps)).await?;
    ensure!(
        !items.iter().any(|x| x.filename.eq_ignore_ascii_case(name)
            || x.filename.eq_ignore_ascii_case(&format!("{name}.nro"))),
        "This app already exists. No changes made."
    );
    progress.check()?;
    let folder = storage
        .create_folder(Some(apps), name)
        .await
        .context("Could not create app folder")?;
    upload_new(storage, Some(folder), &format!("{name}.nro"), src, progress).await
}

#[cfg(test)]
pub(crate) fn fixture(path: &Path, size: u64) -> Result<()> {
    use std::io::SeekFrom;
    let mut file = File::create_new(path)?;
    file.set_len(size)?;
    for (index, offset) in [0, CHUNK as u64 - 3, size / 2, size - 8]
        .into_iter()
        .enumerate()
    {
        file.seek(SeekFrom::Start(offset))?;
        file.write_all(&[index as u8 + 1; 8])?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn check_fixture(path: &Path, size: u64) -> Result<()> {
    use std::io::SeekFrom;
    let mut file = File::open(path)?;
    ensure!(file.metadata()?.len() == size, "Unexpected file length");
    for (index, offset) in [0, CHUNK as u64 - 3, size / 2, size - 8]
        .into_iter()
        .enumerate()
    {
        file.seek(SeekFrom::Start(offset))?;
        let mut data = [0; 8];
        file.read_exact(&mut data)?;
        ensure!(
            data == [index as u8 + 1; 8],
            "Unexpected marker at {offset}"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Cancel;

    #[test]
    fn nro_checks_only_header_and_declared_image() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("large.nro");
        let mut header = [0; 128];
        header[16..20].copy_from_slice(b"NRO0");
        header[24..28].copy_from_slice(&256u32.to_le_bytes());
        let mut f = File::create(&path)?;
        f.write_all(&header)?;
        assert!(Upload::homebrew(&path).is_err());
        let size = 129 * 1024 * 1024;
        f.set_len(size)?;
        let mut src = Upload::homebrew(&path)?;
        assert_eq!(src.file.stream_position()?, 0);
        assert_eq!(src.size, size);
        assert!(src.check_space(size - 1).is_err());
        src.check_space(size)?;
        Ok(())
    }

    #[test]
    fn rejects_short_extra_changed_and_corrupt_readback() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("data.bin");
        std::fs::write(&path, b"abcdef")?;
        let mut src = Upload::open(&path)?;
        let flag = Cancel::default();
        let p = Progress {
            cancel: &flag,
            update: &|_| {},
        };
        assert!(src.verifier(&p)?.compare(b"abcdefg").is_err());
        assert!(src.verifier(&p)?.compare(b"abcdeg").is_err());
        let mut verify = src.verifier(&p)?;
        verify.compare(b"abc")?;
        assert!(verify.finish().is_err());
        let mut verify = src.verifier(&p)?;
        verify.compare(b"abcd")?;
        verify.compare(b"ef")?;
        std::fs::write(&path, b"changed")?;
        assert!(verify.finish().is_err());
        Ok(())
    }
}
