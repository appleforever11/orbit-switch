// A Homebrew job owns one authenticated, attachment-bound file reservation.
// Keep the control channel open until commit/rollback is complete. Reuse the
// browser's checked paths, no-clobber transfers and authenticated data sockets.
use super::*;
use std::path::Path;

const REQUEST: usize = 32 * 1024;
const REPLY: usize = 16 * 1024 * 1024;
const COMMAND: &str = "_desktop_homebrew";

fn send(sock: &mut UnixStream, data: &[u8], limit: usize) -> Result<()> {
    ensure!(data.len() <= limit, "Oversized Homebrew message");
    sock.write_all(&(data.len() as u32).to_le_bytes())?;
    sock.write_all(data)?;
    Ok(())
}
fn read(sock: &mut UnixStream, limit: usize) -> Result<Vec<u8>> {
    let mut len = [0; 4];
    sock.read_exact(&mut len)?;
    let size = u32::from_le_bytes(len) as usize;
    ensure!(size <= limit, "Oversized Homebrew message");
    let mut data = vec![0; size];
    sock.read_exact(&mut data)?;
    Ok(data)
}
fn answer(sock: &mut UnixStream, result: Result<Vec<u8>>) -> Result<()> {
    sock.write_all(&[result.is_ok() as u8])?;
    match result {
        Ok(bytes) => send(sock, &bytes, REPLY),
        Err(err) => send(sock, format!("{err:#}").as_bytes(), REPLY),
    }
}
fn receive(sock: &mut UnixStream) -> Result<Vec<u8>> {
    let mut code = [0];
    sock.read_exact(&mut code)
        .context("Orbit receiver disconnected during the Homebrew operation")?;
    let data = read(sock, REPLY)?;
    ensure!(code == [1], "{}", String::from_utf8_lossy(&data));
    Ok(data)
}
fn allowed(path: &str, action: &str) -> bool {
    if !drive::valid(path) {
        return false;
    }
    if path == "/" {
        return action == "list";
    }
    let mut parts = path[1..].split('/');
    let top = parts.next().unwrap_or_default();
    (top.eq_ignore_ascii_case("switch") || top.eq_ignore_ascii_case("config"))
        && (parts.next().is_some() || matches!(action, "list" | "mkdir"))
}

fn digest(text: &str) -> Result<[u8; 32]> {
    ensure!(
        text.len() == 64 && text.bytes().all(|c| c.is_ascii_hexdigit()),
        "Expected SHA-256"
    );
    let mut data = [0; 32];
    for (byte, hex) in data.iter_mut().zip(text.as_bytes().chunks_exact(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(hex)?, 16)?;
    }
    Ok(data)
}

