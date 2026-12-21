//! Optional, user-initiated HTTPS for a fixed GitHub raw origin. Never request
//! a network connection, switch profiles, follow redirects or relax TLS checks.
use crate::update::{self, Error, Result};
use core::ffi::{c_char, c_void};
use core::ptr::{null, null_mut};
const HOST: &core::ffi::CStr = c"raw.githubusercontent.com";
#[repr(C, align(16))]
struct Object([u8; 128]);
#[repr(C)]
struct Host {
    name: *const c_char,
    aliases: *const *const c_char,
    family: i32,
    length: i32,
    addresses: *const *const [u8; 4],
}
unsafe extern "C" {
    fn nifmInitialize(service: u32) -> u32;
    fn nifmGetInternetConnectionStatus(kind: *mut u32, strength: *mut u32, status: *mut u32)
    -> u32;
    fn nifmExit();
    fn socketInitialize(config: *const c_void) -> u32;
    fn socketExit();
    fn socket(family: i32, kind: i32, protocol: i32) -> i32;
    fn setsockopt(fd: i32, level: i32, option: i32, value: *const c_void, size: u32) -> i32;
    fn gethostbyname(name: *const c_char) -> *const Host;
    fn connect(fd: i32, addr: *const u8, len: u32) -> i32;
    fn close(fd: i32) -> i32;
    fn sslInitialize(sessions: u32) -> u32;
    fn sslExit();
    fn sslCreateContext(ctx: *mut Object, versions: u32) -> u32;
    fn sslContextCreateConnection(ctx: *mut Object, conn: *mut Object) -> u32;
    fn socketSslConnectionSetSocketDescriptor(conn: *mut Object, fd: i32) -> i32;
    fn sslConnectionSetHostName(conn: *mut Object, name: *const c_char, size: u32) -> u32;
    fn sslConnectionSetVerifyOption(conn: *mut Object, options: u32) -> u32;
    fn sslConnectionDoHandshake(
        conn: *mut Object,
        size: *mut u32,
        count: *mut u32,
        buf: *mut c_void,
        capacity: u32,
    ) -> u32;
    fn sslConnectionRead(conn: *mut Object, buf: *mut u8, len: u32, actual: *mut u32) -> u32;
    fn sslConnectionWrite(conn: *mut Object, buf: *const u8, len: u32, actual: *mut u32) -> u32;
    fn sslConnectionClose(conn: *mut Object);
    fn sslContextClose(ctx: *mut Object);
    fn time(out: *mut i64) -> i64;
}
fn ok(code: u32) -> Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(Error::Network)
    }
}
struct Session {
    sockets: bool,
    ssl: bool,
    ctx: bool,
    connected: bool,
    fd: i32,
    extra: i32,
    context: Object,
    conn: Object,
}
impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: Only destroy successfully initialized handles in reverse
        // order. The SSL wrapper returns an additional descriptor to close.
        unsafe {
            if self.extra >= 0 {
                close(self.extra);
            }
            if self.connected {
                sslConnectionClose(&mut self.conn);
            }
            if self.ctx {
                sslContextClose(&mut self.context);
            }
            if self.ssl {
                sslExit();
            }
            if self.fd >= 0 {
                close(self.fd);
            }
            if self.sockets {
                socketExit();
            }
        }
    }
}
impl Session {
    fn start() -> Result<Self> {
        let mut s = Self {
            sockets: false,
            ssl: false,
            ctx: false,
            connected: false,
            fd: -1,
            extra: -1,
            context: Object([0; 128]),
            conn: Object([0; 128]),
        };
        // SAFETY: synchronous SDK calls, single-threaded. The resolver's
        // borrowed IPv4 address is copied before another resolver call.
        // Address, timeout and opaque service layouts are checked in the build.
        unsafe {
            ok(nifmInitialize(0))?;
            let (mut kind, mut strength, mut status) = (0, 0, 0);
            let result = nifmGetInternetConnectionStatus(&mut kind, &mut strength, &mut status);
            nifmExit();
            if result != 0 || status != 4 {
                return Err(Error::Network);
            }
            ok(socketInitialize(null()))?;
            s.sockets = true;
            let host = gethostbyname(HOST.as_ptr())
                .as_ref()
                .ok_or(Error::Network)?;
            if host.family != 2 || host.length != 4 || host.addresses.is_null() {
                return Err(Error::Network);
            }
            let ip = (*host.addresses).as_ref().ok_or(Error::Network)?;
            let mut addr = [0u8; 16];
            addr[..4].copy_from_slice(&[16, 2, 1, 187]); // sockaddr_in, AF_INET, port 443
            addr[4..8].copy_from_slice(ip);
            s.fd = socket(2, 1, 0);
            if s.fd < 0 {
                return Err(Error::Network);
            }
            let timeout = [10i64, 0];
            for option in [0x1005, 0x1006] {
                if setsockopt(s.fd, 0xffff, option, timeout.as_ptr().cast(), 16) != 0 {
                    return Err(Error::Network);
                }
            }
            if connect(s.fd, addr.as_ptr(), 16) != 0 {
                return Err(Error::Network);
            }
            ok(sslInitialize(1))?;
            s.ssl = true;
            ok(sslCreateContext(&mut s.context, 32))?;
            s.ctx = true; // TLS 1.2
            ok(sslContextCreateConnection(&mut s.context, &mut s.conn))?;
            s.connected = true;
            s.extra = socketSslConnectionSetSocketDescriptor(&mut s.conn, s.fd);
            if s.extra < 0 {
                return Err(Error::Network);
            }
            ok(sslConnectionSetHostName(
                &mut s.conn,
                HOST.as_ptr(),
                HOST.to_bytes_with_nul().len() as u32,
            ))?;
            ok(sslConnectionSetVerifyOption(&mut s.conn, 7))?; // CA, hostname, date
            ok(sslConnectionDoHandshake(
                &mut s.conn,
                null_mut(),
                null_mut(),
                null_mut(),
                0,
            ))?;
        }
        Ok(s)
    }
    fn write(&mut self, mut bytes: &[u8]) -> Result<()> {
        while !bytes.is_empty() {
            let mut actual = 0;
            // SAFETY: synchronous write from a live request of at most 512 bytes.
            unsafe {
                ok(sslConnectionWrite(
                    &mut self.conn,
                    bytes.as_ptr(),
                    bytes.len() as u32,
                    &mut actual,
                ))?
            }
            if actual == 0 {
                return Err(Error::Network);
            }
            bytes = bytes.get(actual as usize..).ok_or(Error::Network)?;
        }
        Ok(())
    }
    fn read(&mut self, bytes: &mut [u8]) -> Result<usize> {
        let mut actual = 0;
        // SAFETY: read is bounded by the supplied initialized buffer.
        unsafe {
            ok(sslConnectionRead(
                &mut self.conn,
                bytes.as_mut_ptr(),
                bytes.len() as u32,
                &mut actual,
            ))?
        }
        if actual == 0 || actual as usize > bytes.len() {
            return Err(Error::Network);
        }
        Ok(actual as usize)
    }
}

