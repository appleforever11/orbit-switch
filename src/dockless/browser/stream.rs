// The control socket carries only an authenticated request and a small final
// receipt. The private, single-use data socket streams the body and never sees a
// host path. Both processes check the peer and a separate per-transfer challenge.
use super::*;
use sha2::{Digest, Sha256};
use std::{io,path::Path};
#[cfg(unix)] use std::os::unix::fs::PermissionsExt;

const ID_LEN: usize = 20;
const WAIT: Duration = Duration::from_secs(60);

fn private_dir() -> Result<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").context("Missing home")?);
    let root = home.join(".orbit-usb");
    let meta = root.symlink_metadata()?;
    #[cfg(windows)]
    ensure!(meta.is_dir() && crate::platform::ordinary(&meta),"Private Orbit directory required");
    #[cfg(unix)]
    ensure!(
        meta.is_dir() && meta.uid() == home.metadata()?.uid() && meta.mode() & 0o077 == 0,
        "Private Orbit folder required"
    );
    Ok(root)
}
fn stream_path(root: &Path, id: &str) -> Result<PathBuf> {
    ensure!(
        id.len() == ID_LEN && id.bytes().all(|b| b.is_ascii_alphanumeric()),
        "Invalid transfer channel"
    );
    Ok(root.join(format!("files-{id}")).join("data"))
}

struct Channel {
    socket: UnixStream,
    hash: Sha256,
}
impl Channel {
    fn authenticate(mut socket: UnixStream, secret: &[u8; 32], client: bool) -> Result<Self> {
        socket.set_nonblocking(false)?;
        socket.set_read_timeout(Some(WAIT))?;
        socket.set_write_timeout(Some(WAIT))?;
        desktop::verify(&socket, client)?;
        let mut proof = [0; 16];
        if client {
            socket.read_exact(&mut proof)?;
            ensure!(proof == secret[..16], "Unexpected receiver");
            socket.write_all(&secret[16..])?;
        } else {
            socket.write_all(&secret[..16])?;
            socket.read_exact(&mut proof)?;
            ensure!(proof == secret[16..], "Unexpected desktop");
        }
        Ok(Self {
            socket,
            hash: Sha256::new(),
        })
    }
    fn receipt(self, bytes: u64) -> Value {
        json!({"bytes":bytes, "sha256":format!("{:x}", self.hash.finalize())})
    }
}

impl Read for Channel {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let n = self.socket.read(b)?;
        self.hash.update(&b[..n]);
        Ok(n)
    }
}
impl Write for Channel {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        let n = self.socket.write(b)?;
        self.hash.update(&b[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}

// The receiver handles the whole operation under one USB reservation. Each
// side relies on the exact byte count, never EOF on the control connection.
pub(super) fn serve(drive: &mut Drive, cmd: &Value, path: &str, upload: bool) -> Result<Vec<u8>> {
    let id = cmd["channel"]
        .as_str()
        .context("Missing transfer channel")?;
    let target = stream_path(&private_dir()?, id)?;
    let secret: [u8; 32] = serde_json::from_value(cmd["challenge"].clone())?;
    let mut channel = Channel::authenticate(UnixStream::connect(target)?, &secret, false)?;
    let size = if upload {
        cmd["bytes"].as_u64().context("Missing source size")?
    } else {
        drive.file_size(path)?
    };
    channel.socket.write_all(&size.to_le_bytes())?;
    if upload {
        drive.upload_from(path, size, &mut channel)?;
    } else {
        drive.download_to(path, size, &mut channel)?;
    }
    Ok(serde_json::to_vec(&channel.receipt(size))?)
}

fn transfer(
    submit: impl FnOnce(Value) -> Result<Vec<u8>> + Send,
    mut args: Value,
    body: impl FnOnce(&mut Channel, u64) -> Result<()>,
) -> Result<Value> {
    #[cfg(windows)]
    let dir=tempfile::Builder::new().prefix("files-").rand_bytes(ID_LEN).tempdir_in(private_dir()?)?;
    #[cfg(unix)]
    let dir = tempfile::Builder::new()
        .prefix("files-")
        .rand_bytes(ID_LEN)
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in(private_dir()?)?;
    let id = dir
        .path()
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_prefix("files-"))
        .context("Invalid transfer channel")?;
    let listener = UnixListener::bind(dir.path().join("data"))?;
    listener.set_nonblocking(true)?;
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).map_err(|_| anyhow::anyhow!("No random source"))?;
    args["channel"] = json!(id);
    args["challenge"] = json!(secret);
    thread::scope(|scope| {
        let reply = scope.spawn(move || submit(args));
        // The receiver can refuse the request before connecting, e.g. when
        // another agent owns the file interface. Return that error promptly.
        let local = (|| -> Result<Value> {
            let start = Instant::now();
            let socket = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        ensure!(
                            !reply.is_finished() && start.elapsed() < WAIT,
                            "No data stream"
                        );
                        thread::sleep(Duration::from_millis(15));
                    }
                    Err(e) => return Err(e.into()),
                }
            };
            let mut channel = Channel::authenticate(socket, &secret, true)?;
            let mut length = [0; 8];
            channel.socket.read_exact(&mut length)?;
            let size = u64::from_le_bytes(length);
            body(&mut channel, size)?;
            Ok(channel.receipt(size))
        })();
        // Release both ends before waiting for the receipt even on disk errors.
        drop(listener);
        let remote = reply
            .join()
            .map_err(|_| anyhow::anyhow!("Transfer interrupted"))?;
        let receipt = match remote {
            Err(e) => return Err(e),
            Ok(bytes) => serde_json::from_slice::<Value>(&bytes)?,
        };
        ensure!(receipt == local?, "Transfer verification failed");
        Ok(receipt)
    })
}

