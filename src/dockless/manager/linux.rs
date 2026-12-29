// Linux uses a private Unix socket, kernel-reported credentials, and the
// executable object itself. A model label or a pathname cannot confer access.
use super::*;
use std::fs;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::dockless) enum Role {
    Desktop,
    Receiver,
    Bridge,
}

fn credentials(stream: &UnixStream) -> Result<Id> {
    let mut cred = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut len = std::mem::size_of_val(&cred) as libc::socklen_t;
    // SAFETY: both pointers refer to writable objects of the requested length.
    let rc = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut len,
        )
    };
    ensure!(
        rc == 0
            && len as usize == std::mem::size_of_val(&cred)
            && cred.pid > 0
            && cred.uid == unsafe { libc::geteuid() },
        "Orbit requires a local peer on this account."
    );
    Ok(cred.pid as u32)
}

fn role(raw: &[u8]) -> Option<Role> {
    if raw.len() > 8192 {
        return None;
    }
    let mut parts = raw.strip_suffix(&[0])?.split(|b| *b == 0);
    if parts.next()?.is_empty() {
        return None;
    }
    match (parts.next(), parts.next(), parts.next()) {
        (None, None, None) => Some(Role::Desktop),
        (Some(b"--background-agent"), None, None) => Some(Role::Receiver),
        (Some(b"--mcp"), None, None) => Some(Role::Bridge),
        (Some(b"--mcp"), Some(name), None) if !name.is_empty() && !name.starts_with(b"-") => {
            Some(Role::Bridge)
        }
        _ => None,
    }
}
fn process_role(id: Id) -> Result<Role> {
    let local = fs::metadata("/proc/self/exe")?;
    let check = || -> Result<()> {
        let peer = fs::metadata(format!("/proc/{id}/exe"))
            .context("Cannot verify Orbit through /proc.")?;
        ensure!(
            local.dev() == peer.dev() && local.ino() == peer.ino(),
            "Orbit, its receiver and MCP must run from the same executable. Restart older processes."
        );
        Ok(())
    };
    check()?;
    let mut bytes = Vec::new();
    fs::File::open(format!("/proc/{id}/cmdline"))?
        .take(8193)
        .read_to_end(&mut bytes)?;
    let mode = role(&bytes).context("Unexpected Orbit process arguments.")?;
    check()?;
    Ok(mode)
}
pub(in crate::dockless) fn peer(stream: &UnixStream, allowed: &[Role]) -> Result<Id> {
    let id = credentials(stream)?;
    ensure!(
        id != std::process::id() && allowed.contains(&process_role(id)?),
        "Unexpected Orbit process role."
    );
    Ok(id)
}
// The stdio bridge may talk to either the shared service or the legacy panel.
pub(crate) fn verify_receiver(stream: &UnixStream) -> Result<()> {
    peer(stream, &[Role::Receiver, Role::Desktop]).map(|_| ())
}
pub(super) fn bridge(stream: &UnixStream) -> Result<Id> {
    // In-process socket-pair fixtures exercise the real wire format.
    #[cfg(test)]
    if credentials(stream)? == std::process::id() {
        return Ok(std::process::id());
    }
    peer(stream, &[Role::Bridge])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn linux_roles_are_disjoint_and_bounded() {
        assert_eq!(role(b"orbit\0"), Some(Role::Desktop));
        assert_eq!(role(b"orbit\0--background-agent\0"), Some(Role::Receiver));
        assert_eq!(role(b"orbit\0--mcp\0"), Some(Role::Bridge));
        assert_eq!(role(b"orbit\0--mcp\0ZCode\0"), Some(Role::Bridge));
        for args in [
            b"orbit\0--mcp\0--background-agent\0".as_slice(),
            b"orbit\0--background-agent\0x\0",
            b"orbit",
            b"",
            b"orbit\0\0",
        ] {
            assert_eq!(role(args), None);
        }
        let (stream, _) = UnixStream::pair().unwrap();
        assert_eq!(credentials(&stream).unwrap(), std::process::id());
        assert!(verify_receiver(&stream).is_err());
    }
}

