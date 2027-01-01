use super::*;
use std::{fs, os::windows::io::AsRawSocket};
use windows_sys::Win32::{
    Foundation::*,
    Networking::WinSock::*,
    System::{Diagnostics::ToolHelp::*, Threading::*},
};
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::dockless) enum Role {
    Desktop,
    Receiver,
    Bridge,
}
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn handle(id: Id) -> Result<Handle> {
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id) };
    ensure!(!h.is_null(), "Process unavailable");
    Ok(Handle(h))
}
pub(super) fn alive(id: Id) -> bool {
    let Ok(h) = handle(id) else { return false };
    let mut code = 0;
    unsafe { GetExitCodeProcess(h.0, &mut code) != 0 && code == 259 }
}
fn path(h: &Handle) -> Result<PathBuf> {
    let mut buf = vec![0; 32768];
    let mut n = buf.len() as u32;
    ensure!(
        unsafe { QueryFullProcessImageNameW(h.0, 0, buf.as_mut_ptr(), &mut n) } != 0,
        "Cannot verify executable"
    );
    Ok(String::from_utf16(&buf[..n as usize])?.into())
}
fn role(h: &Handle) -> Result<Role> {
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryInformationProcess(
            h: HANDLE,
            kind: u32,
            buf: *mut std::ffi::c_void,
            n: u32,
            actual: *mut u32,
        ) -> i32;
    }
    #[repr(C)]
    struct Text {
        len: u16,
        cap: u16,
        data: *const u16,
    }
    let mut buf = vec![0usize; 9000];
    let mut actual = 0;
    let start = buf.as_mut_ptr() as usize;
    let size = std::mem::size_of_val(buf.as_slice());
    let line = unsafe {
        ensure!(
            NtQueryInformationProcess(h.0, 60, buf.as_mut_ptr().cast(), size as u32, &mut actual)
                == 0,
            "Cannot verify Orbit process role"
        );
        let s = &*buf.as_ptr().cast::<Text>();
        let offset = (s.data as usize)
            .checked_sub(start)
            .context("Invalid process response")?;
        ensure!(
            offset + s.len as usize <= size && offset % 2 == 0,
            "Bad command line"
        );
        String::from_utf16(std::slice::from_raw_parts(s.data, s.len as usize / 2))?
    };
    let mut parts = line.split_whitespace();
    Ok(if parts.clone().any(|s| s.trim_matches('"') == "--mcp") {
        Role::Bridge
    } else if parts.any(|s| s.trim_matches('"') == "--background-agent") {
        Role::Receiver
    } else {
        Role::Desktop
    })
}
pub(in crate::dockless) fn peer(stream: &UnixStream, allowed: &[Role]) -> Result<Id> {
    // The ARM64 redirector can return zero bytes alongside a valid peer PID.
    let mut pid = 0u32;
    let mut bytes = 0;
    let rc = unsafe {
        WSAIoctl(
            stream.as_raw_socket() as _,
            SIO_AF_UNIX_GETPEERPID,
            std::ptr::null(),
            0,
            (&mut pid as *mut u32).cast(),
            4,
            &mut bytes,
            std::ptr::null_mut(),
            None,
        )
    };
    ensure!(
        rc == 0 && matches!(bytes, 0 | 4) && pid != 0,
        "Local peer unavailable"
    );
    let h = handle(pid)?;
    ensure!(
        path(&h)?.canonicalize()? == std::env::current_exe()?.canonicalize()?
            && allowed.contains(&role(&h)?),
        "Use the same Orbit build and correct process role"
    );
    Ok(pid)
}
pub(crate) fn verify_receiver(s: &UnixStream) -> Result<()> {
    peer(s, &[Role::Receiver, Role::Desktop]).map(|_| ())
}
pub(super) fn bridge(s: &UnixStream) -> Result<Id> {
    peer(s, &[Role::Bridge])
}
fn parent(pid: Id) -> Option<Id> {
    unsafe {
        let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let h = Handle(h);
        let mut e = PROCESSENTRY32W::default();
        e.dwSize = std::mem::size_of_val(&e) as u32;
        let mut ok = Process32FirstW(h.0, &mut e);
        while ok != 0 && e.th32ProcessID != pid {
            ok = Process32NextW(h.0, &mut e)
        }
        (ok != 0).then_some(e.th32ParentProcessID)
    }
}
#[derive(Clone)]
pub(super) struct Host {
    pid: Id,
    host: Id,
    pub(super) key: String,
    process: Arc<Handle>,
}
// Owned query-only process handles may be queried from different threads.
// CloseHandle runs exactly once, after the last Arc is dropped.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Host {
    pub(super) fn identify(id: Id) -> Option<Self> {
        use sha2::{Digest, Sha256};
        let host = parent(id)?;
        let process = Arc::new(handle(host).ok()?);
        let p = path(&process).ok()?;
        let exe = p.file_name()?.to_str()?.to_ascii_lowercase();
        if !matches!(
            exe.as_str(),
            "codex.exe" | "codex-app.exe" | "claude.exe" | "claude desktop.exe" | "zcode.exe"
        ) {
            return None;
        }
        let (mut f, _) = drive::source(&p).ok()?;
        let mut hash = Sha256::new();
        std::io::copy(&mut f, &mut hash).ok()?;
        let key = format!("{}|{:x}", p.display(), hash.finalize());
        Some(Self {
            pid: id,
            host,
            key,
            process,
        })
    }
    pub(super) fn valid(&self, id: Id) -> bool {
        let mut code = 0;
        id == self.pid
            && unsafe { GetExitCodeProcess(self.process.0, &mut code) != 0 }
            && code == 259
            && parent(id) == Some(self.host)
    }
}
pub(super) type Saved = BTreeMap<String, (u32, bool)>;
fn store() -> PathBuf {
    service::root().join("windows-grants.dat")
}
pub(super) fn load() -> Result<Saved> {
    let p = store();
    if !p.try_exists()? {
        return Ok(Saved::new());
    }
    ensure!(
        p.metadata()?.len() <= 65536 && crate::platform::ordinary(&p.symlink_metadata()?),
        "Invalid permission file"
    );
    Ok(serde_json::from_slice(&crate::platform::protect(
        &fs::read(p)?,
        false,
    )?)?)
}
pub(super) fn persist(saved: &Saved) -> Result<()> {
    let mut f = tempfile::NamedTempFile::new_in(service::root())?;
    f.write_all(&crate::platform::protect(
        &serde_json::to_vec(saved)?,
        true,
    )?)?;
    f.as_file().sync_all()?;
    f.persist(store())?;
    Ok(())
}