pub enum File {
    Manifest,
    Image,
}
pub fn fetch(file: File, expected: usize, mut sink: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
    let mut s = Session::start()?;
    let model = if crate::MODEL == 2 { b"2" } else { b"1" };
    let name = match file {
        File::Manifest => b"release.bin".as_slice(),
        File::Image => b"OrbitLink.nro",
    };
    s.write(b"GET /appleforever11/orbit-switch/main/docs/updates/switch")?;
    s.write(model)?;
    s.write(b"/")?;
    s.write(name)?;
    s.write(b" HTTP/1.1\r\nHost: raw.githubusercontent.com\r\nUser-Agent: Orbit-Link\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n")?;
    let mut buf = [0u8; 16384];
    let mut used = 0;
    let mut header = true;
    let mut received = 0;
    // SAFETY: libc time accepts a null output pointer.
    let deadline = unsafe { time(null_mut()) }.saturating_add(90);
    while received < expected {
        if used == buf.len() || unsafe { time(null_mut()) } > deadline {
            return Err(Error::Response);
        }
        used += s.read(&mut buf[used..])?;
        let mut start = 0;
        if header {
            let Some(end) = buf[..used].windows(4).position(|s| s == b"\r\n\r\n") else {
                continue;
            };
            start = end + 4;
            update::headers(&buf[..start], expected)?;
            header = false;
        }
        let body = &buf[start..used];
        if body.len() > expected - received {
            return Err(Error::Response);
        }
        if !body.is_empty() {
            sink(body)?;
        }
        received += body.len();
        used = 0;
    }
    Ok(())
}