// Leave backups on the card; the protocol deliberately has no delete call.
fn recovery_path(d: &mut Drive) -> Result<String> {
    let id = getrandom::u64().map_err(|_| anyhow::anyhow!("Random source unavailable"))?;
    if d.list("/")?
        .iter()
        .any(|e| e.dir && e.name.eq_ignore_ascii_case("Orbit"))
    {
        let base = "/Orbit/Orbit-Recovery";
        if !d
            .list("/Orbit")?
            .iter()
            .any(|e| e.dir && e.name.eq_ignore_ascii_case("Orbit-Recovery"))
        {
            d.mkdir(base)?;
        }
        Ok(format!("{base}/{id:016x}.bak"))
    } else {
        // The firmware protects /Orbit itself, so do not attempt to create it.
        Ok(format!("/Orbit-recovery-{id:016x}.bak"))
    }
}
fn execute(
    s: &Shared,
    d: &mut Drive,
    mut cmd: Value,
    gate: &manager::DesktopFiles<'_>,
) -> Result<Vec<u8>> {
    ensure!(cmd.is_object(), "Invalid Homebrew request");
    cmd["exchange"] = json!(false);
    let action = cmd["action"].as_str().context("Missing action")?;
    let path = cmd["path"].as_str().context("Missing SD path")?;
    ensure!(allowed(path, action), "Outside Homebrew storage");
    if matches!(action, "move" | "archive") {
        let to = cmd["to"].as_str().context("Missing destination")?;
        ensure!(
            allowed(to, action) && !path.eq_ignore_ascii_case(to),
            "Invalid Homebrew destination"
        );
    }
    let op = match action {
        "range" => "read_metadata",
        "list" => "list_directory",
        "get" => "download_file",
        "put" => "upload_file",
        "move" | "archive" | "recover" => "move_file",
        "mkdir" => "create_directory",
        _ => bail!("Invalid Homebrew action"),
    };
    gate.step(op);
    let result = (|| -> Result<Vec<u8>> {
        match action {
            "range" => d.range(
                path,
                cmd["offset"].as_u64().context("Missing offset")?,
                usize::try_from(cmd["len"].as_u64().context("Missing length")?)?,
                cmd["total"].as_u64().context("Missing file size")?,
            ),
            "archive" => {
                let sha = digest(
                    cmd["sha256"]
                        .as_str()
                        .context("Missing current file checksum")?,
                )?;
                d.archive(
                    path,
                    cmd["to"].as_str().context("Missing destination")?,
                    &sha,
                )?;
                Ok(vec![])
            }
            "recover" => {
                let dest = recovery_path(d)?;
                let result = d.rename(path, &dest);
                manager::desktop_log(
                    op,
                    &json!({"path":path,"to":dest,"action":"recover"}),
                    result.is_ok(),
                );
                result?;
                Ok(vec![])
            }
            _ => receiver::execute(s, &cmd, d),
        }
    })();
    if !matches!(action, "range" | "list" | "recover") {
        manager::desktop_log(op, &cmd, result.is_ok());
    }
    result
}

pub(in crate::dockless) fn serve(sock: &mut UnixStream, s: &Shared, cmd: &Value) -> Result<()> {
    sock.set_read_timeout(Some(Duration::from_secs(120)))?;
    sock.set_write_timeout(Some(Duration::from_secs(10)))?;
    let setup = (|| {
        let gate = manager::DesktopFiles::acquire(s, cmd, "homebrew")?;
        ensure!(
            s.data.lock().unwrap().auth.is_some(),
            "Connect Orbit Combo 2 for Homebrew"
        );
        let drive = receiver::open(s, cmd, false)?;
        Ok((gate, drive))
    })();
    let (mut gate, mut drive) = match setup {
        Ok(pair) => pair,
        Err(e) => return answer(sock, Err(e)),
    };
    // The initial command used a buffered line reader. Wait for this ACK
    // before sending framed requests, so no bytes are consumed by read-ahead.
    answer(sock, Ok(vec![]))?;
    let mut valid = true;
    loop {
        let msg = read(sock, REQUEST)?;
        if msg.is_empty() {
            break;
        }
        desktop::attached(&s.data.lock().unwrap(), cmd)?;
        let result = execute(s, &mut drive, serde_json::from_slice(&msg)?, &gate);
        valid &= result.is_ok();
        answer(sock, result)?;
    }
    gate.ok = valid;
    drop(drive);
    drop(gate);
    // A rescan can start as soon as the worker returns. Release first.
    answer(sock, Ok(vec![]))
}