// A trusted installation pins a dedicated native CLI, never the MCP label,
// a shell, a generic runtime, an Electron launcher or a user-writable binary.
fn approved(path: &str) -> bool {
    matches!(
        path,
        "/usr/bin/codex"
            | "/usr/local/bin/codex"
            | "/opt/codex/bin/codex"
            | "/usr/bin/zcode"
            | "/usr/local/bin/zcode"
            | "/opt/zcode/bin/zcode"
    )
}
fn process(id: Id) -> Option<(Id, u64)> {
    let status = fs::read_to_string(format!("/proc/{id}/status")).ok()?;
    let value = |key: &str| {
        status
            .lines()
            .find_map(|s| s.strip_prefix(key))
            .map(str::trim)
    };
    let uid = unsafe { libc::geteuid() };
    if uid == 0
        || value("TracerPid:")? != "0"
        || value("Uid:")?
            .split_whitespace()
            .map(str::parse::<u32>)
            .collect::<std::result::Result<Vec<_>, _>>()
            .ok()?
            != [uid; 4]
    {
        return None;
    }
    let stat = fs::read_to_string(format!("/proc/{id}/stat")).ok()?;
    Some((
        value("PPid:")?.parse().ok()?,
        stat.rsplit_once(')')?
            .1
            .split_whitespace()
            .nth(19)?
            .parse()
            .ok()?,
    ))
}
#[derive(Clone, PartialEq, Eq, Debug)]
struct Native {
    bridge: (Id, u64),
    parent_start: u64,
    path: String,
    stamp: (u64, u64, i64, i64),
}
fn fingerprint(meta: &fs::Metadata) -> (u64, u64, i64, i64) {
    (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
}
fn protected_path(path: &std::path::Path) -> bool {
    path.ancestors().all(|item| {
        item.symlink_metadata()
            .is_ok_and(|m| m.uid() == 0 && m.mode() & 0o022 == 0 && !m.is_symlink())
    })
}
// Shared runtimes and writable code mappings are ineligible even when a
// launcher installs its executable under a dedicated name.
fn clean_maps(maps: &str, path: &str) -> bool {
    let mut main = false;
    for line in maps.lines() {
        let mut f = line.split_whitespace();
        let Some(mode) = f.nth(1) else { return false };
        if !mode.contains('x') {
            continue;
        }
        let Some(name) = f.nth(3) else { return false };
        if mode.contains('w') || f.next().is_some() {
            return false;
        }
        if name == path {
            main = true;
            continue;
        }
        if matches!(name, "[vdso]" | "[vsyscall]") {
            continue;
        }
        let lib = std::path::Path::new(name);
        if !["/usr/lib", "/usr/lib64", "/lib", "/lib64"]
            .iter()
            .any(|prefix| lib.starts_with(prefix))
            || ["node", "electron", "chromium", "libjvm", "python", "libv8"]
                .iter()
                .any(|bad| name.contains(bad))
            || !protected_path(lib)
        {
            return false;
        }
    }
    main
}
fn native(id: Id) -> Option<Native> {
    let bridge = process(id)?;
    let p = bridge.0;
    if p <= 1 || process_role(id).ok()? != Role::Bridge {
        return None;
    }
    let parent_start = process(p)?.1;
    let exe = format!("/proc/{p}/exe");
    let path = fs::read_link(&exe).ok()?;
    if !approved(path.to_str()?) {
        return None;
    }
    if !protected_path(&path) {
        return None;
    }
    for ns in ["mnt", "user"] {
        if fs::read_link(format!("/proc/{p}/ns/{ns}")).ok()?
            != fs::read_link(format!("/proc/self/ns/{ns}")).ok()?
        {
            return None;
        }
    }
    let m = path.metadata().ok()?;
    let stamp = fingerprint(&m);
    if !m.is_file() || m.len() > 512 * 1024 * 1024 || fingerprint(&fs::metadata(exe).ok()?) != stamp
    {
        return None;
    }
    Some(Native {
        bridge,
        parent_start,
        path: path.to_str()?.to_owned(),
        stamp,
    })
}
#[derive(Clone)]
pub(super) struct Host {
    source: Native,
    pub(super) key: String,
}
impl Host {
    pub(super) fn identify(id: Id) -> Option<Self> {
        use sha2::{Digest, Sha256};
        let source = native(id)?;
        let p = source.bridge.0;
        let mut maps = String::new();
        fs::File::open(format!("/proc/{p}/maps"))
            .ok()?
            .take(1024 * 1024)
            .read_to_string(&mut maps)
            .ok()?;
        if maps.len() >= 1024 * 1024 || !clean_maps(&maps, &source.path) {
            return None;
        }
        let env = fs::read(format!("/proc/{p}/environ")).ok()?;
        if env.split(|b| *b == 0).any(|b| {
            b.starts_with(b"LD_") || b.starts_with(b"ELECTRON_") || b.starts_with(b"NODE_OPTIONS=")
        }) {
            return None;
        }
        let mut f = fs::File::open(format!("/proc/{p}/exe")).ok()?;
        if fingerprint(&f.metadata().ok()?) != source.stamp {
            return None;
        }
        let mut magic = [0u8; 4];
        f.read_exact(&mut magic).ok()?;
        if &magic != b"\x7fELF" {
            return None;
        }
        let mut digest = Sha256::new();
        digest.update(magic);
        std::io::copy(&mut f, &mut digest).ok()?;
        if source != native(id)? || fingerprint(&f.metadata().ok()?) != source.stamp {
            return None;
        }
        let key = format!("{}|{:x}", source.path, digest.finalize());
        Some(Self { source, key })
    }
    pub(super) fn valid(&self, id: Id) -> bool {
        native(id).as_ref() == Some(&self.source)
    }
}
pub(super) type Saved = BTreeMap<String, (u32, bool)>;
fn file() -> PathBuf {
    service::root().join("native-access-v1.json")
}
pub(super) fn load() -> Result<Saved> {
    use std::os::unix::fs::OpenOptionsExt;
    let f = match fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(file())
    {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Saved::new()),
        v => v?,
    };
    let m = f.metadata()?;
    ensure!(
        m.is_file()
            && m.uid() == unsafe { libc::geteuid() }
            && m.mode() & 0o077 == 0
            && m.len() <= 65536,
        "Invalid native profile file"
    );
    decode(&f)
}
fn decode(reader: impl Read) -> Result<Saved> {
    let saved: Saved = serde_json::from_reader(reader)?;
    for (key, (mask, _)) in &saved {
        let (path, digest) = key.split_once('|').context("Invalid profile")?;
        ensure!(
            approved(path)
                && digest.len() == 64
                && digest.bytes().all(|b| b.is_ascii_hexdigit())
                && *mask & !511 == 0,
            "Invalid native profile"
        );
    }
    Ok(saved)
}
pub(super) fn persist(saved: &Saved) -> Result<()> {
    let mut f = tempfile::NamedTempFile::new_in(service::root())?;
    serde_json::to_writer(&mut f, saved)?;
    ensure!(
        f.as_file().metadata()?.len() <= 65536,
        "Remove an old profile first."
    );
    f.as_file().sync_all()?;
    f.persist(file())?;
    Ok(())
}