fn copy(
    from: &mut impl Read,
    to: &mut impl Write,
    size: u64,
    mut progress: impl FnMut(u64, u64),
) -> Result<()> {
    let mut buf = vec![0; 128 * 1024];
    let mut done = 0;
    progress(0, size);
    while done < size {
        let n = (size - done).min(buf.len() as u64) as usize;
        from.read_exact(&mut buf[..n])?;
        to.write_all(&buf[..n])?;
        done += n as u64;
        progress(done, size);
    }
    Ok(())
}

pub(in crate::dockless) fn download(
    token: &str,
    path: &str,
    exchange: bool,
    out: &Path,
    progress: impl Fn(u64, u64),
) -> Result<()> {
    download_with(
        |args| desktop::call(token, OP, args),
        path,
        exchange,
        out,
        progress,
    )
}
pub(super) fn download_with(
    submit: impl FnOnce(Value) -> Result<Vec<u8>> + Send,
    path: &str,
    exchange: bool,
    out: &Path,
    progress: impl Fn(u64, u64),
) -> Result<()> {
    let mut file = drive::destination(out)?;
    let args = json!({"action":"get","path":path,"exchange":exchange});
    let receipt=transfer(submit, args, |channel, size| {
        copy(channel, &mut file, size, progress)
    })?;
    file.as_file().sync_all()?;
    ensure!(receipt["sha256"]==agent::hash(file.path())? && receipt["bytes"]==file.as_file().metadata()?.len(),"Downloaded file failed disk readback");
    drive::save(file, out)
}
pub(super) fn upload(
    token: &str,
    path: &str,
    exchange: bool,
    src: &Path,
    progress: impl Fn(u64, u64),
) -> Result<()> {
    upload_with(
        |args| desktop::call(token, OP, args),
        path,
        exchange,
        src,
        progress,
    )
}
pub(super) fn upload_with(
    submit: impl FnOnce(Value) -> Result<Vec<u8>> + Send,
    path: &str,
    exchange: bool,
    src: &Path,
    progress: impl Fn(u64, u64),
) -> Result<()> {
    let (mut file, len) = drive::source(src)?;
    let args = json!({"action":"put","path":path,"exchange":exchange,"bytes":len});
    transfer(submit, args, |channel, size| {
        ensure!(size == len, "Unexpected upload size");
        copy(&mut file, channel, size, progress)
    })?;
    Ok(())
}