pub(crate) struct Homebrew {
    socket: Mutex<UnixStream>,
}
impl Homebrew {
    pub(crate) fn new(token: &str) -> Result<Self> {
        let mut socket = desktop::open(token, COMMAND, json!({}))?;
        socket.set_read_timeout(Some(Duration::from_secs(15)))?;
        receive(&mut socket)?;
        socket.set_read_timeout(Some(Duration::from_secs(14400)))?;
        Ok(Self {
            socket: Mutex::new(socket),
        })
    }
    fn request(&self, cmd: Value) -> Result<Vec<u8>> {
        let mut socket = self.socket.lock().unwrap();
        send(&mut socket, &serde_json::to_vec(&cmd)?, REQUEST)?;
        receive(&mut socket)
    }
    pub(crate) fn list(&self, path: &str) -> Result<Vec<crate::library::Entry>> {
        let bytes = self.request(json!({"action":"list","path":path}))?;
        let rows: Vec<Entry> = serde_json::from_slice(&bytes)?;
        Ok(rows
            .into_iter()
            .map(|e| crate::library::Entry::orbit(e.name, e.dir, e.size))
            .collect())
    }
    pub(crate) fn range(&self, path: &str, offset: u64, len: usize, total: u64) -> Result<Vec<u8>> {
        let data = self.request(
            json!({"action":"range","path":path,"offset":offset,"len":len,"total":total}),
        )?;
        ensure!(data.len() == len, "Short Homebrew read");
        Ok(data)
    }
    pub(crate) fn get(&self, path: &str, out: &Path) -> Result<()> {
        stream::download_with(|cmd| self.request(cmd), path, false, out, |_, _| {})
    }
    pub(crate) fn checksum(
        &self,
        path: &str,
        total: u64,
        progress: impl FnMut(u64),
    ) -> Result<String> {
        stream::checksum(|cmd| self.request(cmd), path, total, progress)
    }
    pub(crate) fn put(&self, src: &Path, path: &str) -> Result<()> {
        stream::upload_with(|cmd| self.request(cmd), path, false, src, |_, _| {})
    }
    pub(crate) fn mkdir(&self, path: &str) -> Result<()> {
        self.request(json!({"action":"mkdir","path":path}))?;
        Ok(())
    }
    pub(crate) fn rename(&self, path: &str, to: &str) -> Result<()> {
        self.request(json!({"action":"move","path":path,"to":to}))?;
        Ok(())
    }
    pub(crate) fn archive(&self, path: &str, to: &str, sha256: &str) -> Result<()> {
        self.request(json!({"action":"archive","path":path,"to":to,"sha256":sha256}))?;
        Ok(())
    }
    pub(crate) fn recover(&self, path: &str) -> Result<()> {
        self.request(json!({"action":"recover","path":path}))?;
        Ok(())
    }
}
impl Drop for Homebrew {
    fn drop(&mut self) {
        if let Ok(socket) = self.socket.get_mut() {
            let _ = socket.set_read_timeout(Some(Duration::from_secs(2)));
            if send(socket, &[], REQUEST).is_ok() {
                let _ = receive(socket);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn homebrew_scope_and_checked_renames() {
        assert!(allowed("/", "list"));
        assert!(allowed("/config", "mkdir"));
        assert!(allowed("/Switch/One/Test.nro", "archive"));
        for bad in [
            "/",
            "/switch",
            "/config",
            "/kaihen/plugin.nso",
            "/switch2/app.nro",
            "/config/../other",
            "/switch//test",
            "switch/app.nro",
            "/Orbit/test",
        ] {
            assert!(!allowed(bad, "move"), "{bad}");
        }
        assert_eq!(digest(&"aF".repeat(32)).unwrap(), [0xaf; 32]);
        assert!(digest(&"f".repeat(63)).is_err());
        assert!(digest(&"ZZ".repeat(32)).is_err());
    }

    #[test]
    fn request_framing_is_bounded_and_supports_recovery() -> Result<()> {
        let (mut a, mut b) = UnixStream::pair()?;
        send(&mut a, b"header", REQUEST)?;
        send(&mut a, b"body", REQUEST)?;
        assert_eq!(read(&mut b, REQUEST)?, b"header");
        assert_eq!(read(&mut b, REQUEST)?, b"body");
        answer(&mut b, Err(anyhow::anyhow!("File changed")))?;
        answer(&mut b, Ok(b"restored".to_vec()))?;
        assert_eq!(receive(&mut a).unwrap_err().to_string(), "File changed");
        assert_eq!(receive(&mut a)?, b"restored");
        a.write_all(&u32::MAX.to_le_bytes())?;
        assert!(read(&mut b, REQUEST).is_err());
        Ok(())
    }
}