#[test]
fn native_profiles_reject_ambiguous_or_writable_installations() {
    assert!(approved("/usr/bin/codex"));
    for path in [
        "/usr/bin/node",
        "/usr/bin/python",
        "/usr/bin/electron",
        "/bin/bash",
        "/tmp/codex",
        "/home/user/bin/zcode",
        "/usr/bin/../bin/zcode",
    ] {
        assert!(!approved(path))
    }
    assert!(Host::identify(std::process::id()).is_none());
}

#[test]
fn pinned_profiles_are_path_and_digest_specific() {
    let key = format!("/usr/bin/codex|{}", "0".repeat(64));
    let valid = Saved::from([(key.clone(), (7, true))]);
    let parse = |v: &Saved| decode(serde_json::to_vec(v).unwrap().as_slice());
    assert_eq!(parse(&valid).unwrap(), valid);
    assert!(!valid.contains_key(&key.replace('0', "1")));
    assert!(parse(&Saved::from([(key.clone(), (512, true))])).is_err());
    assert!(parse(&Saved::from([(key.replace("codex", "node"), (7, true))])).is_err());
    assert!(parse(&Saved::from([("codex".into(), (7, true))])).is_err());
}
#[test]
fn reject_unknown_or_shared_native_code() {
    let path = "/usr/bin/codex";
    let clean = "ABC-DEF r-xp 0 1 2 /usr/bin/codex
";
    assert!(clean_maps(clean, path));
    for extra in [
        "ABC-DEF rwxp 0 1 2 /usr/bin/codex",
        "ABC-DEF r-xp 0 1 2 /usr/lib/libnode.so",
        "ABC-DEF r-xp 0 1 2 /tmp/zcode",
        "ABC-DEF r-xp 0 1 2",
        "ABC-DEF r-xp 0 1 2 /usr/bin/codex (deleted)",
    ] {
        assert!(!clean_maps(&format!("{clean}{extra}"), path));
    }
}