// Hash a complete readback through the same authenticated stream as Download.
// The local hash must match the receiver receipt before this can return it.
pub(super) fn checksum(
    submit: impl FnOnce(Value) -> Result<Vec<u8>> + Send,
    path: &str,
    total: u64,
    mut progress: impl FnMut(u64),
) -> Result<String> {
    let args = json!({"action":"get","path":path,"exchange":false});
    let receipt = transfer(submit, args, |channel, size| {
        ensure!(size == total, "The file size changed during verification");
        copy(channel, &mut io::sink(), size, |done, _| progress(done))
    })?;
    Ok(receipt["sha256"]
        .as_str()
        .context("Missing readback hash")?
        .to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_id_cannot_select_a_host_path() {
        let root = Path::new("/private/orbit");
        let id = "1a2b3c4d5e6f7g8h9i0j";
        assert_eq!(
            stream_path(root, id).unwrap(),
            root.join("files-1a2b3c4d5e6f7g8h9i0j/data")
        );
        for bad in [
            "",
            "short",
            "../b3c4d5e6f7g8h9i0j",
            "/a2b3c4d5e6f7g8h9i0j",
            "1a2b3c4d5e6f7g8h9i0.",
        ] {
            assert!(stream_path(root, bad).is_err());
        }
    }

    #[test]
    fn exact_copy_handles_empty_and_partial_final_chunk() {
        for size in [0, 17, 262_149] {
            let data = vec![42u8; size];
            let mut dest = Vec::new();
            let counter = std::cell::Cell::new(0);
            copy(&mut &data[..], &mut dest, size as u64, |done, total| {
                assert!(counter.get() <= done && done <= total);
                counter.set(done);
            })
            .unwrap();
            assert_eq!(counter.get(), size as u64);
            assert_eq!(dest, data);
        }
        let mut dest = Vec::new();
        assert!(copy(&mut &b"short"[..], &mut dest, 6, |_, _| {}).is_err());
    }

    #[test]
    fn receipts_cover_only_the_body_in_either_direction() {
        let (a, b) = UnixStream::pair().unwrap();
        let mut src = Channel {
            socket: a,
            hash: Sha256::new(),
        };
        let mut dest = Channel {
            socket: b,
            hash: Sha256::new(),
        };
        src.socket.write_all(&3u64.to_le_bytes()).unwrap();
        src.write_all(b"abc").unwrap();
        let mut size = [0u8; 8];
        dest.socket.read_exact(&mut size).unwrap();
        let mut data = [0; 3];
        dest.read_exact(&mut data).unwrap();
        let remote = src.receipt(3);
        assert_eq!(remote, dest.receipt(u64::from_le_bytes(size)));
        assert_eq!(remote["sha256"], format!("{:x}", Sha256::digest(b"abc")));
    }
}

// Cancellation closes the private stream. The service discards unfinished
// staging files. Once acknowledged, an upload is never silently undone.
pub(super) fn queued(
    token: &str,
    path: &str,
    local: &Path,
    upload: bool,
    progress: impl Fn(u64, u64),
    cancel: impl Fn() -> bool,
) -> Result<()> {
    let copy = |from: &mut dyn Read, to: &mut dyn Write, size: u64| -> Result<()> {
        let mut buf = vec![0; 128 * 1024];
        let mut done = 0;
        progress(0, size);
        while done < size {
            ensure!(!cancel(), "Transfer cancelled");
            let n = (size - done).min(buf.len() as u64) as usize;
            from.read_exact(&mut buf[..n])?;
            to.write_all(&buf[..n])?;
            done += n as u64;
            progress(done, size);
        }
        Ok(())
    };
    let submit = |args| desktop::call(token, OP, args);
    ensure!(!cancel(), "Transfer cancelled");
    if upload {
        let (mut file, len) = drive::source(local)?;
        transfer(
            submit,
            json!({"action":"put","path":path,"exchange":false,"bytes":len}),
            |channel, size| {
                ensure!(size == len, "Source size changed");
                copy(&mut file, channel, size)
            },
        )?;
    } else {
        let mut file = drive::destination(local)?;
        transfer(
            submit,
            json!({"action":"get","path":path,"exchange":false}),
            |channel, size| copy(channel, &mut file, size),
        )?;
        drive::save(file, local)?;
    }
    Ok(())
}
